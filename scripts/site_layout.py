"""Render shared navigation and the documentation page layout."""

from __future__ import annotations

import html

from site_markdown import extract_md_title
from site_sources import ROOT, public_file, workspace_version

CSP_META = (
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; "
    "img-src 'self' data:; font-src 'self' data:; connect-src 'self'; "
    "object-src 'none'; base-uri 'self'"
)

def build_nav_model() -> tuple[list[tuple[str, list[tuple[str, str]]]], list[tuple[str, str]]]:
    lang_dir = ROOT / "docs" / "language"
    int_dir = ROOT / "docs" / "internals"
    guides_dir = ROOT / "docs" / "guides"

    overview = [
        ("Overview", "index.html"),
        ("Quick Start & Install", "README.html"),
        ("Language Reference", "PRPL-Syntax.html"),
        ("Types, Units & Conversions", "guides/types-and-conversions.html"),
        ("Standard Library (32 Modules)", "guides/stdlib-reference.html"),
        ("Diagnostics Catalog (E001–F009)", "guides/diagnostics.html"),
        ("Design System & TUI Lab", "design-system.html"),
        ("PRPL Pulse (Live WASM)", "pulse.html"),
        ("OpenTUI + Rune Adapter (WASM)", "opentui-rune.html"),
        ("Performance Lab (15 Suites)", "benchmarks.html"),
    ]

    lang_items: list[tuple[str, str]] = [("Language Book Index", "language/index.html")]
    for md in sorted(lang_dir.glob("*.md")):
        if not public_file(md):
            continue
        if md.stem in ("index", "book"):
            continue
        lang_items.append((extract_md_title(md), f"language/{md.stem}.html"))
    if (lang_dir / "book.md").is_file():
        lang_items.append(("Complete Single-Page Book", "language/book.html"))

    guide_nav_titles = {
        "ffi-and-interop": "FFI & Interop (C / Python)",
        "gpu-and-embedded": "GPU & Embedded MCU Boards",
        "logging-and-observability": "Logging & Observability (OTel)",
        "memory-and-cluster": "Memory Model & Backends",
        "distributed-stages": "Distributed @stage & Checkpoints",
        "http-services": "HTTP Services & APIs",
        "config-manifest": "Compiler Config Manifest",
        "editors-and-lsp": "Editors, LSP & DAP Debugger",
    }

    examples_stems = {"design-patterns", "conformance-cases"}
    overview_stems = {"types-and-conversions", "stdlib-reference", "diagnostics"}

    guide_items: list[tuple[str, str]] = []
    for md in sorted(guides_dir.glob("*.md")):
        if not public_file(md):
            continue
        if md.stem in examples_stems or md.stem in overview_stems:
            continue
        label = guide_nav_titles.get(md.stem, extract_md_title(md))
        guide_items.append((label, f"guides/{md.stem}.html"))

    example_items: list[tuple[str, str]] = [
        ("Runnable Examples", "examples/README.html"),
        ("Hopf Loom · 3D WASM", "hopf-loom.html"),
        ("Yesterday · Life WASM", "yesterday.html"),
        ("Bloody Good · Motion WASM", "bloody-good.html"),
        ("Event Horizon · TUI WASM", "event-horizon.html"),
        ("Echo Vault · Play WASM", "echo-vault.html"),
        ("All 23 GoF Design Patterns", "guides/design-patterns.html"),
        ("Conformance Cases", "guides/conformance-cases.html"),
    ]

    int_items: list[tuple[str, str]] = [("Internals Index", "internals/index.html")]
    for md in sorted(int_dir.glob("*.md")):
        if not public_file(md):
            continue
        if md.stem == "index":
            continue
        int_items.append((extract_md_title(md), f"internals/{md.stem}.html"))

    groups = [
        ("Start Here", overview),
        ("PRPL Language Book", lang_items),
        ("Systems & Production Guides", guide_items),
        ("Examples & Patterns", example_items),
        ("Compiler Internals", int_items),
    ]
    flat: list[tuple[str, str]] = []
    for _, items in groups:
        for title, href in items:
            flat.append((title, href))
    return groups, flat


def render_sidebar(
    groups: list[tuple[str, list[tuple[str, str]]]],
    current_rel: str,
    prefix: str,
) -> str:
    parts: list[str] = [
        '<div class="search-box">'
        '<input id="doc-search-input" type="search" placeholder="Search PRPL docs…" aria-label="Search documentation">'
        '<div id="doc-search-results" class="search-results" hidden></div>'
        "</div>"
    ]
    for group_title, items in groups:
        parts.append('<div class="nav-group">')
        parts.append(f'<div class="nav-group-title">{html.escape(group_title)}</div>')
        parts.append('<ul class="nav-list">')
        for title, rel in items:
            cls = ' class="active"' if rel == current_rel else ""
            parts.append(f'<li><a href="{prefix}{rel}"{cls}>{html.escape(title)}</a></li>')
        parts.append("</ul></div>")
    parts.append(
        '<div class="nav-group"><div class="nav-group-title">Interactive</div>'
        f'<ul class="nav-list"><li><a href="{prefix}ide/index.html">Browser WASM-JIT IDE ↗</a></li>'
        f'<li><a href="{prefix}ide/index.html#example=prpl_grep">Try prpl-grep in IDE ↗</a></li>'
        f'<li><a href="{prefix}ide/index.html#example=jq_streaming">Try 1 GB jq Stream in IDE ↗</a></li></ul></div>'
    )
    return "\n".join(parts)


