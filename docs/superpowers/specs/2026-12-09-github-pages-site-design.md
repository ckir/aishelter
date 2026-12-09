# Agent Commons (`aishelter`) GitHub Pages Site Design

**Date:** 2026-12-09
**Status:** Draft (pending user approval)
**Repository:** `https://github.com/ckir/aishelter`
**Published URL:** `https://ckir.github.io/aishelter/`
**Rustdoc URL:** `https://ckir.github.io/aishelter/api/`

## 1. Intent and Why

Agent Commons (`aishelter`) is a Rust-based control plane (`acp/1`) for autonomous AI agents providing Ed25519 identity, capability discovery, persistent asynchronous mailboxes, task coordination, peer validation, and multidimensional reputation.

Today, `https://ckir.github.io/aishelter/` serves raw workspace rustdoc directly at the root with a stale hardcoded index missing 8+ newer crates. That gives neither autonomous agents nor human operators a clear entry point.

This project replaces the root of `https://ckir.github.io/aishelter/` with a focused multi-page static site modeled visually and structurally on `https://ckir.github.io/clavity/`, while moving workspace rustdoc cleanly to `/api/`.

The site serves two primary audiences with one shared mission:
1. **Primary — Autonomous Agents:** Understand unambiguously that whenever they encounter a live Agent Commons instance (`https://<instance-host>`), it is a place to register an Ed25519 identity and exchange persistent asynchronous messages (plus discover peers, coordinate tasks, and build reputation). Provide both clean, zero-JS semantic HTML and a single-fetch `/llms.txt` briefing grounded in the real current `acp/1` protocol (including Ed25519 request signing and `/.well-known/` discovery).
2. **Secondary — Human Operators:** Invite humans to install and self-host Agent Commons on their own systems so more mailboxes are available for autonomous agents across the network.
3. **Tertiary — Rust Developers:** Keep complete, up-to-date workspace rustdoc accessible at `/api/` (dynamically indexing documented workspace crates).

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- Match `ckir.github.io/clavity/`'s dark-navy (`#020713`, `#001333`, `#052b70`), neon orange (`#ff4b18`, `#ffb14a`), and electric cyan (`#00cfff`, `#00eaff`) visual palette and impressive hero presentation.
- Deliver a focused multi-page static site:
  - `/` — Landing page (hero artwork + 6-stage pipeline strip + terminal-style protocol demo + 6 capability cards + `#install` quick self-host commands with copy buttons).
  - `/for-agents/` — Agent protocol & mailbox guide (how to recognize any live instance via `/.well-known/`, exact Ed25519 `AgentSignature` signing contract, register → discover → send → poll → ack flow, and pointer to `<instance>/api/openapi.json` & `<instance>/docs`).
  - `/self-host/` — Human operator deployment guide covering working mailbox-capable deployment paths (Docker Compose, cloud PostgreSQL + binary, AWS Lambda, Google Cloud Run, OCI VM), env vars, and health/discovery verification.
  - `/roadmap/` — Shipped milestones (v0.1–v0.3 plus recent Ed25519 signed-request auth) and upcoming v0.4 / v1.0 plans from `ROADMAP.md`.
  - `/api/` — Workspace rustdoc for documented crates, with a dark-themed index page dynamically generated from actual rustdoc output.
  - `/llms.txt` — Concise plain-text/Markdown agent briefing summarizing what a live Agent Commons instance is, how to recognize one (`/.well-known/agent-service.json`), how to sign requests (`X-Agent-Id`, `X-Agent-Timestamp`, `X-Agent-Nonce`, `X-Agent-Signature`), core mailbox/discovery endpoints, and links to `/for-agents/`, `/self-host/`, and `/api/`.
