"""Clean, newcomer-friendly 3-tab syntax-highlighted PRPL code poster (zero overflow)."""

from prpl_highlight import highlight_prpl

EXAMPLES = (
    (
        "tab-api",
        "Web API",
        "Validate input, add money safely, and auto-trace every request.",
        """\
use "std/http"
use "std/iso"
use "std/decimal"

type Order = { email: text, total: text }

@post("/orders")
@span("orders.create")
fn create(req: Request) -> Response {
    let body  = req.json() as Order or exit
    let email = iso.email(body.email) or exit
    let total = decimal.add(body.total, "0.50")
    let out   = { ...body, email: email, total: total }
    return http.json(201, out)
}""",
        "ide/index.html",
        "Open in Browser IDE →",
        "guides/http-services.html",
        "Web API Guide",
    ),
    (
        "tab-data",
        "Fast Data",
        "Stream large files in 14 MB of RAM and run across all CPU cores.",
        """\
use "std/iso"

fn valid_ibans(lines: stream<text>) -> stream<text> {
    for line in lines {
        let iban = iso.iban(line) or continue
        yield iban
    }
}

fn squares(xs: int[]) -> int[] {
    return [for x in xs cap 0 { x * x }]
}

fn main() {
    mem.limit(14<MB>) {
        print(squares([2, 3, 4]))
    } or exit
}""",
        "ide/index.html",
        "Open in Browser IDE →",
        "benchmarks.html",
        "See Benchmarks",
    ),
    (
        "tab-safe",
        "Safe Math & Tests",
        "Catch unit mismatches and range bugs before your code runs.",
        """\
type Port = int(1, 65535)

fn speed(d: float<m>, t: float<s>) -> float<m/s> {
    return d / t
}

fn clamp_port(p: int) -> Port {
    if p < 1 { return 1 }
    if p > 65535 { return 65535 }
    return p
}

@unit
test "speed and port stay valid" {
    assert(clamp_port(0) == 1)
    assert(speed(10.0<m>, 2.0<s>) == 5.0<m/s>)
}""",
        "ide/index.html",
        "Open in Browser IDE →",
        "PRPL-Syntax.html",
        "Syntax Guide",
    ),
)


def render_hero_code_poster() -> str:
    radios = []
    labels = []
    panes = []
    for idx, (tid, tab_label, caption, code, ide_href, ide_text, doc_href, doc_text) in enumerate(
        EXAMPLES
    ):
        checked = " checked" if idx == 0 else ""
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
