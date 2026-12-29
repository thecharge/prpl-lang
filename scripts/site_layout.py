"""Render shared navigation and the documentation page layout."""

from __future__ import annotations

import html

from distribution import load_distribution, release_tag_url, site_url
from site_markdown import extract_md_title
from site_sources import ROOT, public_file

CSP_META = (
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; "
    "img-src 'self' data:; font-src 'self' data:; connect-src 'self'; "
    "object-src 'none'; base-uri 'self'"
)

LAB = [
    ("Interactive Demos", "demos.html"),
    ("Thermostat and terminal", "design-system.html"),
    ("PRPL Pulse", "pulse.html"),
    ("OpenTUI and Rune", "opentui-rune.html"),
    ("Hopf Loom", "hopf-loom.html"),
    ("Yesterday", "yesterday.html"),
    ("Bloody Good", "bloody-good.html"),
    ("Event Horizon", "event-horizon.html"),
    ("Echo Vault", "echo-vault.html"),
]
LAB_PATHS = {path for _, path in LAB}


def pages(folder, exclude=()):
    for md in sorted((ROOT / "docs" / folder).glob("*.md")):
        if md.stem not in exclude and public_file(md):
            yield extract_md_title(md), f"{folder}/{md.stem}.html"


def build_nav_model():
    reference = [
        ("Syntax and operators", "PRPL-Syntax.html"),
        ("Human–Agent Co-Design", "DESIGN.html"),
        ("Types, units and conversions", "guides/types-and-conversions.html"),
        ("Standard library", "guides/stdlib-reference.html"),
        ("Diagnostics", "guides/diagnostics.html"),
        ("Command line", "guides/cli-reference.html"),
        ("Compiler configuration", "guides/config-manifest.html"),
    ]
    lang_items: list[tuple[str, str]] = [("Language Book Index", "language/index.html")]
    lang_items.extend(pages("language", {"index", "book"}))
    if public_file(ROOT / "docs/language/book.md"):
        lang_items.append(("Complete Single-Page Book", "language/book.html"))

    guide_nav_titles = {
        "ffi-and-interop": "FFI & Interop (C / Python)",
        "gpu-and-embedded": "GPU & Embedded MCU Boards",
        "logging-and-observability": "Logging & Observability (OTel)",
        "memory-and-cluster": "Memory Model & Backends",
        "distributed-stages": "Distributed @stage & Checkpoints",
        "http-services": "Web · browser and HTTP server",
        "editors-and-lsp": "Editors, LSP & DAP Debugger",
    }

    examples_stems = {"design-patterns", "conformance-cases"}
    reference_paths = {path for _, path in reference}

    guide_items = [("Guides by task", "docs.html")]
    for title, path in pages("guides", examples_stems):
        if path not in reference_paths:
            stem = path.removeprefix("guides/").removesuffix(".html")
            guide_items.append((guide_nav_titles.get(stem, title), path))

    example_items: list[tuple[str, str]] = [
        ("Runnable Examples", "examples/README.html"),
        ("All 23 GoF Design Patterns", "guides/design-patterns.html"),
        ("Conformance Cases", "guides/conformance-cases.html"),
    ]

    std_items: list[tuple[str, str]] = []
    if (ROOT / "docs/std/index.md").is_file() and public_file(ROOT / "docs/std/index.md"):
        std_items.append(("Standard Library Index", "std/index.html"))
        std_items.extend(pages("std", {"index"}))

    int_items: list[tuple[str, str]] = [("Internals Index", "internals/index.html")]
    int_items.extend(pages("internals", {"index"}))
    for folder in ("dev", "guidelines"):
        reference.extend(pages(folder))

    groups = [
        ("Start", [("Install and run", "README.html"), ("Home", "index.html")]),
        ("Learn", lang_items),
        ("Reference", reference + std_items + int_items),
        ("Guides", guide_items),
        ("Examples", example_items + LAB),
        ("Performance", [("Workloads and results", "benchmarks.html")]),
    ]
    sections = {path: name for name, items in groups for _, path in items}
    if len(sections) != sum(len(items) for _, items in groups):
        raise ValueError("A page has more than one section")
    return groups, sections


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
        opened = " open" if any(path == current_rel for _, path in items) else ""
        parts.append(f'<details class="nav-group"{opened}>')
        parts.append(f'<summary class="nav-group-title">{html.escape(group_title)}</summary>')
        parts.append('<ul class="nav-list">')
        for title, rel in items:
            if rel == LAB[0][1]:
                parts.append(f'<li class="lab-heading"><a href="{prefix}examples/README.html#lab">Interactive lab</a></li>')
            cls = ' class="active" aria-current="page"' if rel == current_rel else ""
            parts.append(f'<li><a href="{prefix}{rel}"{cls}>{html.escape(title)}</a></li>')
        parts.append("</ul></details>")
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
    sections: dict[str, str],
    toc: list[tuple[int, str, str]],
    extra_scripts: list[str] | None = None,
) -> str:
    sidebar_html = render_sidebar(groups, current_rel, prefix)
    section = sections[current_rel]
    entries = dict(groups)[section]
    in_lab = current_rel in LAB_PATHS
    peers = [(label, path) for label, path in entries if (path in LAB_PATHS) == in_lab]
    pager_html = render_pager(peers, current_rel, prefix)
    toc_html = render_toc(toc)
    lab = f' / <a href="{prefix}examples/README.html#lab">Lab</a>' if in_lab else ""
    crumbs = (
        f'<div class="breadcrumbs"><a href="{prefix}index.html">PRPL</a>'
        f' / <a href="{prefix}{entries[0][1]}">{section}</a>{lab}'
        f' / <strong>{html.escape(title)}</strong></div>'
    )
    destinations = []
    for name, items in groups:
        active = ' aria-current="location"' if name == section else ''
        destinations.append(f'<a href="{prefix}{items[0][1]}"{active}>{name}</a>')
    scripts: list[str] = []
    if 'class="mermaid"' in body_html:
        scripts.append(f'<script src="{prefix}assets/mermaid.min.js" defer></script>')
    scripts.append(f'<script src="{prefix}assets/site.js" defer></script>')
    scripts.append(f'<script src="{prefix}assets/explore.js" defer></script>')
    for s in extra_scripts or []:
        scripts.append(f'<script type="module" src="{prefix}{s}"></script>')
    script_block = "\n  ".join(scripts)

    dist = load_distribution()
    prpl_ver = html.escape(dist.version)
    repo_url = html.escape(dist.repository, quote=True)
    tag_url = html.escape(release_tag_url(dist), quote=True)
    homepage_url = html.escape(dist.homepage, quote=True)
    homepage_label = html.escape(dist.homepage_label)
    author = html.escape(dist.author)
    license_name = html.escape(dist.license_name)

    canonical_url = site_url(dist, current_rel)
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
<body data-prefix="{prefix}" data-section="{section}">
  <a class="skip-link" href="#main-content">Skip to main content</a>
  <header class="top">
    <a class="brand-link" href="{prefix}index.html">PRPL <span class="brand-ver">v{prpl_ver}</span></a>
    <nav aria-label="Sections">
      {"".join(destinations)}
      <a class="gh-link" href="{repo_url}" target="_blank" rel="noopener" aria-label="PRPL GitHub Repository"><svg width="15" height="15" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" style="vertical-align:-2px;margin-right:4px"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z"/></svg>GitHub ↗</a>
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
      <footer class="site-footer">
        <div>PRPL v{prpl_ver} (created by {author} · <a href="{homepage_url}" target="_blank" rel="noopener">{homepage_label}</a>) · <a href="{repo_url}" target="_blank" rel="noopener">GitHub</a> · <a href="{tag_url}" target="_blank" rel="noopener">Releases</a> · {license_name}</div>
        <p class="site-disclaimer"><strong>Alpha Software Notice:</strong> PRPL is active alpha software under development; syntax, APIs, and binary formats may evolve before v1.0.0. Provided &ldquo;as is&rdquo; under the {license_name} without warranty. <strong>Independent Project &amp; Trademark Disclaimer:</strong> PRPL is an independent open-source programming language by {author} and is not affiliated with, endorsed by, or sponsored by the prpl Foundation, Purple Innovation, or any other third-party organization, product, or brand using &ldquo;PRPL&rdquo; or &ldquo;prpl&rdquo;. All third-party trademarks belong to their respective owners.</p>
      </footer>
    </main>
    {toc_html}
  </div>
  {script_block}
</body>
</html>
"""
