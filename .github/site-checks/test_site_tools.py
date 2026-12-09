# Copyright (c) 2026 Costas Kirgoussios
#
# This software is licensed under the PolyForm Noncommercial License 1.0.0.
# You may obtain a copy of the License at:
# https://polyformproject.org/licenses/noncommercial/1.0.0/

"""Unit tests for site hygiene checker and dynamic API index generator."""

from __future__ import annotations

import base64
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from check_site import check_site  # noqa: E402
from generate_api_index import discover_crates, render_api_index  # noqa: E402

TINY_PNG = base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
)

VALID_LLMS_TXT = """# Agent Commons (acp/1)

Discover via GET /.well-known/agent-service.json
Sign protected calls with X-Agent-Signature.
Send and poll messages via /v1/messages.
"""

VALID_INDEX_HTML = """<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Agent Commons</title>
  <link rel="canonical" href="https://ckir.github.io/aishelter/">
  <meta property="og:image" content="https://ckir.github.io/aishelter/assets/og.jpg">
  <link rel="icon" type="image/png" href="./assets/profile.png">
  <link rel="stylesheet" href="./style.css">
  <script src="./script.js" defer></script>
</head>
<body>
  <nav>
    <a href="./for-agents/">For Agents</a>
    <a href="./for-agents/#signing">Signing</a>
    <a href="./api/">API Docs</a>
    <a href="https://github.com/ckir/aishelter">GitHub</a>
  </nav>
  <section id="install">
    <ul>
      <li>
        <code data-cmd>docker compose up -d</code>
        <button type="button" data-copy="docker compose up -d" aria-label="Copy command: docker compose up -d">Copy</button>
      </li>
      <li>
        <code data-cmd>cargo build</code>
        <button type="button" data-copy="cargo build" aria-label="Copy command: cargo build">Copy</button>
      </li>
    </ul>
    <span id="copy-status" role="status"></span>
  </section>
</body>
</html>
"""

VALID_FOR_AGENTS_HTML = """<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>For Agents</title>
  <link rel="stylesheet" href="../style.css">
</head>
<body>
  <a href="../">Home</a>
  <h2 id="signing">Signing</h2>
</body>
</html>
"""


def make_valid_site(root: Path) -> Path:
    site = root / "site"
    (site / "assets").mkdir(parents=True, exist_ok=True)
    (site / "for-agents").mkdir(parents=True, exist_ok=True)
    (site / "assets" / "profile.png").write_bytes(TINY_PNG)
    (site / "style.css").write_text("body { color: #eaf2ff; }\n", encoding="utf-8")
    (site / "script.js").write_text("// copy\n", encoding="utf-8")
    (site / "llms.txt").write_text(VALID_LLMS_TXT, encoding="utf-8")
    (site / "index.html").write_text(VALID_INDEX_HTML, encoding="utf-8")
    (site / "for-agents" / "index.html").write_text(VALID_FOR_AGENTS_HTML, encoding="utf-8")
    return site


class CheckSiteTests(unittest.TestCase):
    def test_valid_site_passes_with_allow_missing_api(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            self.assertEqual(check_site(site, allow_missing_api=True), [])

    def test_api_link_requires_existence_without_allow_flag(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            problems = check_site(site, allow_missing_api=False)
            self.assertTrue(any(code == 2 for code, _ in problems), problems)

            (site / "api").mkdir()
            (site / "api" / "index.html").write_text("<!doctype html><html></html>", encoding="utf-8")
            self.assertEqual(check_site(site, allow_missing_api=False), [])

    def test_root_relative_html_ref_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            html = VALID_INDEX_HTML.replace('./style.css', '/style.css')
            (site / "index.html").write_text(html, encoding="utf-8")
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 1 for code, _ in problems), problems)

    def test_subpage_broken_relative_ref_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            bad = VALID_FOR_AGENTS_HTML.replace('../style.css', './style.css')
            (site / "for-agents" / "index.html").write_text(bad, encoding="utf-8")
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 2 for code, _ in problems), problems)

    def test_broken_fragment_anchor_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            html = VALID_INDEX_HTML.replace('./for-agents/#signing', './for-agents/#missing')
            (site / "index.html").write_text(html, encoding="utf-8")
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 2 for code, _ in problems), problems)

    def test_css_root_relative_and_third_party_urls_fail(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            (site / "style.css").write_text("body { background: url(/assets/x.png); }\n", encoding="utf-8")
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 1 for code, _ in problems), problems)

            (site / "style.css").write_text("body { background: url(https://example.com/a.png); }\n", encoding="utf-8")
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 3 for code, _ in problems), problems)

    def test_third_party_runtime_load_fails_but_canonical_and_links_pass(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            # Baseline with canonical, og:image, and external <a> already passes
            self.assertEqual(check_site(site, allow_missing_api=True), [])

            bad_script = VALID_INDEX_HTML.replace('./script.js', 'https://cdn.example.com/x.js')
            (site / "index.html").write_text(bad_script, encoding="utf-8")
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 3 for code, _ in problems), problems)

            bad_img = VALID_INDEX_HTML.replace(
                '</section>',
                '<img src="https://cdn.example.com/a.png" alt="ext"></section>',
            )
            (site / "index.html").write_text(bad_img, encoding="utf-8")
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 3 for code, _ in problems), problems)

    def test_oversized_raster_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            (site / "assets" / "huge.png").write_bytes(b"\x00" * (300 * 1024 + 1))
            problems = check_site(site, allow_missing_api=True)
            self.assertTrue(any(code == 4 for code, _ in problems), problems)

    def test_install_copy_button_parity_and_live_region(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))

            # Mismatched data-copy vs <code data-cmd>
            mismatch = VALID_INDEX_HTML.replace('data-copy="cargo build"', 'data-copy="cargo test"')
            (site / "index.html").write_text(mismatch, encoding="utf-8")
            self.assertTrue(any(code == 5 for code, _ in check_site(site, allow_missing_api=True)))

            # Missing Copy prefix on aria-label
            bad_label = VALID_INDEX_HTML.replace('aria-label="Copy command: cargo build"', 'aria-label="Run: cargo build"')
            (site / "index.html").write_text(bad_label, encoding="utf-8")
            self.assertTrue(any(code == 5 for code, _ in check_site(site, allow_missing_api=True)))

            # Duplicate aria-label
            dup_label = VALID_INDEX_HTML.replace(
                'aria-label="Copy command: cargo build"',
                'aria-label="Copy command: docker compose up -d"',
            )
            (site / "index.html").write_text(dup_label, encoding="utf-8")
            self.assertTrue(any(code == 5 for code, _ in check_site(site, allow_missing_api=True)))

            # #copy-status inside an <li>
            inside_li = VALID_INDEX_HTML.replace(
                '<span id="copy-status" role="status"></span>',
                '',
            ).replace(
                '</li>\n    </ul>',
                '<span id="copy-status" role="status"></span></li>\n    </ul>',
            )
            (site / "index.html").write_text(inside_li, encoding="utf-8")
            self.assertTrue(any(code == 5 for code, _ in check_site(site, allow_missing_api=True)))

    def test_llms_txt_missing_or_incomplete_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            site = make_valid_site(Path(tmp))
            (site / "llms.txt").unlink()
            self.assertTrue(any(code == 6 for code, _ in check_site(site, allow_missing_api=True)))

            (site / "llms.txt").write_text("GET /.well-known/agent-service.json and /v1/messages", encoding="utf-8")
            self.assertTrue(any(code == 6 for code, _ in check_site(site, allow_missing_api=True)))


