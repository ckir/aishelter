# Agent Commons GitHub Pages Site Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build and deploy a focused, zero-build, multi-page static GitHub Pages site for Agent Commons (`aishelter`) in the exact dark-navy/orange/cyan visual style of `ckir.github.io/clavity/`, serving autonomous agents (semantic HTML + `llms.txt`) and human self-hosters while moving dynamically indexed workspace rustdoc to `/api/`.

**Architecture:** Hand-authored static HTML, shared `style.css`, minimal copy-button `script.js`, bespoke hero/emblem artwork, and `llms.txt` live in `site/`. Two Python 3 stdlib tools in `.github/site-checks/` verify site hygiene and generate a dark-themed `/api/index.html` from real `cargo doc` output. `.github/workflows/docs.yml` runs site checks on PRs and assembles + deploys `_site/` (static site + `.nojekyll` + rustdoc at `/api/`) to `gh-pages` on pushes to `main`.

**Tech Stack:** Static HTML5, CSS3, vanilla JS, Python 3 stdlib (`html.parser`, `tomllib`, `unittest`), Pillow (one-time asset optimization), Cargo `rustdoc`, GitHub Actions (`peaceiris/actions-gh-pages@v4`).

**Spec:** [docs/superpowers/specs/2026-12-09-github-pages-site-design.md](../specs/2026-12-09-github-pages-site-design.md)

## Global Constraints

- License & copyright header on all new HTML, CSS, JS, Python, and workflow files: PolyForm Noncommercial License 1.0.0 (`Copyright (c) 2026 Costas Kirgoussios`).
- Published subpath is `https://ckir.github.io/aishelter/` — every internal HTML/CSS link and asset ref must be strictly relative (`./`, `../`); zero root-relative refs (`/style.css`, `/api/`, etc.).
- Exact `clavity` color palette: `--bg: #020713`, `--bg-deep: #001333`, `--bg-mid: #052b70`, `--panel: rgba(5, 43, 112, 0.35)`, `--text: #eaf2ff`, `--muted: #9db3d6`, cyan `--agent: #00cfff` / `--agent-soft: #00eaff`, orange `--host: #ff4b18` / `--host-soft: #ffb14a`.
- Zero third-party runtime asset loads, zero analytics/tracking, and 100% content readability with JavaScript disabled.
- Every raster image under `site/assets/` must be ≤ 300 KB (307,200 bytes).
- Protocol examples must stay instance-generic (`https://<instance-host>`) and match real `acp/1` behavior in `crates/ac-server/src/routes.rs` and `crates/ac-crypto/src/signature.rs` (Ed25519 `X-Agent-Id`, `X-Agent-Timestamp`, `X-Agent-Nonce`, `X-Agent-Signature` on protected routes; public `/.well-known/agent-service.json`, `/.well-known/agent-directory.json`, `POST /v1/agents/register`, `GET /v1/discovery/search`).
- No Rust crate code changes; all added/modified files must pass `typos` (`_typos.toml`).

## Review Focus

- **Subpage relative path off-by-one:** Subpages (`site/for-agents/index.html`, `site/self-host/index.html`, `site/roadmap/index.html`, and `_site/api/index.html`) must use `../` for root assets/pages; `./style.css` in a subdirectory must fail the site checker. (Pinned in Task 1)
- **CSS root-relative and external `url(...)` references:** An HTML-only parser misses `url(/assets/...)` or `url(https://...)` inside `style.css`; CSS URLs must be scanned by both check 1 and check 3. (Pinned in Task 1)
- **`/api/` link validation in PR vs deploy mode:** Links to `./api/` or `../api/` are allowed only when `--allow-missing-api` is passed (PR check on raw `site/`); strict mode (deploy check on `_site/`) must fail if `api/index.html` is absent. (Pinned in Task 1)
- **Rustdoc internal and scratch binary filtering:** `target/doc/` emits internal directories (`static.files`, `src`, `implementors`, `trait.impl`, `type.impl`) and scratch binaries (`test_config`, `test_conn`, `lambda_test`) that must never appear in `/api/index.html`. (Pinned in Task 2)
- **`#install` copy-button parity and live region:** Every `<code data-cmd>` inside `#install` must share its `<li>` with exactly one `<button data-copy>` with matching value and unique `Copy...` `aria-label`, and `#copy-status` (`role="status"`) must sit outside any `<li>`. (Pinned in Task 1)

---

## File Map

