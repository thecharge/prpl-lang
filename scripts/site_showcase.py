"""Landing page samples loaded directly from tested PRPL examples."""

from __future__ import annotations

from html import escape

from prpl_highlight import highlight_prpl
from site_sources import ROOT, workspace_version

SHOWCASE_DIR = ROOT / "examples" / "site_showcase"

EXAMPLES = (
    (
        "tab-api",
        "Web",
        "Validate users, serve OpenAPI and count failed HTTP requests.",
        SHOWCASE_DIR / "api_crud_metrics" / "api_crud_metrics.prpl",
        "guides/http-services.html",
        "Web API Guide",
    ),
    (
        "tab-safe",
        "Math",
        "Solve quadratic equations and filter complex roots within 4 MB.",
        SHOWCASE_DIR / "quadratic_math" / "quadratic_math.prpl",
        "PRPL-Syntax.html",
        "Syntax Guide",
    ),
    (
        "tab-data",
        "Lazy",
        "Stream JSONL orders, skip invalid rows and sum exact Decimal amounts.",
        SHOWCASE_DIR / "lazy_jsonl_data" / "lazy_jsonl_data.prpl",
        "benchmarks.html",
        "See Benchmarks",
    ),
    (
        "tab-mcu",
        "ESP32",
        "Encode ESP32-C61 GPIO8 WS2812B NeoPixel frames and GPIO9 BOOT override.",
        SHOWCASE_DIR / "esp32c61_neopixel" / "esp32c61_neopixel.prpl",
        "guides/mcu-esp32c61.html",
        "ESP32-C61 Guide",
    ),
)


def showcase_projects():
    for _, label, _, source, *_ in EXAMPLES:
        files = {path.name: path.read_text(encoding="utf-8") for path in (source, source.with_name("pkg.toml"))}
        if source.stem == "lazy_jsonl_data":
            files["orders.jsonl"] = source.with_name("orders.jsonl").read_text(encoding="utf-8")
        yield {
            "id": source.stem,
            "name": f"Showcase · {label}",
            "default_file": source.name,
            "default_level": 2,
            "files": files,
        }


def render_intro() -> str:
    version = escape(workspace_version())
    return f"""\
    <section class="home-intro home-intro-code">
      <div class="intro-copy">
        <span class="eyebrow">PRPL v{version} · MIT License</span>
        <h1>Fast, safe software without a garbage collector.</h1>
        <p>PRPL reads like a scripting language and compiles to a single native binary. Enjoy predictable memory, built-in tests, and zero GC pauses.</p>
        <div class="hero-actions">
          <a class="btn-primary" href="ide/index.html">Try PRPL in Browser IDE →</a>
          <a class="btn-secondary" href="guides/types-and-conversions.html">Explore Types &amp; Units</a>
          <a class="btn-secondary" href="PRPL-Syntax.html">Syntax Cheat Sheet</a>
          <a class="btn-secondary" href="https://github.com/thecharge/prpl-lang" target="_blank" rel="noopener">GitHub ↗</a>
        </div>
        <div class="hero-install">
          <span class="install-label">Install to <code>~/.local/bin/prpl</code> (Linux x86_64 · SHA-256 checked) · <a href="README.html#install-and-hello-world">Install guide</a> · <a href="guides/building-from-source.html">Build from source</a></span>
          <pre><code>curl -fsSL https://github.com/thecharge/prpl-lang/releases/download/v{version}/install.sh | bash</code></pre>
        </div>
      </div>
{render_code_poster()}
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
          <div class="poster-caption">{caption}</div>
          <div class="poster-code-wrap" tabindex="0" role="region" aria-label="{tab_label} source">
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
