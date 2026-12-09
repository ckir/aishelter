#!/usr/bin/env python3
# Copyright (c) 2026 Costas Kirgoussios
#
# This software is licensed under the PolyForm Noncommercial License 1.0.0.
# You may obtain a copy of the License at:
# https://polyformproject.org/licenses/noncommercial/1.0.0/

"""Structural (1-5) and llms.txt (6) checks for the Agent Commons GitHub Pages site.

Usage:
  python3 .github/site-checks/check_site.py --site site [--allow-missing-api]

Exit codes:
  0: all checks pass
  1: one or more problems found (prints CHECK<n>: <detail>)
  2: unreadable or invalid input
"""

from __future__ import annotations

import argparse
import posixpath
import re
import sys
from collections import Counter
from dataclasses import dataclass, field
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit

Problem = tuple[int, str]

VOID_TAGS = frozenset(
    "area base br col embed hr img input link meta param source track wbr".split()
)
RASTER_SUFFIXES = frozenset({".png", ".jpg", ".jpeg", ".webp", ".avif", ".gif"})
MAX_RASTER_BYTES = 300 * 1024
CSS_URL_RE = re.compile(r"""url\(\s*(?:'([^']*)'|"([^"]*)"|([^)\s'"]+))\s*\)""", re.IGNORECASE)
IGNORED_SCHEMES = frozenset({"http", "https", "mailto", "tel", "data", "javascript", "blob"})


@dataclass
class Ref:
    tag: str
    attr: str
    url: str
    rel: str = ""


@dataclass
class InstallItem:
    cmds: list[str] = field(default_factory=list)
    buttons: list[tuple[str | None, str | None]] = field(default_factory=list)  # (data-copy, aria-label)


@dataclass
class PageData:
    ids: set[str] = field(default_factory=set)
    refs: list[Ref] = field(default_factory=list)
    css_urls: list[str] = field(default_factory=list)
    has_install: bool = False
    install_items: list[InstallItem] = field(default_factory=list)
    orphan_install_cmds: int = 0
    orphan_install_buttons: int = 0
    copy_status_count: int = 0
    copy_status_roles: list[str | None] = field(default_factory=list)
    copy_status_in_li: bool = False


class PageParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.data = PageData()
        self._stack: list[tuple[str, str | None]] = []  # (tag, id)
        self._in_style = False
        self._style_chunks: list[str] = []
        self._capture_cmd = False
        self._cmd_chunks: list[str] = []
        self._current_li: InstallItem | None = None

    def _in_install(self) -> bool:
        return any(el_id == "install" for _, el_id in self._stack)

    def _in_li(self) -> bool:
        return any(tag == "li" for tag, _ in self._stack)

    def handle_starttag(self, tag: str, attrs_list: list[tuple[str, str | None]]) -> None:
        tag = tag.lower()
        attrs: dict[str, str | None] = {}
        for k, v in attrs_list:
            kl = k.lower()
            if kl not in attrs:
                attrs[kl] = v

        el_id = attrs.get("id")
        if el_id:
            self.data.ids.add(el_id)
            if el_id == "install":
                self.data.has_install = True
            if el_id == "copy-status":
                self.data.copy_status_count += 1
                self.data.copy_status_roles.append(attrs.get("role"))
                if self._in_li():
                    self.data.copy_status_in_li = True

        # Record URL-bearing attributes
        rel_val = (attrs.get("rel") or "").lower()
        if tag in {"a", "area", "link", "base"} and "href" in attrs and attrs["href"] is not None:
            self.data.refs.append(Ref(tag=tag, attr="href", url=attrs["href"], rel=rel_val))
        if tag in {"script", "img", "iframe", "source", "track", "video", "audio", "embed"} and attrs.get("src") is not None:
            self.data.refs.append(Ref(tag=tag, attr="src", url=attrs["src"] or ""))
        if tag in {"img", "source"} and attrs.get("srcset"):
            for part in (attrs["srcset"] or "").split(","):
                candidate = part.strip().split()[0] if part.strip() else ""
                if candidate:
                    self.data.refs.append(Ref(tag=tag, attr="srcset", url=candidate))
        if tag == "video" and attrs.get("poster") is not None:
            self.data.refs.append(Ref(tag=tag, attr="poster", url=attrs["poster"] or ""))
        if tag == "object" and attrs.get("data") is not None:
            self.data.refs.append(Ref(tag=tag, attr="data", url=attrs["data"] or ""))
        if attrs.get("style"):
            self.data.css_urls.extend(extract_css_urls(attrs["style"] or ""))

        in_install = self._in_install() or el_id == "install"
        if tag == "li" and in_install:
            self._current_li = InstallItem()
        elif tag == "code" and "data-cmd" in attrs and in_install:
            self._capture_cmd = True
            self._cmd_chunks = []
        elif tag == "button" and "data-copy" in attrs and in_install:
            if self._current_li is not None:
                self._current_li.buttons.append((attrs.get("data-copy"), attrs.get("aria-label")))
            else:
                self.data.orphan_install_buttons += 1

        if tag == "style":
            self._in_style = True
            self._style_chunks = []

        if tag not in VOID_TAGS:
            self._stack.append((tag, el_id))

    def handle_endtag(self, tag: str) -> None:
        tag = tag.lower()
        if tag == "style" and self._in_style:
            self.data.css_urls.extend(extract_css_urls("".join(self._style_chunks)))
            self._in_style = False
            self._style_chunks = []

        if tag == "code" and self._capture_cmd:
            cmd_text = "".join(self._cmd_chunks)
            if self._current_li is not None:
                self._current_li.cmds.append(cmd_text)
            else:
                self.data.orphan_install_cmds += 1
            self._capture_cmd = False
            self._cmd_chunks = []

        if tag == "li" and self._current_li is not None:
            self.data.install_items.append(self._current_li)
            self._current_li = None

        # Pop matching tag cleanly if present
        for i in range(len(self._stack) - 1, -1, -1):
            if self._stack[i][0] == tag:
                del self._stack[i:]
                break

    def handle_data(self, data: str) -> None:
        if self._in_style:
            self._style_chunks.append(data)
        if self._capture_cmd:
            self._cmd_chunks.append(data)


def extract_css_urls(css_text: str) -> list[str]:
    urls: list[str] = []
    for m in CSS_URL_RE.finditer(css_text):
        u = m.group(1) or m.group(2) or m.group(3) or ""
        urls.append(u.strip())
    return urls


def is_root_relative(url: str) -> bool:
    return url.startswith("/") and not url.startswith("//")


def is_third_party_url(url: str) -> bool:
    u = url.strip()
    if u.startswith("//"):
        return True
    parsed = urlsplit(u)
    return parsed.scheme.lower() in {"http", "https"}


def is_runtime_load(ref: Ref) -> bool:
    if ref.tag == "script" and ref.attr == "src":
        return True
    if ref.tag in {"img", "source"} and ref.attr in {"src", "srcset"}:
        return True
    if ref.tag == "link" and ref.attr == "href":
        rels = set(ref.rel.split())
        return "canonical" not in rels
    if ref.tag == "video" and ref.attr == "poster":
        return True
    if ref.tag == "object" and ref.attr == "data":
        return True
    if ref.tag in {"iframe", "embed", "audio", "track"} and ref.attr == "src":
        return True
    return False


def _resolve_relative_target(
    site_dir: Path,
    source_file: Path,
    raw_url: str,
) -> tuple[Path | None, str, str | None]:
    """Resolve a relative URL against source_file inside site_dir.

    Returns (resolved_path, fragment, error_detail).
    """
    parsed = urlsplit(raw_url.strip())
    scheme = parsed.scheme.lower()
    if scheme in IGNORED_SCHEMES or raw_url.strip().startswith("//"):
        return None, "", None

    fragment = unquote(parsed.fragment)
    rel_path = unquote(parsed.path)

    if not rel_path:
        return source_file, fragment, None

    site_rel_dir = source_file.parent.relative_to(site_dir).as_posix()
    base_posix = "" if site_rel_dir == "." else site_rel_dir
    joined = posixpath.normpath(posixpath.join(base_posix, rel_path)) if base_posix else posixpath.normpath(rel_path)

    if joined == ".." or joined.startswith("../"):
        return None, fragment, f"escapes site root: {raw_url}"

    if joined == ".":
        target = site_dir / "index.html"
    else:
        candidate = site_dir / joined
        if rel_path.endswith("/") or candidate.is_dir():
            target = candidate / "index.html"
        else:
            target = candidate

    return target, fragment, None