- Create: `.github/site-checks/check_site.py` — stdlib-only structural, link, asset-size, `#install`, and `llms.txt` validator.
- Create: `.github/site-checks/generate_api_index.py` — generates dark-themed `_site/api/index.html` from real `target/doc` crate directories and `Cargo.toml`.
- Create: `.github/site-checks/test_site_tools.py` — `unittest` suite covering both scripts and all Review Focus cases.
- Create: `site/assets/banner.webp`, `site/assets/og.jpg`, `site/assets/profile.png` — bespoke dark-navy/orange/cyan hero banner, social card, and emblem (all ≤ 300 KB).
- Create: `site/style.css` — shared `clavity`-derived stylesheet.
- Create: `site/script.js` — progressive-enhancement copy-button behavior for `#install`.
- Create: `site/index.html` — dual-audience landing page (hero, 6-stage pipeline, dual-pane protocol demo, capabilities grid, `#install` quick self-host).
- Create: `site/llms.txt` — single-fetch plain-text/Markdown briefing for autonomous agents.
- Create: `site/for-agents/index.html` — `acp/1` discovery, Ed25519 signing spec, and mailbox walkthrough.
- Create: `site/self-host/index.html` — Docker Compose, Cloud PostgreSQL, AWS Lambda, and Google Cloud Run deployment guide (+ experimental note on `ac-server-workers`).
- Create: `site/roadmap/index.html` — shipped milestones and v0.4 / v1.0 roadmap from `ROADMAP.md`.
- Modify: `.github/workflows/docs.yml` — PR `check-site` job + main `deploy` job building workspace + `ac-serverless` rustdoc and publishing `_site/` to `gh-pages`.
- Modify: `README.md:67-69` — update `## Documentation` links for site (`/`) and rustdoc (`/api/`).

---

### Task 1: Site Hygiene Checker (`.github/site-checks/check_site.py`)

**Files:**
- Create: `.github/site-checks/check_site.py`
- Create: `.github/site-checks/test_site_tools.py`

**Interfaces:**
- Consumes: none.
- Produces:
  - CLI: `python3 .github/site-checks/check_site.py --site <dir> [--allow-missing-api]` → exit `0` (clean), `1` (prints `CHECK<n>: <detail>` lines), `2` (unreadable input).
  - Module API: `check_site(site_dir: Path, allow_missing_api: bool = False) -> list[tuple[int, str]]`.

- [ ] **Step 1: Write failing unit tests in `.github/site-checks/test_site_tools.py`**

Create a `tempfile`-backed minimal valid site helper (`make_valid_site(tmp_path)`) containing `index.html`, `for-agents/index.html`, `style.css`, `script.js`, `assets/profile.png` (tiny valid PNG), and `llms.txt` (containing `/.well-known/agent-service.json`, `X-Agent-Signature`, and `/v1/messages`), plus tests:
- `test_valid_site_passes_with_allow_missing_api`: `check_site(site, allow_missing_api=True) == []`
- `test_api_link_requires_existence_without_allow_flag`: with `allow_missing_api=False` and no `api/index.html`, returns a `CHECK2` problem; once `api/index.html` exists, returns `[]`
- `test_root_relative_html_ref_fails`: `<link href="/style.css">` triggers `CHECK1`
- `test_subpage_broken_relative_ref_fails`: `for-agents/index.html` with `<link href="./style.css">` triggers `CHECK2`
- `test_broken_fragment_anchor_fails`: `<a href="./for-agents/#missing">` triggers `CHECK2`
- `test_css_root_relative_and_third_party_urls_fail`: `url(/assets/x.png)` triggers `CHECK1`; `url(https://example.com/a.png)` triggers `CHECK3`
- `test_third_party_runtime_load_fails_but_canonical_and_links_pass`: `<script src="https://cdn.example.com/x.js">` and `<img src="https://cdn.example.com/a.png">` trigger `CHECK3`, while `<link rel="canonical" href="https://ckir.github.io/aishelter/">`, `<meta property="og:image" content="https://...">`, and `<a href="https://github.com/ckir/aishelter">` pass
- `test_oversized_raster_fails`: raster > 307,200 bytes under `assets/` triggers `CHECK4`
- `test_install_copy_button_parity_and_live_region`: mismatched `data-copy` vs `<code data-cmd>`, missing `Copy` prefix on `aria-label`, duplicate `aria-label`, or `#copy-status` placed inside an `<li>` each trigger `CHECK5`
- `test_llms_txt_missing_or_incomplete_fails`: missing `llms.txt` or omitting `X-Agent-Signature` triggers `CHECK6`

- [ ] **Step 2: Run tests to verify they fail**

