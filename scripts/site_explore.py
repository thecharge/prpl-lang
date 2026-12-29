"""Static, progressively enhanced browsers for examples, chapters and recorded runs."""

import html
import json
import re
from pathlib import Path

from site_sources import ROOT, public_file
from site_markdown import encode_code_hash
from vector_evidence import engine_rows


EXPERIMENTS = (
    ("hopf-loom", "Hopf Loom", "Geometry", "Turn a linked sculpture through four dimensions and export the mesh.", "loom"),
    ("echo-vault", "Echo Vault", "Ray casting", "Navigate a maze, then rewind the simulation one tick at a time.", "echo-vault"),
    ("bloody-good", "Bloody Good", "Fluid motion", "Reverse 616 trajectories and watch the drops find their letters.", "bloody-good"),
    ("event-horizon", "Event Horizon", "Terminal graphics", "Bend light into an ANSI frame and inspect the design tokens.", "event-horizon"),
    ("yesterday", "Yesterday", "Cellular automata", "Draw a target and search for the board that creates it in one step.", ""),
)


def life_poster():
    source = (ROOT / "examples/yesterday/main.prpl").read_text()
    rows = re.findall(r"`([.#]+)`", source.split("enum ImageError")[0])
    if not rows or len(set(map(len, rows))) != 1:
        raise ValueError("Invalid Yesterday logo")
    cells = "".join(f'<rect x="{x*10}" y="{y*10}" width="8" height="8" rx="1" class="cell-{int(c == "#")}"/>'
                    for y, row in enumerate(rows) for x, c in enumerate(row))
    return f'<svg viewBox="-13 -30 {len(rows[0])*10+26} 99" aria-hidden="true">{cells}</svg>'


def showcase():
    slides, tabs = [], []
    for i, (slug, name, topic, description, image) in enumerate(EXPERIMENTS):
        poster = f'<img src="../assets/{image}.webp" alt="">' if image else life_poster()
        slides.append(f"""<div class="ex-slide" id="view-{slug}">
          <a class="ex-art" href="../{slug}.html" aria-label="Open {name}">{poster}</a>
          <div><small>0{i+1} / {topic}</small><strong>{name}</strong><p>{description}</p>
          <a class="btn-primary" href="../{slug}.html">Launch demo →</a>
          <a href="{slug.replace('-', '_')}/main.prpl">Source</a></div></div>""")
        tabs.append(f'<button type="button" aria-controls="view-{slug}" aria-pressed="{str(i == 0).lower()}">'
                    f'{poster}<span>{name}</span></button>')
    return f"""<p><a href="../guides/http-services.html">Web</a> · Build a search form and validate requests in a compiled server.</p>
    <p>Browse the <a href="#source-library">source library</a> to read and copy a program.</p>
    <h2 id="lab">Interactive lab</h2>
    <p><a href="../design-system.html">Climate controls</a> · <a href="../pulse.html">PRPL Pulse</a> ·
    <a href="../opentui-rune.html">OpenTUI and Rune</a></p>
    <section class="ex-gallery" aria-label="Interactive WebAssembly examples">
    {''.join(slides)}<div class="ex-select" hidden>{''.join(tabs)}</div></section>"""


def source_library():
    root = ROOT / "examples"
    rows = []
    projects = json.loads((ROOT / "web/projects.json").read_text())
    entries = {p["files"][p["default_file"]]: p["id"] for p in projects}
    for path in sorted(root.rglob("*.prpl")):
        if not public_file(path):
            continue
        rel = path.relative_to(root)
        group = source_group(rel)
        name = html.escape(rel.as_posix())
        source = path.read_text(encoding="utf-8")
        target = ""
        if source in entries:
            target = "#project=" + entries[source]
        elif group == "Language":
            target = encode_code_hash(source)
        rows.append(f'<li data-kind="{group}"><a href="{name}" data-ide="{target}">{name}</a><span>{group}</span></li>')
    choices = "".join(f'<option>{group}</option>' for group in ("Language", "Browser", "Projects", "Tests"))
    return f"""<section class="library" id="source-library">
    <h2>Explore the source</h2>
    <div class="library-tools" hidden>
      <input type="search" aria-label="Filter example files" placeholder="Find a file or project…">
      <select aria-label="Example category"><option value="">All categories</option>{choices}</select>
      <output aria-live="polite">{len(rows)} files</output>
    </div>
    <ul tabindex="0" aria-label="PRPL source files">{''.join(rows)}</ul>
    <dialog aria-labelledby="file-path">
      <form method="dialog"><strong id="file-path"></strong><button>Close</button></form>
      <div class="code-block"><div class="code-bar"><span>PRPL</span><a download>Download</a>
      <a class="open-ide" hidden>Open in IDE →</a></div>
      <pre tabindex="0"><code></code></pre></div>
    </dialog></section>"""


