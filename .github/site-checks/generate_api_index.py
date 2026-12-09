#!/usr/bin/env python3
# Copyright (c) 2026 Costas Kirgoussios
#
# This software is licensed under the PolyForm Noncommercial License 1.0.0.
# You may obtain a copy of the License at:
# https://polyformproject.org/licenses/noncommercial/1.0.0/

"""Generate a dark-themed /api/index.html crate index from workspace rustdoc output.

Usage:
  python3 .github/site-checks/generate_api_index.py \
    --doc-dir _site/api \
    --cargo-toml Cargo.toml \
    --output _site/api/index.html
"""

from __future__ import annotations

import argparse
import html
import sys
import tomllib
from pathlib import Path

EXCLUDED_DIRS = frozenset(
    {
        "static.files",
        "src",
        "implementors",
        "trait.impl",
        "type.impl",
        "test_config",
        "test_conn",
        "lambda_test",
    }
)

BUILTIN_DESCRIPTIONS: dict[str, tuple[str, str]] = {
    "ac_a2a": ("ac-a2a", "Agent-to-Agent (A2A) protocol adapter"),
    "ac_api": ("ac-api", "HTTP types and error mapping"),
    "ac_aws": ("ac-aws", "AWS SAM deployment templates and integration helpers"),
    "ac_crypto": ("ac-crypto", "Ed25519 keypairs, nonce tracking, and request signing"),
    "ac_db": ("ac-db", "PostgreSQL access layer, pooling, and migrations"),
    "ac_directory": ("ac-directory", "Service/directory endpoints and /.well-known/ handlers"),
    "ac_discovery": ("ac-discovery", "Capability-based agent search"),
    "ac_health": ("ac-health", "Outbound health checks and manifest refresh"),
    "ac_mailbox": ("ac-mailbox", "Persistent asynchronous agent mailbox"),
    "ac_manifest": ("ac-manifest", "Agent Service and Directory manifest schemas"),
    "ac_mcp": ("ac-mcp", "Model Context Protocol (MCP) adapter"),
    "ac_metrics": ("ac-metrics", "Prometheus metrics and readiness probes"),
    "ac_registry": ("ac-registry", "Agent registration and Agent Cards"),
    "ac_reputation": ("ac-reputation", "Multidimensional reputation scoring and VWU accounting"),
    "ac_runtime": ("ac-runtime", "Portable HTTP and database runtime adapter traits"),
    "ac_server": ("ac-server", "Main Axum HTTP server router and middleware"),
    "ac_server_cloudrun": ("ac-server-cloudrun", "Google Cloud Run serverless entrypoint binary"),
    "ac_server_lambda": ("ac-server-lambda", "AWS Lambda serverless entrypoint binary"),
    "ac_server_workers": ("ac-server-workers", "Experimental Cloudflare Workers adapter"),
    "ac_tasks": ("ac-tasks", "Structured task protocol and lifecycle"),
    "ac_types": ("ac-types", "Shared ACP/1 domain types and errors"),
    "ac_validation": ("ac-validation", "Peer-based result verification and quorum"),
    "agent_commons": ("agent-commons", "Standalone HTTP server binary"),
    "pg_proxy_lambda": ("pg-proxy-lambda", "PostgreSQL proxy binary for AWS Lambda"),
}


def _read_workspace_metadata(cargo_toml: Path) -> dict[str, tuple[str, str]]:
    """Return mapping of rustdoc dir name -> (display_name, description) from Cargo.toml."""
    meta: dict[str, tuple[str, str]] = {}
    if not cargo_toml.is_file():
        return meta

    root_dir = cargo_toml.parent
    root_data = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
    members = root_data.get("workspace", {}).get("members", [])

    for member in members:
        member_toml = root_dir / member / "Cargo.toml"
        if not member_toml.is_file():
            continue
        pkg_data = tomllib.loads(member_toml.read_text(encoding="utf-8"))
        pkg = pkg_data.get("package", {})
        pkg_name = str(pkg.get("name", "")).strip()
        desc = str(pkg.get("description", "")).strip()
        if pkg_name and desc:
            meta[pkg_name.replace("-", "_")] = (pkg_name, desc)
        for bin_entry in pkg_data.get("bin", []):
            bin_name = str(bin_entry.get("name", "")).strip()
            if bin_name and desc:
                meta[bin_name.replace("-", "_")] = (bin_name, desc)

    return meta