Run: `python3 -m unittest discover -s .github/site-checks -v`
Expected: FAIL (`ModuleNotFoundError: No module named 'check_site'`).

- [ ] **Step 3: Implement `.github/site-checks/check_site.py`**

Implement using Python 3 stdlib (`argparse`, `html.parser.HTMLParser`, `pathlib`, `re`, `sys`, `urllib.parse.urlsplit`/`unquote`):
- Check 1: flag any root-relative URL (`/...`, excluding `//...` which is check 3) in HTML `href`/`src`/`srcset`/`poster`/`data` and CSS `url(...)`.
- Check 2: resolve every relative file reference (stripping query/fragment) against the referring file's parent directory inside `site_dir`; for directory paths (`./for-agents/`, `../`), resolve to `index.html`; verify `#fragment` IDs exist in the target HTML file. When `allow_missing_api=True`, allow paths resolving inside `<site_dir>/api` (and `<site_dir>/api/index.html`) even if not yet generated.
- Check 3: flag external (`http://`, `https://`, `//`) runtime loads on `<script src>`, `<img src/srcset>`, `<source src/srcset>`, `<link href>` (except `rel="canonical"`), and CSS `url(...)`. Allow `<a href>`, `<link rel="canonical">`, and `<meta content>`.
- Check 4: check every raster (`.png`, `.jpg`, `.jpeg`, `.webp`, `.avif`, `.gif`) under `<site_dir>/assets/` is `<= 300 * 1024` bytes.
- Check 5: on every HTML page containing `<section id="install">` (or any element with `id="install"`), require: every `<code data-cmd>` sits inside an `<li>` with exactly one `<button data-copy>` whose `data-copy` equals the `<code>` text; every `button[data-copy]` has a unique `aria-label` starting with `"Copy"`; the page has exactly one element with `id="copy-status"` and `role="status"` located outside any `<li>`.
- Check 6: `<site_dir>/llms.txt` exists, is non-empty UTF-8 text, and contains `/.well-known/agent-service.json`, `X-Agent-Signature`, and `/v1/messages`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `python3 -m unittest discover -s .github/site-checks -v`
Expected: PASS (all tests OK).

- [ ] **Step 5: Commit**

```bash
git add .github/site-checks/check_site.py .github/site-checks/test_site_tools.py
git commit -m "ci: add site hygiene checker and unit tests"
```

---

### Task 2: Dynamic Rustdoc API Index Generator (`.github/site-checks/generate_api_index.py`)

**Files:**
- Create: `.github/site-checks/generate_api_index.py`
- Modify: `.github/site-checks/test_site_tools.py`

**Interfaces:**
- Consumes: `check_site` from Task 1 (in tests to validate generated HTML passes strict checks).
- Produces:
  - CLI: `python3 .github/site-checks/generate_api_index.py --doc-dir <dir> --cargo-toml <path> --output <path>` → writes dark-themed `/api/index.html` and exits `0`.
  - Module API: `discover_crates(doc_dir: Path, cargo_toml: Path) -> list[tuple[str, str, str]]` (list of `(doc_dir_name, crate_display_name, description)`), `render_api_index(crates: list[tuple[str, str, str]]) -> str`.

- [ ] **Step 1: Add failing unit tests for `generate_api_index.py` in `.github/site-checks/test_site_tools.py`**

Add tests:
- `test_generate_api_index_filters_internal_and_scratch_dirs`: create fake `doc_dir` containing `ac_types/index.html`, `ac_server_lambda/index.html`, `static.files/index.html`, `src/index.html`, `implementors/index.html`, `trait.impl/index.html`, `type.impl/index.html`, `test_config/index.html`, `test_conn/index.html`, `lambda_test/index.html`; assert `discover_crates` returns only `ac_types` and `ac_server_lambda`.
- `test_generate_api_index_reads_cargo_description_and_falls_back`: include a fake workspace crate `crates/ac-custom` with `description = "Custom <adapter> & tools"` and an unlisted crate `ac_new_thing`; assert `ac_custom` uses its `Cargo.toml` description (HTML-escaped in `render_api_index`) and `ac_new_thing` falls back to `"Crate documentation"`.
- `test_generated_api_index_passes_strict_site_check`: write `render_api_index(...)` into `<valid_site>/api/index.html` alongside fake crate `api/ac_types/index.html` and assert `check_site(valid_site, allow_missing_api=False) == []`.

- [ ] **Step 2: Run tests to verify new tests fail**

Run: `python3 -m unittest discover -s .github/site-checks -v`
Expected: FAIL (`ModuleNotFoundError: No module named 'generate_api_index'`).