def _is_under_api(site_dir: Path, target: Path) -> bool:
    api_dir = site_dir.resolve() / "api"
    try:
        rel = target.resolve().relative_to(api_dir)
        return True if rel is not None else False
    except ValueError:
        return False


def _check_install_section(rel_path: str, page: PageData) -> list[Problem]:
    problems: list[Problem] = []
    if page.orphan_install_cmds:
        problems.append((5, f"{rel_path}: <code data-cmd> in #install must be inside an <li>"))
    if page.orphan_install_buttons:
        problems.append((5, f"{rel_path}: <button data-copy> in #install must be inside an <li>"))

    seen_labels: Counter[str] = Counter()
    for item in page.install_items:
        if not item.cmds and not item.buttons:
            continue
        if len(item.cmds) != 1 or len(item.buttons) != 1:
            problems.append((5, f"{rel_path}: each #install <li> must have one <code data-cmd> and one <button data-copy>"))
            continue
        cmd = item.cmds[0]
        copy_val, aria_label = item.buttons[0]
        if copy_val != cmd:
            problems.append((5, f"{rel_path}: button data-copy {copy_val!r} != code {cmd!r}"))
        if not aria_label or not aria_label.startswith("Copy"):
            problems.append((5, f"{rel_path}: button[data-copy] aria-label must start with 'Copy' (got {aria_label!r})"))
        else:
            seen_labels[aria_label] += 1

    for label, count in seen_labels.items():
        if count > 1:
            problems.append((5, f"{rel_path}: duplicate copy button aria-label {label!r}"))

    if page.copy_status_count != 1:
        problems.append((5, f"{rel_path}: expected exactly one #copy-status live region, found {page.copy_status_count}"))
    else:
        if page.copy_status_roles[0] != "status":
            problems.append((5, f"{rel_path}: #copy-status must have role='status'"))
        if page.copy_status_in_li:
            problems.append((5, f"{rel_path}: #copy-status must be outside any <li>"))

    return problems


