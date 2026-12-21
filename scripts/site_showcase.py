"""Verified 3-tab syntax-highlighted PRPL code poster loaded directly from tested .prpl files."""

from __future__ import annotations

from pathlib import Path

from prpl_highlight import highlight_prpl
from site_sources import ROOT

SHOWCASE_DIR = ROOT / "examples" / "site_showcase"

EXAMPLES = (
    (
        "tab-api",
        "Web API + OpenAPI + Metrics",
        "User account CRUD, auto-generated OpenAPI 3.1, live memory metrics, error handling, and tests.",
        SHOWCASE_DIR / "api_crud_metrics.prpl",
        "ide/index.html",
        "Open in Browser IDE →",
        "guides/http-services.html",
        "HTTP Services Guide",
    ),
    (
        "tab-safe",
        "Quadratic Math + Pipes + Memory",
        "Irreducible quadratic solver using |> pipelines, bounded 4 MB arena, and edge-case tests.",
        SHOWCASE_DIR / "quadratic_math.prpl",
        "ide/index.html",
        "Open in Browser IDE →",
        "PRPL-Syntax.html",
        "Language Reference",
    ),
    (
        "tab-data",
        "Lazy JSONL + Safe Validation",
        "Lazy yield stream with typed schema validation that skips malformed rows without crashing.",
        SHOWCASE_DIR / "lazy_jsonl_data.prpl",
        "ide/index.html",
        "Open in Browser IDE →",
        "benchmarks.html",
        "Performance Lab (11 Suites)",
    ),
)


def render_hero_code_poster() -> str:
    radios = []
    labels = []
    panes = []
    for idx, (tid, tab_label, caption, src_path, ide_href, ide_text, doc_href, doc_text) in enumerate(
        EXAMPLES
    ):
        checked = " checked" if idx == 0 else ""
        code = src_path.read_text(encoding="utf-8").strip()
        radios.append(
            f'<input class="poster-radio" type="radio" name="hero-tab" id="{tid}"{checked}>'
        )
        labels.append(f'<label class="poster-tab" for="{tid}">{tab_label}</label>')
        highlighted = highlight_prpl(code)
        panes.append(
            f"""\
        <div class="poster-pane pane-{idx}">
          <div class="poster-caption">{caption}</div>
          <div class="poster-code-wrap">
            <pre><code class="language-prpl">{highlighted}</code></pre>
          </div>
          <div class="poster-foot">
            <a class="poster-link" href="{ide_href}">{ide_text}</a>
            <a class="poster-doc" href="{doc_href}">{doc_text}</a>
          </div>
        </div>"""
        )
    return (
        '      <div class="code-poster" aria-label="PRPL code examples">\n'
        + "\n".join(f"        {r}" for r in radios)
        + '\n        <div class="poster-bar">\n'
        + '          <span class="poster-dots" aria-hidden="true"><i></i><i></i><i></i></span>\n'
        + '          <div class="poster-tabs" role="tablist">\n'
        + "\n".join(f"            {l}" for l in labels)
        + "\n          </div>\n"
        + "        </div>\n"
        + "\n".join(panes)
        + "\n      </div>"
    )
