"""Build the syntax finder from the same parsed rows that readers see."""

import html
import re

from site_markdown import md_to_html, slugify


def terms(header, cells):
    if header == "Precedence":
        for token in re.findall(r"`([^`]+)`", cells[2]):
            # Symbolic spellings retain their identity when rows change order.
            yield "operator-" + slugify(cells[1]) + "-" + token.encode().hex(), token, cells[1]
    elif header in {"Keyword", "Type", "Decorator"}:
        for token in re.findall(r"`([^`]+)`", cells[0]):
            yield header.lower() + "-" + slugify(token), token, header
    elif header in {"Task", "What you know", "Call"}:
        code = cells[0] if header == "Call" else cells[1]
        for name in re.findall(r"`([a-z]+\.\w+)\(", code):
            yield "call-" + slugify(name), name, "Library"
    elif header == "Level":
        yield "level-" + cells[0], "Level " + cells[0], cells[1]
    elif header in {"Pattern", "Expression"}:
        name = cells[0].strip("`")
        yield header.lower() + "-" + name.encode().hex(), name, header
    elif header == "Declaration":
        name = cells[1].strip("`")
        yield "declaration-" + name.encode().hex(), name, "Expression"


class ConstructIndex:
    def __init__(self):
        self.items = {}

    def row(self, headers, cells):
        markers = []
        for key, token, category in terms(headers[0], cells):
            if key in self.items:
                raise ValueError(f"Duplicate syntax target {key}")
            self.items[key] = (token, category)
            markers.append(f'<span class="construct" id="{html.escape(key)}"></span>')
        if not markers:
            raise ValueError(f"Unindexed syntax row {cells[0]}")
        return "".join(markers)

    def render(self, toc):
        links = [(key, title, "Guide") for _, title, key in toc]
        links.extend((key, *pair) for key, pair in self.items.items())
        choices = "".join(
            f'<li><a href="#{html.escape(key)}">{html.escape(token)} '
            f'<small>{html.escape(group)}</small></a></li>'
            for key, token, group in links
        )
        return f"""
        <section class="syntax-finder" aria-label="Syntax index">
          <label for="construct-search">Find a language feature</label>
          <input type="search" id="construct-search" placeholder="Try ||, spread, @get or iso.country"
            autocomplete="off" aria-controls="construct-results">
          <details>
            <summary>Browse the index <span aria-live="polite">({len(links)})</span></summary>
            <ul id="construct-results">{choices}</ul>
          </details>
        </section>"""


def syntax_page(path):
    index = ConstructIndex()
    body, toc = md_to_html(path.read_text(encoding="utf-8"), "ide/index.html",
                           source=str(path), syntax=index)
    aliases = {
        "exact-temporal-types-std-time": "work-with-utc-milliseconds-std-time",
        "exact-standard-iso-network-types-std-iso": "look-up-countries-and-currencies-std-iso",
    }
    for old, new in aliases.items():
        heading = f'<h3 id="{new}">'
        if body.count(heading) != 1:
            raise ValueError(f"Lost bookmark destination for {old}")
        body = body.replace(heading, heading + f'<span id="{old}" class="construct"></span>')
    return body.replace("</h1>", "</h1>" + index.render(toc), 1), toc