def check_site(site_dir: Path, allow_missing_api: bool = False) -> list[Problem]:
    problems: list[Problem] = []
    site_dir = site_dir.resolve()
    if not site_dir.is_dir():
        raise FileNotFoundError(f"site directory does not exist: {site_dir}")

    html_files = sorted(site_dir.rglob("*.html"))
    css_files = sorted(site_dir.rglob("*.css"))

    parsed_pages: dict[Path, PageData] = {}
    for html_file in html_files:
        # Skip generated rustdoc internals when checking assembled _site/api
        if allow_missing_api is False and _is_under_api(site_dir, html_file) and html_file.name != "index.html":
            continue
        if _is_under_api(site_dir, html_file) and html_file != site_dir / "api" / "index.html":
            continue
        parser = PageParser()
        parser.feed(html_file.read_text(encoding="utf-8"))
        parser.close()
        parsed_pages[html_file] = parser.data

    # Check HTML references, third-party loads, and #install parity
    for html_file, page in parsed_pages.items():
        rel_src = html_file.relative_to(site_dir).as_posix()

        for ref in page.refs:
            url = ref.url.strip()
            if not url:
                continue
            if is_root_relative(url):
                problems.append((1, f"{rel_src}: root-relative {ref.tag}[{ref.attr}]={url!r}"))
                continue
            if is_runtime_load(ref) and is_third_party_url(url):
                problems.append((3, f"{rel_src}: third-party load {ref.tag}[{ref.attr}]={url!r}"))
                continue

            target, fragment, err = _resolve_relative_target(site_dir, html_file, url)
            if err:
                problems.append((2, f"{rel_src}: {err}"))
                continue
            if target is None:
                continue

            if allow_missing_api and _is_under_api(site_dir, target):
                continue

            if not target.exists():
                problems.append((2, f"{rel_src}: broken relative ref {url!r} -> {target.relative_to(site_dir).as_posix()}"))
                continue

            if fragment:
                target_page = parsed_pages.get(target)
                if target_page is None and target.suffix == ".html":
                    p = PageParser()
                    p.feed(target.read_text(encoding="utf-8"))
                    p.close()
                    target_page = p.data
                if target_page is None or fragment not in target_page.ids:
                    problems.append((2, f"{rel_src}: broken anchor #{fragment} in {url!r}"))

        for css_url in page.css_urls:
            if is_root_relative(css_url):
                problems.append((1, f"{rel_src}: root-relative inline CSS url({css_url})"))
            elif is_third_party_url(css_url):
                problems.append((3, f"{rel_src}: third-party inline CSS url({css_url})"))
            else:
                target, _, err = _resolve_relative_target(site_dir, html_file, css_url)
                if err:
                    problems.append((2, f"{rel_src}: inline CSS {err}"))
                elif target is not None and not (allow_missing_api and _is_under_api(site_dir, target)) and not target.exists():
                    problems.append((2, f"{rel_src}: broken inline CSS url({css_url})"))

        if page.has_install:
            problems.extend(_check_install_section(rel_src, page))

    # Check standalone CSS files
    for css_file in css_files:
        if _is_under_api(site_dir, css_file):
            continue
        rel_css = css_file.relative_to(site_dir).as_posix()
        for css_url in extract_css_urls(css_file.read_text(encoding="utf-8")):
            if is_root_relative(css_url):
                problems.append((1, f"{rel_css}: root-relative CSS url({css_url})"))
            elif is_third_party_url(css_url):
                problems.append((3, f"{rel_css}: third-party CSS url({css_url})"))
            else:
                target, _, err = _resolve_relative_target(site_dir, css_file, css_url)
                if err:
                    problems.append((2, f"{rel_css}: {err}"))
                elif target is not None and not target.exists():
                    problems.append((2, f"{rel_css}: broken CSS url({css_url})"))

    # Check 4: raster assets under assets/ <= 300 KB
    assets_dir = site_dir / "assets"
    if assets_dir.is_dir():
        for asset in sorted(assets_dir.rglob("*")):
            if asset.is_file() and asset.suffix.lower() in RASTER_SUFFIXES:
                size = asset.stat().st_size
                if size > MAX_RASTER_BYTES:
                    rel_asset = asset.relative_to(site_dir).as_posix()
                    problems.append((4, f"{rel_asset}: {size} bytes exceeds {MAX_RASTER_BYTES} byte limit"))

    # Check 6: llms.txt exists, non-empty, and includes core protocol signals
    llms_path = site_dir / "llms.txt"
    if not llms_path.is_file():
        problems.append((6, "llms.txt: missing at site root"))
    else:
        llms_text = llms_path.read_text(encoding="utf-8").strip()
        if not llms_text:
            problems.append((6, "llms.txt: file is empty"))
        else:
            for token in ("/.well-known/agent-service.json", "X-Agent-Signature", "/v1/messages"):
                if token not in llms_text:
                    problems.append((6, f"llms.txt: missing required reference to {token}"))

    return problems


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Verify Agent Commons static site hygiene.")
    parser.add_argument("--site", required=True, type=Path, help="Path to site directory")
    parser.add_argument(
        "--allow-missing-api",
        action="store_true",
        help="Allow ./api/ or ../api/ links to be absent (for PR checks before cargo doc runs)",
    )
    args = parser.parse_args(argv)

    try:
        problems = check_site(args.site, allow_missing_api=args.allow_missing_api)
    except OSError as exc:
        print(f"CANNOT_ANSWER: {exc}", file=sys.stderr)
        return 2
    except UnicodeDecodeError as exc:
        print(f"CANNOT_ANSWER: unreadable UTF-8 file: {exc}", file=sys.stderr)
        return 2

    if problems:
        for check_num, detail in problems:
            print(f"CHECK{check_num}: {detail}")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