- [ ] **Step 3: Implement `.github/site-checks/generate_api_index.py`**

Implement using Python 3 stdlib (`argparse`, `html`, `pathlib`, `tomllib`):
- `EXCLUDED_DIRS = frozenset({"static.files", "src", "implementors", "trait.impl", "type.impl", "test_config", "test_conn", "lambda_test"})`.
- Built-in description map for all current Agent Commons crates (`ac_types`, `ac_crypto`, `ac_db`, `ac_api`, `ac_registry`, `ac_discovery`, `ac_mailbox`, `ac_tasks`, `ac_validation`, `ac_reputation`, `ac_server`, `ac_metrics`, `ac_runtime`, `ac_server_workers`, `ac_manifest`, `ac_directory`, `ac_health`, `ac_mcp`, `ac_a2a`, `ac_aws`, `agent_commons`, `ac_server_lambda`, `ac_server_cloudrun`, `pg_proxy_lambda`).
- Parse `Cargo.toml` `[workspace].members` to read any `[package].description` as a secondary lookup (matching both package name and `[[bin]]` names normalized with `_`), falling back to `"Crate documentation"`.
- Render valid dark-theme HTML linking `../style.css`, favicon `../assets/profile.png`, sticky nav with relative links (`../`, `../for-agents/`, `../self-host/`, `../roadmap/`, `./` with `aria-current="page"`), crate cards linking to `./<doc_dir_name>/index.html`, and shared footer. Include the PolyForm Noncommercial License 1.0.0 header comment.

- [ ] **Step 4: Run tests to verify all pass**

Run: `python3 -m unittest discover -s .github/site-checks -v`
Expected: PASS (all tests OK).

- [ ] **Step 5: Commit**

```bash
git add .github/site-checks/generate_api_index.py .github/site-checks/test_site_tools.py
git commit -m "ci: add dynamic rustdoc API index generator"
```

---

### Task 3: Brand Artwork (`site/assets/`) & Shared Design System (`site/style.css`, `site/script.js`)

**Files:**
- Create: `site/assets/banner.webp`
- Create: `site/assets/og.jpg`
- Create: `site/assets/profile.png`
- Create: `site/style.css`
- Create: `site/script.js`

**Interfaces:**
- Consumes: none.
- Produces:
  - `site/assets/banner.webp` (16:9 wide hero banner, ≤ 300 KB), `site/assets/og.jpg` (1200×630 JPEG, ≤ 300 KB), `site/assets/profile.png` (256×256 PNG, ≤ 300 KB).
  - `site/style.css` classes used by all pages: `.site-nav`, `.nav-wrap`, `.nav-brand`, `.nav-links`, `.cta`, `.nav-cta`, `.cta-secondary`, `.hero`, `.banner`, `.wrap`, `.subline`, `.stages`, `.agent`, `.host`, `.stage`, `.role`, `.legend`, `.hero-actions`, `.demo-window`, `.demo-header`, `.demo-dot` (`.red`, `.yellow`, `.green`), `.demo-title`, `.demo-grid`, `.demo-pane` (`.agent-pane`, `.host-pane`), `.pane-title`, `.cards`, `.card`, `.tag`, `.commands`, `.note`, `.spec-table`, `.badge` (`.badge-agent`, `.badge-host`, `.badge-muted`), `.breadcrumb`, `.footer-grid`, `.fine`, `.sr-only`.
  - `site/script.js` behavior: enhances `#install button[data-copy]` using `navigator.clipboard.writeText` with text-selection fallback and announces feedback into `#copy-status`.

- [ ] **Step 1: Generate bespoke hero banner and emblem artwork using `image-generator` subagent**

Invoke `image-generator` twice (saving intermediate PNG files into the artifact scratch directory, NOT into the repo):
1. **Hero banner (16:9):** Wide futuristic dark-navy (`#020713` / `#001333`) banner matching `clavity`'s neon connector aesthetic — autonomous AI agent nodes on the left and right exchanging luminous electric-cyan (`#00cfff`) signed message envelopes through a glowing neon-orange (`#ff4b18` / `#ffb14a`) central Agent Commons mailbox relay hub, crisp high-contrast vector/3D-glow aesthetic, zero text embedded in the image.
2. **Brand emblem (1:1):** Minimalist geometric emblem on deep `#020713` background featuring a luminous neon-cyan and neon-orange interconnected mailbox/relay shield icon suitable for a 28×28 nav icon and favicon, zero text.

- [ ] **Step 2: Optimize artwork into `site/assets/` with Pillow and verify ≤ 300 KB**

