"""Sleek 3-tab syntax-highlighted PRPL code poster for the hero right column."""

from prpl_highlight import highlight_prpl

EXAMPLES = (
    (
        "tab-http",
        "HTTP + OTel + Spread",
        "api.prpl",
        """\
use "std/http"
use "std/iso"
use "std/decimal"

type Order   = { email: text(3, 254), total: text }
type Receipt = Order | { error: text }

@post("/orders")
@span("orders.create")
fn create(req: Request) -> Response {
    let body  = req.json() as Order or return http.json(400, { error: "bad body" })
    let email = iso.email(body.email) or return http.json(400, { error: "bad email" })
    let total = decimal.add(body.total, "0.50") or exit
    // Record spread builds a new arena value with O(1) reset on return
    return http.json(201, { ...body, email: email, total: total })
}""",
        "Static radix router · O(1) arena reset · Auto OTel span · Zero GC",
        "guides/http-services.html",
        "HTTP Guide →",
    ),
    (
        "tab-types",
        "Types + Units + Proofs",
        "verify.prpl",
        """\
use "std/time"

type Port = int(1, 65535)

fn speed(dist: float<m>, dt: float<s>) -> float<m/s> {
    return dist / dt
}

fn clamp_port(p: int) -> Port {
    if p < 1 { return 1 }
    if p > 65535 { return 65535 }
    return p
}

// Vendored Z3 verifies this property at compile time
prove "clamp_port always returns a valid Port" {
    requires p >= -1000 and p <= 100000
    let out = clamp_port(p)
    ensures out >= 1 and out <= 65535
}""",
        "Refined bounds · Zero-cost <m/s> units · Vendored Z3 SMT proofs",
        "PRPL-Syntax.html",
        "Syntax & Types →",
    ),
    (
        "tab-stream",
        "Streams + Parallel + Tests",
        "pipeline.prpl",
        """\
use "std/time"
use "std/iso"

fn valid_ibans(lines: stream<text>) -> stream<text> {
    for line in lines {
        let iban = iso.iban(line) or continue
        yield iban
    }
}

fn score_all(xs: int[]) -> int[] {
    return [for x in xs cap 0 { x * x }]
}

@unit
test "bounded stream and parallel cap" {
    mem.limit(14<MB>) {
        let out = score_all([2, 3, 4])
        assert(out == [4, 9, 16])
    } or exit
}""",
        "Hard 14 MB cap · Lazy yield |> · cgroup-aware cap 0 · Built-in @unit tests",
        "benchmarks.html",
        "Performance Lab →",
    ),
)


def render_hero_code_poster() -> str:
    radios = []
    labels = []
    panes = []
    for idx, (tid, tab_label, filename, code, footer, href, link_text) in enumerate(EXAMPLES):
        checked = " checked" if idx == 0 else ""
        radios.append(
            f'<input class="poster-radio" type="radio" name="hero-tab" id="{tid}"{checked}>'
        )
        labels.append(f'<label class="poster-tab" for="{tid}">{tab_label}</label>')
        highlighted = highlight_prpl(code)
        panes.append(
            f"""\
        <div class="poster-pane pane-{idx}">
          <div class="poster-code-wrap">
            <pre><code class="language-prpl">{highlighted}</code></pre>
          </div>
          <div class="poster-foot">
            <span class="poster-status">{footer}</span>
            <a class="poster-link" href="{href}">{link_text}</a>
          </div>
        </div>"""
        )
    return (
        '      <div class="code-poster" aria-label="Interactive PRPL syntax showcase">\n'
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