def source_group(path: Path):
    if path.stem.endswith("_test"):
        return "Tests"
    if path.parts[0] == "browser":
        return "Browser"
    return "Language" if path.name[0].isdigit() else "Projects"


def chapter_map(body):
    """Use the published chapter links as the source for a readable, responsive map."""
    prefix, chapters = body.split('<h2 id="chapters">', 1)
    title = prefix.split('<div class="mermaid-wrap">')[0]
    links = re.findall(r'<li><a href="([^"]+)">(.+?)</a>\.</li>', chapters)
    if not links or len(links) != chapters.count("<li>"):
        raise ValueError("Incomplete book index")
    cards = []
    for url, name in links:
        number = Path(url).stem.split("-", 1)[0]
        cards.append(f'<li><a href="{url}"><small>{number}</small><strong>{name}</strong><span aria-hidden="true">↗</span></a></li>')
    return f"""{title}<p>Follow the lessons in order, or open a chapter to edit its examples in the browser.</p>
    <h2 id="chapters">Chapters</h2><nav aria-label="Book chapters"><ol class="chapter-grid">{''.join(cards)}</ol></nav>"""


EXAMPLE_TRACKS = (
    ("getting-started", "Getting Started"),
    ("cli-systems", "CLI & Systems"),
    ("http-apis-auth", "HTTP/APIs & Auth"),
    ("data-streaming", "Data/Streaming"),
    ("gpu", "GPU"),
    ("embedded-mcu", "Embedded/MCU"),
    ("tui-design-system", "TUI & Design System"),
    ("distributed-cluster", "Distributed/Cluster"),
    ("lab", "Live WASM Lab"),
    ("source-library", "Source Library"),
)


def track_nav():
    links = "".join(f'<a href="#{slug}">{label}</a>' for slug, label in EXAMPLE_TRACKS)
    return f'<nav class="lab-links" aria-label="Example tracks">{links}</nav>'


def explore_doc(rel, body):
    if rel == "examples/README.html":
        return body.replace("</h1>", "</h1>" + track_nav(), 1) + showcase() + source_library()
    if rel == "language/index.html":
        return chapter_map(body)
    if re.match(r"language/\d\d[a-z]?-", rel):
        links = sorted(path for path in (ROOT / "docs/language").glob("[0-9][0-9]*.md") if public_file(path))
        markers = []
        for path in links:
            number = path.stem.split("-", 1)[0]
            current = ' aria-current="page"' if path.stem == Path(rel).stem else ''
            name = html.escape(path.read_text().splitlines()[0].lstrip("# "))
            markers.append(f'<a href="{path.stem}.html" title="{name}" aria-label="{name}"{current}>{number}</a>')
        return body.replace("</h1>", '</h1><nav aria-label="Chapter navigation" class="chapter-steps">'
                            + "".join(markers) + "</nav>", 1)
    return body


def lab_chart(reference):
    series = {}
    for name in ("prpl", "qdrant"):
        rows = engine_rows(reference, name + "-rest-sq8-m64-ef512", "dbpedia-openai-100K-1536-angular")
        series[name] = [{k: row[k] for k in ("parallel", "ef", "rps", "recall", "p95_time")} for row in rows]
    data = html.escape(json.dumps(series, allow_nan=False), quote=True)
    return f"""<figure class="lens" data-results="{data}" hidden>
      <figcaption>Vector search · DBpedia 100K</figcaption>
      <div class="lens-controls">
        <select aria-label="Vector metric"><option value="rps">Requests / s</option>
          <option value="p95_time">p95 latency · ms</option><option value="recall">Recall@10 · %</option></select>
        <select aria-label="Clients"><option value="100">100 clients</option><option value="1">1 client</option></select>
      </div>
      <div class="lens-plot" aria-live="polite"></div>
      <a href="#vector-comparison">Search breadth (ef) and method →</a></figure>"""