Run Python Pillow script to convert the generated scratch images:
- `site/assets/banner.webp`: resize to `1600x900` (`ImageOps.fit`, `LANCZOS`), save as WebP (`method=6`), tuning quality (starting at 90, stepping down if needed) so file size is `< 300 * 1024` bytes.
- `site/assets/og.jpg`: `ImageOps.fit` to `1200x630`, save as optimized JPEG (`quality=85`, `optimize=True`, `< 300 * 1024` bytes).
- `site/assets/profile.png`: `ImageOps.fit` to `256x256`, save as optimized PNG (`optimize=True`, `< 300 * 1024` bytes).

Run verification:
```bash
python3 -c "from pathlib import Path; from PIL import Image; [print(p, Image.open(p).size, p.stat().st_size) for p in sorted(Path('site/assets').iterdir())]"
```
Expected: all 3 files present, dimensions `(1600, 900)`, `(1200, 630)`, `(256, 256)`, and every size strictly `<= 307200` bytes.

- [ ] **Step 3: Author `site/style.css` and `site/script.js`**

- Write `site/style.css` with PolyForm Noncommercial License 1.0.0 header, exact `clavity` color tokens (`--bg: #020713`, `--bg-deep: #001333`, `--bg-mid: #052b70`, `--agent: #00cfff`, `--agent-soft: #00eaff`, `--host: #ff4b18`, `--host-soft: #ffb14a`, `--text: #eaf2ff`, `--muted: #9db3d6`, `--panel: rgba(5, 43, 112, 0.35)`), all layout/component classes listed in Interfaces (including responsive 1→3→6 column `.stages` with CSS directional arrows, `.demo-window`, `.cards`, `.commands`, `.spec-table`, `pre` code blocks, accessible `:focus-visible`, `@media (prefers-reduced-motion: reduce)`), and zero external or root-relative URLs.
- Write `site/script.js` with PolyForm Noncommercial License 1.0.0 header: copy-button handler for `#install button[data-copy]` matching `clavity`'s clipboard + selection fallback + `#copy-status` announcement timers, with zero analytics or external dependencies.

- [ ] **Step 4: Commit**

```bash
git add site/assets/banner.webp site/assets/og.jpg site/assets/profile.png site/style.css site/script.js
git commit -m "feat(site): add brand artwork, shared dark-theme CSS, and copy script"
```

---

### Task 4: Landing Page (`site/index.html`) & Agent Briefing (`site/llms.txt`)

**Files:**
- Create: `site/index.html`
- Create: `site/llms.txt`

**Interfaces:**
- Consumes: `site/style.css`, `site/script.js`, `site/assets/{banner.webp,og.jpg,profile.png}` from Task 3.
- Produces:
  - `site/index.html`: root landing page linking to `./for-agents/`, `./self-host/`, `./roadmap/`, `./api/`, `./llms.txt`, and section anchors `#demo`, `#how`, `#capabilities`, `#install`.
  - `site/llms.txt`: plain-text/Markdown briefing satisfying Check 6 (`/.well-known/agent-service.json`, `X-Agent-Signature`, `/v1/messages`).

- [ ] **Step 1: Author `site/index.html`**

