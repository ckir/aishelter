//! Log hygiene: a value a caller controls (an agent id, a service id, a URL, a
//! nonce, or a database error that quotes one) must never be logged with `%`.
//!
//! `tracing`'s `%` writes the value's Display form as-is, so a newline in it
//! forges a second log line; `?` writes the Debug form, which escapes it. This
//! scans every crate's source so a new `field = %value` cannot slip in.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// True for a line that logs a field with the Display sigil: `name = %value`,
/// `name=%value`, the shorthand `(%value` / `, %value`, or `field::display(..)`.
/// A `%` is the sigil when it sits where a field starts (after `=`, `(` or `,`)
/// and a value follows it (or it starts the line, as rustfmt lays out one field
/// per line); a modulo (`a % b`, `a%b`, a `% b` continuation) and `%=` never match.
fn has_display_field(line: &str) -> bool {
    let code = line.trim_start();
    if code.starts_with("//") {
        return false;
    }
    if code.contains("field::display(") {
        return true;
    }
    code.match_indices('%').any(|(at, _)| {
        let before = code[..at].trim_end().chars().next_back();
        let after = code[at + 1..].chars().next();
        matches!(before, None | Some('=' | '(' | ',' | '{'))
            && after.is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '&' | '('))
    })
}

#[test]
fn no_tracing_field_uses_the_display_sigil() {
    let mut files = Vec::new();
    // Every workspace member's source: the `crates/` tree and the lambda test harness.
    for root in ["crates", "lambda-test"] {
        rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join(root), &mut files);
    }
    assert!(files.len() > 50, "scanned only {} files; the crates path moved", files.len());

    let mut offenders = Vec::new();
    for file in files {
        for (n, line) in std::fs::read_to_string(&file).unwrap().lines().enumerate() {
            if has_display_field(line) {
                offenders.push(format!("{}:{}: {}", file.display(), n + 1, line.trim()));
            }
        }
    }
    assert!(offenders.is_empty(), "log fields must use `?`, not `%`:\n{}", offenders.join("\n"));
}

#[test]
fn the_scanner_flags_a_display_field_and_ignores_lookalikes() {
    // What it must catch.
    assert!(has_display_field(r#"    info!(service_id = %service_id, "x");"#));
    assert!(has_display_field("            error = %e,"));
    assert!(has_display_field("    status = %response.status(),"));
    // The other spellings of the same thing: shorthand, no spaces, a borrow, an
    // expression, and the explicit `display` wrapper.
    assert!(has_display_field(r#"    info!(%service_id, "x");"#));
    assert!(has_display_field(r#"    info!(service_id=%service_id, "x");"#));
    assert!(has_display_field(r#"    info!(a = ?a, %b, "x");"#));
    assert!(has_display_field(r#"    info!(service_id = %&service_id, "x");"#));
    assert!(has_display_field(r#"    info!(service_id = %(a.b()), "x");"#));
    assert!(has_display_field(r#"    info!(id = tracing::field::display(&id), "x");"#));
    // A field alone on its line (rustfmt's one-field-per-line layout), shorthand
    // or continued after a split `=`, has nothing before the `%` on that line.
    assert!(has_display_field("    %service_id,"));
    assert!(has_display_field("        %service_id"));
    assert!(has_display_field("    info! { %service_id, \"x\" }"));
    // What it must leave alone: the Debug sigil, a modulo, a comment, a string.
    assert!(!has_display_field(r#"    info!(service_id = ?service_id, "x");"#));
    assert!(!has_display_field("    let r = total % 7;"));
    assert!(!has_display_field("    x %= 7;"));
    assert!(!has_display_field("    let r = a%b;"));
    // rustfmt continues a long modulo with `% divisor` on the next line.
    assert!(!has_display_field("    % divisor;"));
    assert!(!has_display_field("    let r = f(a, b % c);"));
    assert!(!has_display_field(r#"    info!(service_id = ?service_id, %"#));
    assert!(!has_display_field("    // error = %e is wrong here"));
    assert!(!has_display_field(r#"    let s = "100 = %";"#));
}