def render_pager(flat: list[tuple[str, str]], current_rel: str, prefix: str) -> str:
    idx = next((i for i, (_, rel) in enumerate(flat) if rel == current_rel), None)
    if idx is None:
        return ""
    prev_html = "<div></div>"
    next_html = "<div></div>"
    if idx > 0:
        pt, pr = flat[idx - 1]
        prev_html = (
            f'<a class="prev" href="{prefix}{pr}">'
            f'<span class="dir">← Previous</span>'
            f'<span class="title">{html.escape(pt)}</span></a>'
        )
    if idx + 1 < len(flat):
        nt, nr = flat[idx + 1]
        next_html = (
            f'<a class="next" href="{prefix}{nr}">'
            f'<span class="dir">Next →</span>'
            f'<span class="title">{html.escape(nt)}</span></a>'
        )
    return f'<nav class="pager" aria-label="Topic navigation">{prev_html}{next_html}</nav>'


def render_toc(toc: list[tuple[int, str, str]]) -> str:
    if not toc:
        return '<aside class="toc"><h4>On this page</h4><p class="toc-empty">Overview</p></aside>'
    lis = "".join(
        f'<li class="lvl{lvl}"><a href="#{hid}">{html.escape(title)}</a></li>'
        for lvl, title, hid in toc
    )
    return f'<aside class="toc"><h4>On this page</h4><ul>{lis}</ul></aside>'


def page_shell(
    title: str,
    body_html: str,
    prefix: str,
    current_rel: str,
    breadcrumb_section: str,
    groups: list[tuple[str, list[tuple[str, str]]]],
    flat: list[tuple[str, str]],
    toc: list[tuple[int, str, str]],
    extra_scripts: list[str] | None = None,
) -> str:
    sidebar_html = render_sidebar(groups, current_rel, prefix)
    pager_html = render_pager(flat, current_rel, prefix)
    toc_html = render_toc(toc)
    crumbs = (
        f'<div class="breadcrumbs"><a href="{prefix}index.html">PRPL Docs</a>'
        + (f" / <span>{html.escape(breadcrumb_section)}</span>" if breadcrumb_section else "")
        + f" / <strong>{html.escape(title)}</strong></div>"
    )
    scripts: list[str] = []
    if 'class="mermaid"' in body_html:
        scripts.append(f'<script src="{prefix}assets/mermaid.min.js" defer></script>')
    scripts.append(f'<script src="{prefix}assets/site.js" defer></script>')
    scripts.append(f'<script src="{prefix}assets/explore.js" defer></script>')
    for s in extra_scripts or []:
        scripts.append(f'<script type="module" src="{prefix}{s}"></script>')
    script_block = "\n  ".join(scripts)

    prpl_ver = workspace_version()

    canonical_url = f"https://prpl.sndv.xyz/{current_rel}"
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <meta http-equiv="Content-Security-Policy" content="{CSP_META}">
  <title>{html.escape(title)} — PRPL Docs</title>
  <link rel="canonical" href="{html.escape(canonical_url, quote=True)}">
  <link rel="icon" href="data:,">
  <link rel="stylesheet" href="{prefix}assets/site.css">
</head>
<body data-prefix="{prefix}">
  <a class="skip-link" href="#main-content">Skip to main content</a>
  <header class="top">
    <a class="brand-link" href="{prefix}index.html">PRPL <span class="brand-ver">v{html.escape(prpl_ver)}</span></a>
    <nav>
      <a href="{prefix}docs.html">Documentation</a>
      <a href="{prefix}language/index.html">Language Book</a>
      <a href="{prefix}examples/README.html">Examples</a>
      <a href="{prefix}guides/cli-reference.html">CLI &amp; Guides</a>
      <a href="{prefix}benchmarks.html">Benchmarks</a>
      <a href="{prefix}guides/language-comparison.html">Comparison</a>
      <a class="gh-link" href="https://github.com/thecharge/prpl-lang" target="_blank" rel="noopener" aria-label="PRPL GitHub Repository"><svg width="15" height="15" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" style="vertical-align:-2px;margin-right:4px"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z"/></svg>GitHub ↗</a>
      <a class="cta" href="{prefix}ide/index.html">Browser IDE ↗</a>
    </nav>
  </header>
  <div class="docs-shell">
    <aside class="sidebar" aria-label="Documentation hierarchy">
      <details class="nav-drawer" open>
        <summary>Browse documentation</summary>
{sidebar_html}
      </details>
    </aside>
    <main class="content" id="main-content" tabindex="-1">
      {crumbs}
{body_html}
{f"      {pager_html}" if pager_html else ""}
      <footer class="site-footer">PRPL v{html.escape(prpl_ver)} (created by Radoslav Sandov · <a href="https://sndv.xyz" target="_blank" rel="noopener">sndv.xyz</a>) · <a href="https://github.com/thecharge/prpl-lang" target="_blank" rel="noopener">GitHub</a> · <a href="https://github.com/thecharge/prpl-lang/releases/tag/v{html.escape(prpl_ver)}" target="_blank" rel="noopener">Releases</a> · MIT License</footer>
    </main>
    {toc_html}
  </div>
  {script_block}
</body>
</html>
"""