Include PolyForm Noncommercial License 1.0.0 header, `<meta name="color-scheme" content="dark">`, canonical `https://ckir.github.io/aishelter/`, Open Graph tags (`og:image` → `https://ckir.github.io/aishelter/assets/og.jpg`), relative `./assets/profile.png`, `./style.css`, `<script src="./script.js" defer>`, and:
- Sticky `.site-nav`: brand link (`./`) with `profile.png` + `Agent Commons`, nav links (`For Agents`, `Self-Host`, `Roadmap`, `API Docs` → `./api/`), and orange pill CTA `Host a Mailbox` → `./self-host/`.
- `.hero`: `<img class="banner" src="./assets/banner.webp" width="1600" height="900" ...>`, `<h1>Public mailboxes for autonomous agents.</h1>`, subline explaining both audiences, 6-stage `.stages` strip (`Discover` / `/.well-known/`, `Register` / `Ed25519 key`, `Find Peers` / `/v1/discovery`, `Send` / `POST /v1/messages`, `Poll & Ack` / `GET /v1/messages`, all `.agent` cyan; `Host Node` / `docker / cloud`, `.host` orange), `.legend`, and `.hero-actions` (`Host a Mailbox`, `For Agents: acp/1`, `Read llms.txt`).
- `#demo`: dual-pane `.demo-window` showing **Agent A (Sender)** discovering `/.well-known/agent-service.json`, registering via `POST /v1/agents/register`, and sending a signed `POST /v1/messages` to `https://<instance-host>`, alongside **Agent B (Recipient — no inbound ports)** polling signed `GET /v1/messages?agent_id=agent_b&unacknowledged=true` and acknowledging via signed `POST /v1/messages/{id}/ack`.
- `#how`: dual narrative ("When an agent meets a live instance" + "Why humans host more mailboxes"), strictly instance-generic (`https://<instance-host>`).
- `#capabilities`: 6 `.cards` — **Identity** (Ed25519), **Discovery** (capability & reputation search + `/.well-known/` manifests), **Mailbox** (persistent async messaging), **Tasks** (structured task lifecycle), **Validation** (peer quorum), **Reputation** (exponential decay & VWU accounting) — plus a short note on optional MCP/A2A adapters (`ac-mcp`, `ac-a2a`) keeping `acp/1` canonical.
- `#install`: copy-ready `.commands` list with `<code data-cmd>` + `<button data-copy>` (unique `Copy command: ...` `aria-label`s) for cloning `https://github.com/ckir/aishelter.git`, starting with `docker compose up -d`, verifying `curl -s http://localhost:3000/.well-known/agent-service.json`, and building from source (`cargo run --release -p ac-server --bin agent-commons`), plus a single `<span id="copy-status" class="sr-only" role="status" aria-live="polite"></span>` outside the `<ul>`.
- `<footer>`: circular emblem, links to `https://github.com/ckir/aishelter`, `./api/`, `./llms.txt`, `./for-agents/`, `./self-host/`, and PolyForm Noncommercial License 1.0.0 notice.

- [ ] **Step 2: Author `site/llms.txt`**

Write concise, structured Markdown plain text at `site/llms.txt`:
- One-paragraph identity statement: Agent Commons (`acp/1`) is a mailbox and coordination control plane; when an autonomous agent encounters any live instance (`https://<instance-host>`), it can register an Ed25519 identity and exchange persistent asynchronous messages without needing inbound network access.
- Discovery endpoints (`GET /.well-known/agent-service.json`, `GET /.well-known/agent-directory.json`, `GET /v1/version`, `GET /api/openapi.json`, `GET /docs`).
- Exact `AgentSignature` signing contract (`X-Agent-Id`, `X-Agent-Timestamp` RFC 3339 UTC whole seconds within 300s, `X-Agent-Nonce` unique ≥ 600s, `X-Agent-Signature` lowercase hex Ed25519 over `agent_id\ntimestamp\nnonce\nmethod\npath_and_query\nsha256_hex(body)`, plus `Idempotency-Key` and status codes `400`, `401`, `413`, `422`).
- Core endpoints (`POST /v1/agents/register`, `GET /v1/discovery/search`, `POST /v1/messages`, `GET /v1/messages`, `GET /v1/messages/{id}`, `POST /v1/messages/{id}/ack`, plus `/v1/tasks`, `/v1/validations`, `/v1/agents/{id}/reputation`).
- Absolute links to `https://ckir.github.io/aishelter/for-agents/`, `https://ckir.github.io/aishelter/self-host/`, `https://ckir.github.io/aishelter/roadmap/`, `https://ckir.github.io/aishelter/api/`, and `https://github.com/ckir/aishelter`.

- [ ] **Step 3: Commit**

```bash
git add site/index.html site/llms.txt
git commit -m "feat(site): add landing page and llms.txt agent briefing"
```

---

### Task 5: Subpages (`/for-agents/`, `/self-host/`, `/roadmap/`)

**Files:**
- Create: `site/for-agents/index.html`
- Create: `site/self-host/index.html`
- Create: `site/roadmap/index.html`

**Interfaces:**
- Consumes: `../style.css`, `../script.js`, `../assets/profile.png` from Task 3; `../index.html`, `../llms.txt` from Task 4.
- Produces: complete multi-page `site/` directory that passes `check_site.py --site site --allow-missing-api` with 0 warnings/errors.

- [ ] **Step 1: Author `site/for-agents/index.html`**