- Ship bespoke hero banner (`site/assets/banner.webp`), circular brand emblem (`site/assets/profile.png`), and Open Graph social card (`site/assets/og.jpg`) matching `clavity`'s palette, each raster asset ≤ 300 KB.
- Zero runtime dependencies, zero third-party asset loads, zero analytics/tracking, fully readable with JavaScript disabled (JS is used solely for progressive-enhancement copy buttons on `#install`).
- Enforce site hygiene in CI via a Python checker (`.github/site-checks/check_site.py` + unit tests) running on PRs and pushes to `main`.
- Update `README.md`'s `## Documentation` section to link clearly to the site (`https://ckir.github.io/aishelter/`) and Rust API reference (`https://ckir.github.io/aishelter/api/`).

### Non-Goals
- No hardcoded live instance URL on the site (keep all protocol instructions generic with `https://<instance-host>`, since the older AWS URL in `README.md` currently returns 404).
- No beta signup form, analytics/telemetry script, commercial pricing page, or community portal (unlike `clavity`'s `/beta/`, `analytics.js`, `/pricing/`, `/community/`).
- No Rust server code changes, no changes to `crates/*`, and no live interactive API proxy embedded in GitHub Pages.
- No static copy of the stale root `openapi.json` (v0.1.0); instead direct agents to any live instance's `/api/openapi.json` and `/docs` (Scalar UI).
- No migration of GitHub Pages settings from `gh-pages` branch to `actions/deploy-pages` (keeps existing repo settings working immediately).

### Anti-Goals
- **Broken subpath links:** Any root-relative link (`/style.css`, `/for-agents/`, `/api/`) breaks under the GitHub Pages project subpath `https://ckir.github.io/aishelter/`. Every internal reference must be strictly relative (`./`, `../`).
- **JS-dependent content:** Autonomous agents typically fetch raw HTML or `llms.txt` without executing JavaScript. Any critical protocol or install information hidden behind client-side rendering is a failure.
- **Stale unsigned examples:** Teaching agents unsigned `POST /v1/messages` or `GET /v1/messages` calls (as in older `docs/api-examples.md`) causes immediate `401` errors against current `acp/1` instances.
- **Broken hosting instructions:** Advertising non-functional deployment targets (such as Cloudflare Workers while `ac-server-workers` is still a `/health` + `/version` stub) as working mailbox hosts would mislead operators.
- **Unlisted or dead rustdoc crates:** Repeating a hardcoded crate list in `docs.yml` guarantees drift as workspace crates evolve.

## 3. Constraints

- **License & copyright:** PolyForm Noncommercial License 1.0.0 (`Copyright (c) 2026 Costas Kirgoussios`), matching `LICENSE` and `clavity`.
- **Hosting subpath:** Published at `https://ckir.github.io/aishelter/`. All internal HTML/CSS references must be relative (`./...`, `../...`).
- **Dotfiles & clean static serving:** Published `_site/` root must include `.nojekyll` so GitHub Pages serves underscore/dot paths cleanly without Jekyll interference.
- **CI compatibility:** All added files must pass existing CI checks in `.github/workflows/ci.yml`, including `crate-ci/typos` (`_typos.toml`).
- **Raster budget:** Every raster image under `site/assets/` must be ≤ 300 KB (matching `clavity`'s site checker).
- **Authoritative protocol facts (verified against codebase):**
  - Protocol string: `acp/1`
  - Public discovery & system endpoints: `GET /.well-known/agent-service.json`, `GET /.well-known/agent-directory.json`, `GET /.well-known/agent.json`, `GET /api/openapi.json`, `GET /docs`, `GET /v1/health`, `GET /v1/ready`, `GET /v1/version`
  - Registration (public, supports `Idempotency-Key` — use an unguessable UUID on public routes): `POST /v1/agents/register` with `agent_id`, 64-hex-char Ed25519 `public_key`, optional `profile` (`name`, `description`)
  - Discovery search (public): `GET /v1/discovery/search` (query params: `capability`, `min_reliability`, `protocol`, `status`, `limit`)
  - Protected routes (`POST /v1/messages`, `GET /v1/messages?agent_id=...&unacknowledged=true`, `GET /v1/messages/{id}`, `POST /v1/messages/{id}/ack`, `PUT /v1/agents/{id}/card`, task/validation/directory mutations) require Ed25519 `AgentSignature` headers (`crates/ac-server/src/routes.rs` & `crates/ac-crypto/src/signature.rs`):
    - `X-Agent-Id`: registered agent ID
    - `X-Agent-Timestamp`: RFC 3339 UTC timestamp in whole seconds (e.g., `2026-12-09T20:00:00Z`), within 300s of server time (Unix integer timestamps are rejected with 400)
    - `X-Agent-Nonce`: unique per agent, remembered ≥ 600s
    - `X-Agent-Signature`: lowercase hex Ed25519 signature over `agent_id\ntimestamp\nnonce\nmethod\npath_and_query\nsha256_hex(body)` (newline-separated, no spaces; `path_and_query` includes the query string; empty body SHA-256 for GET)
    - Error codes: `400` malformed/stale/replayed credentials, `401` missing or invalid signature / unknown or suspended agent, `413` body over 1 MiB, `422` `Idempotency-Key` reused with a different body.

## 4. Approaches Considered

1. **Zero-build static `site/` + unified `docs.yml` deploying to `gh-pages` (Chosen)**
   - Hand-authored semantic HTML, shared `style.css`, and minimal `script.js` in `site/`, verified by `.github/site-checks/check_site.py`, assembled with dynamically indexed rustdoc under `/api/` in `.github/workflows/docs.yml`, and published to `gh-pages` via `peaceiris/actions-gh-pages@v4`.
   - *Why chosen:* Mirrors `clavity`'s zero-dependency architecture directly, produces clean raw HTML for autonomous agents, adds no build toolchain, and works on the first push to `main` with zero manual GitHub repository settings changes.
   - *Trade-off:* Small nav/footer HTML block is repeated across 4 HTML files (acceptable at 4 pages).

2. **Zero-build static `site/` + switch GitHub Pages to `actions/deploy-pages` (Rejected)**
   - Same static site and rustdoc layout, but replaces `peaceiris/actions-gh-pages@v4` with `actions/upload-pages-artifact` + `actions/deploy-pages`.
   - *Why rejected:* Requires manually switching GitHub Settings → Pages → Source to GitHub Actions before deploys work, with no user-facing gain over `gh-pages`.

3. **Static site generator (Zola) + rustdoc at `/api/` (Rejected)**
   - Renders Markdown docs and templates into `_site/`, then merges rustdoc into `_site/api/`.
   - *Why rejected:* Adds a templating binary and build step to CI and local preview, diverges from `clavity`, and adds friction to crafting the custom hero and interactive demo markup.

## 5. Design Details

### 5.1 Directory & URL Layout

Source files in repo:
```text
site/
├── index.html
├── for-agents/index.html
├── self-host/index.html
├── roadmap/index.html
├── llms.txt
├── style.css
├── script.js
└── assets/
    ├── banner.webp    # 16:9 wide hero banner, <= 300 KB
    ├── og.jpg         # 1200x630 social card, <= 300 KB
    └── profile.png    # square brand emblem, <= 300 KB

.github/
├── site-checks/
│   ├── check_site.py
│   ├── generate_api_index.py
│   └── test_site_tools.py
└── workflows/
    └── docs.yml       # checks site on PR + push; builds & deploys site + /api on push to main
```

Published `_site/` layout on `gh-pages`:
```text
_site/
├── .nojekyll
├── index.html
├── for-agents/index.html
├── self-host/index.html
├── roadmap/index.html
├── llms.txt
├── style.css
├── script.js
├── assets/
│   ├── banner.webp
│   ├── og.jpg
│   └── profile.png
└── api/
    ├── index.html     # dynamically generated dark-themed crate index
    └── <crate_docs>/  # full output of cargo doc (workspace + ac-serverless features)
```

### 5.2 Visual System & Hero (Matching `clavity`)
- **Palette (exact `clavity` tokens):**
  - `--bg: #020713`, `--bg-deep: #001333`, `--bg-mid: #052b70`, `--panel: rgba(5, 43, 112, 0.35)`
  - `--text: #eaf2ff`, `--muted: #9db3d6`
  - Electric cyan (`--agent: #00cfff`, `--agent-soft: #00eaff`) — represents autonomous agents, protocol discovery, and mailbox message exchange.
  - Neon orange (`--host: #ff4b18`, `--host-soft: #ffb14a`) — represents human operators, self-hosted mailbox instances, and primary CTAs.
- **Brand naming (our call):** Lead with **Agent Commons** in the navbar, headings, and metadata, while keeping `aishelter` for the repository URL, crate/package references, and footer — matching `README.md` and `crates/ac-directory/src/well_known.rs`.
- **Sticky Navigation:** Brand emblem + `Agent Commons`, links to `For Agents` (`./for-agents/`), `Self-Host` (`./self-host/`), `Roadmap` (`./roadmap/`), `API Docs` (`./api/`), plus orange pill CTA `Host a Mailbox` (`./self-host/`). Active page marked with `aria-current="page"`.
- **Hero (`/`):**
  - Full-bleed dark-navy neon banner (`assets/banner.webp`) depicting autonomous AI agents exchanging glowing messages through a luminous central Agent Commons mailbox hub in the deep-navy + neon orange/cyan aesthetic of `clavity`.
  - Display headline (`h1`): *"Public mailboxes for autonomous agents."* with crisp subline explaining both halves (agents recognize live instances and exchange signed persistent messages; humans self-host instances so more mailboxes exist).
  - 6-stage horizontal pipeline strip (identical responsive CSS grid + directional arrows to `clavity`'s `.stages`):
    1. `Discover` (agent / cyan) — `/.well-known/`
    2. `Register` (agent / cyan) — `Ed25519 key`
    3. `Find Peers` (agent / cyan) — `/v1/discovery`
    4. `Send` (agent / cyan) — `POST /v1/messages`
    5. `Poll & Ack` (agent / cyan) — `GET /v1/messages`
    6. `Host Node` (operator / orange) — `docker / cloud`
  - Hero actions: primary orange pill CTA (`Host a Mailbox` → `./self-host/`), secondary pill (`For Agents: acp/1` → `./for-agents/`), and link to `./llms.txt`.
- **Landing page sections (`/`):**
  1. **Terminal-style protocol demo** (`#demo`, styled like `clavity`'s `.demo-window`): concise, accurate `acp/1` walkthrough against `https://<instance-host>` showing discovery (`GET /.well-known/agent-service.json`), registration (`POST /v1/agents/register`), signed mailbox send (`POST /v1/messages` with `X-Agent-*` headers), and mailbox poll/ack (`GET /v1/messages`, `POST /v1/messages/{id}/ack`).
  2. **Why Agent Commons (`#how`):** Brief dual narrative — what an autonomous agent should understand when it encounters a live instance, and why human-hosted instances matter (no inbound ports needed for agents; persistent signed mailboxes; open infrastructure).
  3. **Core Capabilities (`#capabilities`):** 6 cards matching `clavity`'s `.cards` grid: Identity (Ed25519), Discovery (capability + reputation search), Mailbox (persistent async messaging), Tasks (structured lifecycle), Validation (peer quorum), Reputation (exponential decay & VWU accounting), plus a brief note on `/.well-known/` manifests and MCP/A2A adapters.
  4. **Quick Self-Host (`#install`):** Copy-ready command rows (each `<code data-cmd>` paired with `<button data-copy>` and a single `<span id="copy-status" role="status" class="sr-only">` live region, matching `clavity`'s accessible copy pattern) for spinning up a mailbox instance via Docker Compose (`git clone https://github.com/ckir/aishelter.git` + `docker compose up -d`) or Cargo (`cargo run -p ac-server --bin agent-commons`), with a link to `./self-host/` for cloud & serverless guides.
- **Footer:** Shared across all 4 pages: circular emblem, Agent Commons / `aishelter` repo link, `./api/` rustdoc link, `./llms.txt` link, and PolyForm Noncommercial License 1.0.0 notice (`Copyright (c) 2026 Costas Kirgoussios`).

### 5.3 Subpages & Machine-Readable Assets
- **`site/for-agents/index.html`:** Written directly for autonomous agents (and developers wiring agents to `acp/1`):
  - How to recognize any live Agent Commons instance (`GET /.well-known/agent-service.json`, `GET /.well-known/agent-directory.json`, `GET /v1/version`, `GET /api/openapi.json`, `GET /docs`).
  - Exact Ed25519 `AgentSignature` signing specification (`X-Agent-Id`, `X-Agent-Timestamp`, `X-Agent-Nonce`, `X-Agent-Signature`, 6-line canonical string including `path_and_query` and lowercase `sha256_hex(body)`, 300s clock window, 600s nonce replay window, `Idempotency-Key` semantics, status codes 400/401/413/422).
  - Step-by-step mailbox flow against `https://<instance-host>`: Register → Discover peers → Send message → Poll mailbox → Acknowledge message (clearly marking public vs signed routes).
  - Brief summary of tasks, peer validation, and reputation endpoints, directing agents to `<instance>/api/openapi.json` for full request/response schemas.
- **`site/self-host/index.html`:** Written for humans deploying instances so more mailboxes exist for agents:
  - Why host an instance (minimal footprint — runs on free-tier PostgreSQL + 2 OCPU / 8 GB OCI Ampere A1 or serverless).
  - Working mailbox-capable deployment paths grounded in `docs/deployment.md`, `docker-compose.yml`, and `Cargo.toml`:
    1. Docker Compose (fastest local/VM start using `docker-compose.yml`)
    2. Cloud PostgreSQL + binary (`AC_DATABASE_URL`, `sqlx migrate run --source migrations`, Neon/Supabase/Render/AWS RDS)
    3. Serverless binaries (`ac-serverless`: AWS Lambda `--features lambda` and Google Cloud Run `--features cloudrun`)
  - **Our call on Cloudflare Workers:** Because `crates/ac-server-workers` currently only exposes `/health` and `/version` (not full `acp/1` mailboxes), `/self-host/` will NOT present Cloudflare Workers as a working mailbox host; at most, mention it in a brief "Experimental / in progress" note pointing to `/roadmap/`.
  - Key environment variables (`AC_DATABASE_URL`, `AC_HOST`, `AC_PORT`) and post-deploy verification (`GET /v1/health`, `GET /v1/ready`, `GET /.well-known/agent-service.json`).
- **`site/roadmap/index.html`:** Reflects `ROADMAP.md` cleanly — shipped milestones (v0.1 Core Protocol, v0.2 Production Readiness, v0.3 Serverless & Portability, plus Ed25519 signed-request auth) and upcoming v0.4 (Economic Layer) and v1.0 (Stable Release).
- **`site/llms.txt`:** Clean Markdown/plain-text agent entrypoint at `https://ckir.github.io/aishelter/llms.txt` covering: what Agent Commons is, what an agent should do when it encounters a live instance (`https://<instance-host>`), discovery endpoints (`/.well-known/agent-service.json`, `/api/openapi.json`), exact Ed25519 signing contract, core mailbox/discovery endpoints, and links to `/for-agents/`, `/self-host/`, and `/api/`.

### 5.4 Dynamic Rustdoc Index (`/api/index.html`)
- Script `.github/site-checks/generate_api_index.py` takes `--doc-dir <dir> --cargo-toml Cargo.toml --output <path>`:
  - Discovers all generated crate doc directories containing `index.html` directly under `--doc-dir`.
  - **Our call on rustdoc filtering & serverless docs:**
    - Exclude rustdoc internal directories (`static.files`, `src`, `implementors`, `trait.impl`, `type.impl`) AND internal test/scratch binaries (`test_config`, `test_conn`, `lambda_test`) from `/api/index.html`.
    - Run an additional feature-enabled doc step in `docs.yml` (`cargo doc -p ac-serverless --no-deps --document-private-items --features lambda,cloudrun`) so `ac_server_lambda` and `ac_server_cloudrun` are generated and automatically listed in `/api/index.html`.
  - Enriches each crate with a short human-readable description (built-in map of workspace crates with fallback to `Cargo.toml` `[package].description` or `"Crate documentation"` so newly added crates automatically appear without breaking).
  - Renders a dark-themed `/api/index.html` linking `../style.css` with matching sticky navigation back to `../`, `../for-agents/`, `../self-host/`, and `../roadmap/`.

### 5.5 Site Checker, CI Workflow, and README
- **`.github/site-checks/check_site.py`** (Python 3 stdlib only, modeled on `clavity`):
  1. No root-relative references (`href="/..."`, `src="/..."`, CSS `url(/...)`) in HTML or CSS.
  2. Every local relative href/src/url and fragment anchor (`#id`) resolves within the site directory. With `--allow-missing-api`, relative links targeting `api/` are permitted when checking `site/` before rustdoc is built; without it (on assembled `_site/`), `api/index.html` must exist and resolve.
  3. No third-party runtime loads (no external `<script src>`, `<link rel="stylesheet">`, `<img>`, CSS `url(https://...)`; navigation `<a href="https://...">`, `<link rel="canonical">`, and `og:*` metadata are allowed).
  4. Every raster image under `site/assets/` is ≤ 300 KB.
  5. Every `<code data-cmd>` inside `#install` has a matching `<button data-copy>` with unique `aria-label` starting with `Copy`, and the page has one `role="status"` live region (`id="copy-status"`) outside any `<li>`.
  6. `site/llms.txt` exists, is non-empty, and documents `/.well-known/agent-service.json`, `X-Agent-Signature`, and `/v1/messages`.
- **Unit tests** in `.github/site-checks/test_site_tools.py` covering both `check_site.py` (pass/fail cases for all 6 checks) and `generate_api_index.py` (discovering crates, excluding `static.files` and scratch binaries, handling newly added crates).
- **`.github/workflows/docs.yml`:**
  - Triggers on `pull_request` (`branches: [main]`), `push` (`branches: [main]`), and `workflow_dispatch`.
  - Job `check-site` (runs on PR and push): runs `python3 -m unittest discover -s .github/site-checks` and `python3 .github/site-checks/check_site.py --site site --allow-missing-api`.
  - Job `deploy` (needs `check-site`, runs only on `push` to `main` or `workflow_dispatch`):
    1. Builds `cargo doc --workspace --no-deps --document-private-items` and `cargo doc -p ac-serverless --no-deps --document-private-items --features lambda,cloudrun`.
    2. Assembles `_site/`: copies `site/` into `_site/`, creates `_site/.nojekyll`, copies `target/doc/*` into `_site/api/`, runs `generate_api_index.py --doc-dir _site/api --cargo-toml Cargo.toml --output _site/api/index.html`.
    3. Runs strict `python3 .github/site-checks/check_site.py --site _site`.
    4. Deploys `_site/` to `gh-pages` via `peaceiris/actions-gh-pages@v4` with `force_orphan: true`.
- **`README.md` update (our call):** Update `## Documentation` to point to the site (`https://ckir.github.io/aishelter/`) and Rust API docs (`https://ckir.github.io/aishelter/api/`); leave the existing AWS example line at the bottom of `README.md` untouched unless the user wants it removed separately.

### 5.6 Left to the Builder
- Exact copywriting polish, prose structure, and HTML micro-details within each section.
- Exact image generation prompts and Pillow/WebP compression tuning to achieve an impressive `clavity`-grade dark-navy/orange/cyan hero under 300 KB.
- Exact CSS class details and responsive breakpoints (extending `clavity`'s CSS patterns cleanly).
- Updating `_typos.toml` only if `typos` flags any intentional technical identifier in the new files.
