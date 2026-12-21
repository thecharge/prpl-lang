"""Landing page samples loaded directly from tested PRPL examples."""

from __future__ import annotations

from prpl_highlight import highlight_prpl
from site_markdown import encode_code_hash
from site_sources import ROOT

SHOWCASE_DIR = ROOT / "examples" / "site_showcase"

EXAMPLES = (
    (
        "tab-api",
        "Web API",
        "Health probe, OpenAPI 3.1, typed user CRUD, metrics, and bad-input tests.",
        SHOWCASE_DIR / "api_crud_metrics.prpl",
        "guides/http-services.html",
        "HTTP Services Guide",
    ),
    (
        "tab-safe",
        "Math",
        "Irreducible quadratic solver with ^, ternary ? :, |> pipes, and a 4 MB arena.",
        SHOWCASE_DIR / "quadratic_math.prpl",
        "PRPL-Syntax.html",
        "Language Reference",
    ),
    (
        "tab-data",
        "JSONL",
        "Lazy JSONL file stream with typed validation, exact Decimal totals, and safe error skipping.",
        SHOWCASE_DIR / "lazy_jsonl_data.prpl",
        "benchmarks.html",
        "Performance Lab",
    ),
)


def showcase_projects():
    for _, label, _, source, *_ in EXAMPLES:
        files = {path.name: path.read_text(encoding="utf-8") for path in (source, SHOWCASE_DIR / "pkg.toml")}
        if source.stem == "lazy_jsonl_data":
            files["orders.jsonl"] = (SHOWCASE_DIR / "orders.jsonl").read_text(encoding="utf-8")
        yield {
            "id": source.stem,
            "name": f"Showcase · {label}",
            "default_file": source.name,
            "default_level": 2,
            "files": files,
        }


def render_intro() -> str:
    source = (ROOT / "examples/01_hello.prpl").read_text(encoding="utf-8")
    hello = source.partition("\n")[2].strip() if source.startswith("//") else source.strip()
    return f"""\
    <section class="home-intro">
      <div class="intro-copy">
        <h1>Typed code.<br>Bounded memory.</h1>
        <p>Run PRPL in your browser or compile it to a native binary without a garbage collector.</p>
        <div class="hero-actions">
          <a class="btn-primary" href="ide/index.html{encode_code_hash(hello)}">Try PRPL →</a>
          <a class="install-link" href="README.html#install-and-hello-world">Install PRPL</a>
        </div>
      </div>
      <figure class="hello-sample">
        <figcaption>01_hello.prpl</figcaption>
        <pre><code class="language-prpl">{highlight_prpl(hello)}</code></pre>
        <samp><span aria-hidden="true">›</span> Hello, PRPL!</samp>
      </figure>
    </section>"""


def render_code_poster() -> str:
    radios = []
    labels = []
    panes = []
    for idx, (tid, tab_label, caption, src_path, doc_href, doc_text) in enumerate(
        EXAMPLES
    ):
        checked = " checked" if idx == 0 else ""
        code = src_path.read_text(encoding="utf-8").strip()
        radios.append(
            f'<input class="poster-radio" type="radio" name="sample" id="{tid}"{checked}>'
        )
        labels.append(f'<label class="poster-tab" for="{tid}">{tab_label}</label>')
        highlighted = highlight_prpl(code)
        panes.append(
            f"""\
        <div class="poster-pane pane-{idx}">
          <div class="poster-caption">{caption} Choose Test in the IDE to run the example.</div>
          <div class="poster-code-wrap">
            <pre><code class="language-prpl">{highlighted}</code></pre>
          </div>
          <div class="poster-foot">
            <a class="poster-link" href="ide/index.html#project={src_path.stem}">Open in Browser IDE →</a>
            <a class="poster-doc" href="{doc_href}">{doc_text}</a>
          </div>
        </div>"""
        )
    return (
        '      <div class="code-poster" role="group" aria-label="PRPL code examples">\n'
        + "\n".join(f"        {r}" for r in radios)
        + '\n        <div class="poster-bar">\n'
        + '          <span class="poster-dots" aria-hidden="true"><i></i><i></i><i></i></span>\n'
        + '          <div class="poster-tabs">\n'
        + "\n".join(f"            {l}" for l in labels)
        + "\n          </div>\n"
        + "        </div>\n"
        + "\n".join(panes)
        + "\n      </div>"
    )