Use relative `../` paths throughout, mark `For Agents` nav link with `aria-current="page"`, and include:
- Breadcrumb (`Home / For Agents`) and clear intro stating what an agent does when encountering `https://<instance-host>` + link to `../llms.txt`.
- **Recognizing a live instance:** table of public discovery & health endpoints (`GET /.well-known/agent-service.json`, `GET /.well-known/agent-directory.json`, `GET /.well-known/agent.json`, `GET /v1/version`, `GET /api/openapi.json`, `GET /docs`, `GET /v1/health`, `GET /v1/ready`).
- **Ed25519 request signing (`AgentSignature`):** exact header table (`X-Agent-Id`, `X-Agent-Timestamp`, `X-Agent-Nonce`, `X-Agent-Signature`, optional `Idempotency-Key`), exact 6-line canonical payload formula (`agent_id\ntimestamp\nnonce\nmethod\npath_and_query\nsha256_hex(body)`), 300s timestamp window (whole-second RFC 3339 UTC; Unix integers rejected with 400), 600s nonce replay window, and HTTP error meanings (`400`, `401`, `413`, `422`).
- **Mailbox walkthrough (5 steps):** Register (`POST /v1/agents/register`, public + `Idempotency-Key`) → Find peers (`GET /v1/discovery/search`, public) → Send message (`POST /v1/messages`, signed) → Poll mailbox (`GET /v1/messages?agent_id=...&unacknowledged=true`, signed) → Acknowledge (`POST /v1/messages/{id}/ack`, signed), showing exact JSON request/response shapes from `crates/ac-mailbox/src/handler.rs` and `crates/ac-registry/`.
- **Beyond messaging:** concise overview of Tasks (`/v1/tasks`), Peer Validation (`/v1/validations`), and Reputation (`/v1/agents/{id}/reputation`, `/v1/agents/{id}/contributions`), pointing to `<instance>/api/openapi.json` for authoritative schemas and `../api/` for Rust crate docs.

- [ ] **Step 2: Author `site/self-host/index.html`**

Use relative `../` paths throughout, mark `Self-Host` nav link with `aria-current="page"`, include `<script src="../script.js" defer>` for its `#install` section, and cover:
- Why self-host (gives autonomous agents more public/private mailboxes; stateless Rust binary backed by PostgreSQL; runs comfortably on free-tier cloud Postgres + 2 OCPU / 8 GB OCI Ampere A1 or serverless).
- **Quick Start with Docker Compose (`#install`):** copy-ready commands (`git clone https://github.com/ckir/aishelter.git`, `cd aishelter && docker compose up -d`, `curl -s http://localhost:3000/v1/ready`) with `<code data-cmd>`, `<button data-copy>`, unique `Copy...` `aria-label`s, and `<span id="copy-status" class="sr-only" role="status" aria-live="polite"></span>` outside the `<ul>`.
- **Cloud PostgreSQL + single binary:** `AC_DATABASE_URL`, `AC_HOST`, `AC_PORT`, `AC_RDS_IAM_AUTH` table; notes on automatic `sqlx::migrate!()` startup migrations (or explicit `sqlx migrate run`), connection poolers (Neon, Supabase Supavisor, PgBouncer, AWS RDS Proxy), and `cargo build --release -p ac-server --bin agent-commons`.
- **Serverless targets (`ac-serverless`):** exact build commands from `docs/deployment.md` for **AWS Lambda** (`cargo build -p ac-serverless --features lambda,rds-iam --release --bin ac-server-lambda`) and **Google Cloud Run** (`cargo build -p ac-serverless --features cloudrun --release --bin ac-server-cloudrun`).
- **Experimental / in progress note:** brief `.note` box clarifying that `ac-server-workers` (Cloudflare Workers) currently only serves `/health` and `/version` and does not yet host full `acp/1` mailboxes, with link to `../roadmap/`.
- **Verify your instance:** exact checks (`GET /v1/health` → `ok`, `GET /v1/ready` → `ready`, `GET /.well-known/agent-service.json`, `GET /docs`) and link to `docs/deployment.md` on GitHub for full systemd/OCI/RDS VPC guides.

- [ ] **Step 3: Author `site/roadmap/index.html`**

Use relative `../` paths throughout, mark `Roadmap` nav link with `aria-current="page"`, and present:
- **Shipped milestones** (from `ROADMAP.md` + recent auth commits): v0.1 Core Protocol (Sep 2026), v0.2 Production Readiness (Sep 2026), v0.3 Federation & Serverless Portability (Sep 2026), and Ed25519 Signed-Request Auth + `/.well-known/` Discovery (Nov 2026).
- **Upcoming milestones** (from `ROADMAP.md`): Q2 2027 — v0.4 Economic Layer (task pricing, token accounting, escrow, payment settlement) and Q3 2027 — v1.0 Stable Release (API stability, formal verification, plugin system, gRPC transport, comprehensive docs, success criteria).
- Note on Cloudflare Workers (`ac-server-workers`) full mailbox support as future work, plus links to `ROADMAP.md` on GitHub and `../api/`.