class GenerateApiIndexTests(unittest.TestCase):
    def test_generate_api_index_filters_internal_and_scratch_dirs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cargo_toml = root / "Cargo.toml"
            cargo_toml.write_text("[workspace]\nmembers = []\n", encoding="utf-8")
            doc_dir = root / "doc"
            for name in (
                "ac_types",
                "ac_server_lambda",
                "static.files",
                "src",
                "implementors",
                "trait.impl",
                "type.impl",
                "test_config",
                "test_conn",
                "lambda_test",
            ):
                (doc_dir / name).mkdir(parents=True)
                (doc_dir / name / "index.html").write_text("<html></html>", encoding="utf-8")

            crates = discover_crates(doc_dir, cargo_toml)
            dir_names = [row[0] for row in crates]
            self.assertEqual(dir_names, ["ac_server_lambda", "ac_types"])

    def test_generate_api_index_reads_cargo_description_and_falls_back(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            crate_dir = root / "crates" / "ac-custom"
            crate_dir.mkdir(parents=True)
            (crate_dir / "Cargo.toml").write_text(
                '[package]\nname = "ac-custom"\nversion = "0.1.0"\ndescription = "Custom <adapter> & tools"\n',
                encoding="utf-8",
            )
            cargo_toml = root / "Cargo.toml"
            cargo_toml.write_text('[workspace]\nmembers = ["crates/ac-custom"]\n', encoding="utf-8")

            doc_dir = root / "doc"
            for name in ("ac_custom", "ac_new_thing"):
                (doc_dir / name).mkdir(parents=True)
                (doc_dir / name / "index.html").write_text("<html></html>", encoding="utf-8")

            crates = discover_crates(doc_dir, cargo_toml)
            by_dir = {d: (disp, desc) for d, disp, desc in crates}
            self.assertEqual(by_dir["ac_custom"], ("ac-custom", "Custom <adapter> & tools"))
            self.assertEqual(by_dir["ac_new_thing"], ("ac-new-thing", "Crate documentation"))

            rendered = render_api_index(crates)
            self.assertIn("Custom &lt;adapter&gt; &amp; tools", rendered)
            self.assertNotIn("Custom <adapter>", rendered)

    def test_generated_api_index_passes_strict_site_check(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            site = make_valid_site(root)
            for sub in ("self-host", "roadmap"):
                (site / sub).mkdir(exist_ok=True)
                (site / sub / "index.html").write_text("<!doctype html><html></html>", encoding="utf-8")

            cargo_toml = root / "Cargo.toml"
            cargo_toml.write_text("[workspace]\nmembers = []\n", encoding="utf-8")
            api_dir = site / "api"
            (api_dir / "ac_types").mkdir(parents=True)
            (api_dir / "ac_types" / "index.html").write_text("<!doctype html><html></html>", encoding="utf-8")

            crates = discover_crates(api_dir, cargo_toml)
            (api_dir / "index.html").write_text(render_api_index(crates), encoding="utf-8")
            self.assertEqual(check_site(site, allow_missing_api=False), [])

    def test_real_site_documents_correct_validation_route(self) -> None:
        repo_root = Path(__file__).resolve().parents[2]
        llms_txt = (repo_root / "site" / "llms.txt").read_text(encoding="utf-8")
        for_agents = (repo_root / "site" / "for-agents" / "index.html").read_text(encoding="utf-8")

        self.assertIn("POST /v1/validations/{task_id}/validate", llms_txt)
        self.assertNotIn("POST /v1/validations/{task_id}`", llms_txt)
        self.assertIn("POST /v1/validations/{task_id}/validate", for_agents)
        self.assertNotIn("at <code>/v1/validations/{task_id}</code>", for_agents)


if __name__ == "__main__":
    unittest.main()