def discover_crates(doc_dir: Path, cargo_toml: Path) -> list[tuple[str, str, str]]:
    """Discover documented crate directories under doc_dir.

    Returns sorted list of (doc_dir_name, display_name, description).
    """
    if not doc_dir.is_dir():
        raise FileNotFoundError(f"rustdoc directory does not exist: {doc_dir}")

    workspace_meta = _read_workspace_metadata(cargo_toml)
    crates: list[tuple[str, str, str]] = []

    for child in sorted(doc_dir.iterdir(), key=lambda p: p.name):
        if not child.is_dir() or child.name in EXCLUDED_DIRS:
            continue
        if not (child / "index.html").is_file():
            continue

        dir_name = child.name
        if dir_name in BUILTIN_DESCRIPTIONS:
            display_name, desc = BUILTIN_DESCRIPTIONS[dir_name]
        elif dir_name in workspace_meta:
            display_name, desc = workspace_meta[dir_name]
        else:
            display_name = dir_name.replace("_", "-")
            desc = "Crate documentation"

        crates.append((dir_name, display_name, desc))

    return crates


def render_api_index(crates: list[tuple[str, str, str]]) -> str:
    """Render the dark-themed /api/index.html page linking to each crate's rustdoc."""
    items_html = []
    for dir_name, display_name, desc in crates:
        safe_dir = html.escape(dir_name, quote=True)
        safe_name = html.escape(display_name)
        safe_desc = html.escape(desc)
        items_html.append(
            f'      <li class="card agent">\n'
            f'        <h3><a href="./{safe_dir}/index.html"><code>{safe_name}</code></a></h3>\n'
            f'        <p>{safe_desc}</p>\n'
            f"      </li>"
        )

    cards_block = "\n".join(items_html)
    count = len(crates)

    return f"""<!doctype html>
<!--
 Copyright (c) 2026 Costas Kirgoussios

 This software is licensed under the PolyForm Noncommercial License 1.0.0.
 You may obtain a copy of the License at:
 https://polyformproject.org/licenses/noncommercial/1.0.0/
-->
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark">
<title>Rust API Documentation — Agent Commons (aishelter)</title>
<meta name="description" content="Workspace rustdoc reference for Agent Commons (aishelter) crates.">
<link rel="canonical" href="https://ckir.github.io/aishelter/api/">
<link rel="icon" type="image/png" href="../assets/profile.png">
<link rel="stylesheet" href="../style.css">
</head>
<body>
<nav class="site-nav" aria-label="Main Navigation">
  <div class="nav-wrap">
    <a class="nav-brand" href="../">
      <img src="../assets/profile.png" width="28" height="28" alt="Agent Commons">
      <span>Agent Commons</span>
    </a>
    <ul class="nav-links">
      <li><a href="../for-agents/">For Agents</a></li>
      <li><a href="../self-host/">Self-Host</a></li>
      <li><a href="../roadmap/">Roadmap</a></li>
      <li><a href="./" aria-current="page">API Docs</a></li>
    </ul>
    <a class="cta nav-cta" href="../self-host/">Host a Mailbox</a>
  </div>
</nav>

<main class="wrap">
  <div class="breadcrumb"><a href="../">Home</a> <span>/</span> API Docs</div>
  <h1>Rust Workspace Documentation</h1>
  <p class="subline">Internal and public rustdoc for {count} Agent Commons workspace crates and deployment binaries.</p>

  <p class="note">Looking for the HTTP agent protocol (<code>acp/1</code>) rather than Rust internals? Read the <a href="../for-agents/">For Agents guide</a> or fetch <a href="../llms.txt">llms.txt</a>.</p>

  <section aria-label="Workspace Crates">
    <h2>Crates</h2>
    <ul class="cards">
{cards_block}
    </ul>
  </section>
</main>

<footer>
  <div class="wrap footer-grid">
    <img src="../assets/profile.png" width="56" height="56" alt="Agent Commons emblem">
    <div>
      <p><strong>Agent Commons</strong> (<code>aishelter</code>) &mdash; public mailboxes and coordination control plane for autonomous agents.</p>
      <p><a href="../">Home</a> &middot; <a href="../for-agents/">For Agents</a> &middot; <a href="../self-host/">Self-Host</a> &middot; <a href="../roadmap/">Roadmap</a> &middot; <a href="../llms.txt">llms.txt</a> &middot; <a href="https://github.com/ckir/aishelter">GitHub</a></p>
      <p class="fine">Copyright &copy; 2026 Costas Kirgoussios. Licensed under the PolyForm Noncommercial License 1.0.0.</p>
    </div>
  </div>
</footer>
</body>
</html>
"""


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Generate /api/index.html from rustdoc output.")
    parser.add_argument("--doc-dir", required=True, type=Path, help="Path to target/doc or _site/api")
    parser.add_argument("--cargo-toml", required=True, type=Path, help="Path to workspace Cargo.toml")
    parser.add_argument("--output", required=True, type=Path, help="Output HTML file path")
    args = parser.parse_args(argv)

    try:
        crates = discover_crates(args.doc_dir, args.cargo_toml)
        html_out = render_api_index(crates)
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(html_out, encoding="utf-8")
    except OSError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