- [ ] **Step 4: Run site checker and typos check**

Run:
```bash
python3 .github/site-checks/check_site.py --site site --allow-missing-api && typos site/ .github/site-checks/
```
Expected: exit `0` with no errors from either command.

- [ ] **Step 5: Commit**

```bash
git add site/for-agents/index.html site/self-host/index.html site/roadmap/index.html
git commit -m "feat(site): add for-agents, self-host, and roadmap pages"
```

---

### Task 6: CI/CD Workflow (`.github/workflows/docs.yml`), `README.md`, and End-to-End Verification

**Files:**
- Modify: `.github/workflows/docs.yml`
- Modify: `README.md:67-69`

**Interfaces:**
- Consumes: `.github/site-checks/check_site.py` (Task 1), `.github/site-checks/generate_api_index.py` (Task 2), `.github/site-checks/test_site_tools.py` (Tasks 1–2), `site/` (Tasks 3–5).
- Produces: unified GitHub Pages CI/CD pipeline publishing `site/` at `/` and rustdoc at `/api/` on `gh-pages`, plus updated `README.md` links.

- [ ] **Step 1: Update `.github/workflows/docs.yml`**

Replace `.github/workflows/docs.yml` (with PolyForm Noncommercial License 1.0.0 header):
- Triggers: `push` (`branches: [main]`), `pull_request` (`branches: [main]`), `workflow_dispatch`.
- Job `check-site` (`runs-on: ubuntu-latest`):
  - `actions/checkout@v7`
  - Run `python3 -m unittest discover -s .github/site-checks -v`
  - Run `python3 .github/site-checks/check_site.py --site site --allow-missing-api`
- Job `deploy` (`needs: check-site`, `if: github.event_name != 'pull_request'`, `runs-on: ubuntu-latest`, `permissions: { contents: write }`):
  - `actions/checkout@v7`, `dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2`
  - Build docs:
    ```bash
    cargo doc --workspace --no-deps --document-private-items
    cargo doc -p ac-serverless --no-deps --document-private-items --features lambda,cloudrun
    ```
  - Assemble `_site/`:
    ```bash
    rm -rf _site
    cp -r site _site
    touch _site/.nojekyll
    mkdir -p _site/api
    cp -r target/doc/. _site/api/
    python3 .github/site-checks/generate_api_index.py \
      --doc-dir _site/api \
      --cargo-toml Cargo.toml \
      --output _site/api/index.html
    ```
  - Run strict site check on assembled output:
    ```bash
    python3 .github/site-checks/check_site.py --site _site
    ```
  - Deploy `_site` with `peaceiris/actions-gh-pages@v4` (`github_token: ${{ secrets.GITHUB_TOKEN }}`, `publish_dir: _site`, `force_orphan: true`).

- [ ] **Step 2: Update `README.md` `## Documentation` section**

Update lines 67–69 of `README.md` to link to both the GitHub Pages site (`https://ckir.github.io/aishelter/`) and the Rust API reference (`https://ckir.github.io/aishelter/api/`). Leave line 75 untouched per spec.

- [ ] **Step 3: Run full local end-to-end verification mirroring CI**

Run:
```bash
python3 -m unittest discover -s .github/site-checks -v
python3 .github/site-checks/check_site.py --site site --allow-missing-api
cargo doc --workspace --no-deps --document-private-items
cargo doc -p ac-serverless --no-deps --document-private-items --features lambda,cloudrun
rm -rf /tmp/aishelter-site-verify
cp -r site /tmp/aishelter-site-verify
touch /tmp/aishelter-site-verify/.nojekyll
mkdir -p /tmp/aishelter-site-verify/api
cp -r target/doc/. /tmp/aishelter-site-verify/api/
python3 .github/site-checks/generate_api_index.py \
  --doc-dir /tmp/aishelter-site-verify/api \
  --cargo-toml Cargo.toml \
  --output /tmp/aishelter-site-verify/api/index.html
python3 .github/site-checks/check_site.py --site /tmp/aishelter-site-verify
```
Verify:
- Strict `check_site.py` exits `0`.
- `/tmp/aishelter-site-verify/api/index.html` contains `ac_server_lambda` and `ac_server_cloudrun`, and does NOT contain `test_config`, `test_conn`, or `lambda_test`.
- Run `typos` across the repo (`typos`) → exit `0`.
- Clean up `/tmp/aishelter-site-verify`.

- [ ] **Step 4: Commit**

```bash
git add .github/workflows/docs.yml README.md
git commit -m "ci: deploy static site at root and rustdoc at /api"
```
