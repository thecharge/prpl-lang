"""0-click front-door 3-script visual showcase for https://prpl.sndv.xyz/."""

SHOWCASE_HTML = """\
    <section class="showcase-section" id="why-prpl">
      <div class="section-head">
        <span class="eyebrow">0-Click Language Tour · Real PRPL Syntax</span>
        <h2>See How PRPL Shines in Three Scripts</h2>
        <p>Every script compiles to a single zero-GC native binary (C11/LLVM), WebAssembly, or embedded target. No garbage collector, no runtime VM overhead, and built-in compile-time verification.</p>
      </div>

      <div class="showcase-grid">
        <article class="showcase-card">
          <div class="showcase-head">
            <span class="eyebrow">1 · Typed HTTP API + O(1) Arena</span>
            <h3>Compiled Routes, Zero GC Pauses</h3>
            <p class="showcase-why"><strong>Why it shines:</strong> Route decorators compile into a static radix router with automatic OpenTelemetry spans, schema validation, and O(1) arena reset on return.</p>
          </div>
          <pre><code class="language-prpl">use "std/http"
use "std/iso"
use "std/decimal"

type Charge = {
    email: text(3, 254),
    amount: text(1, 32),
    currency: text(3, 3)
}

@post("/v1/charges")
@validate(body: Charge)
fn create_charge(req: Request) -&gt; Response {
    let email = iso.email(req.body.email) or return http.json(400, { error: "bad email" })
    let cur   = iso.currency(req.body.currency) or return http.json(400, { error: "bad currency" })
    let total = decimal.add(req.body.amount, "0.30") or return http.json(400, { error: "bad amount" })
    return http.json(201, { email: email, currency: cur, total: total })
}</code></pre>
          <div class="showcase-nits">
            <span class="nit-pill">Static radix router</span>
            <span class="nit-pill">O(1) arena reset</span>
            <span class="nit-pill">Exact 128-bit Decimal</span>
            <span class="nit-pill">Auto OTel spans</span>
          </div>
          <div class="showcase-foot">
            <a class="btn-secondary" href="guides/http-services.html">HTTP Guide</a>
            <a class="btn-secondary" href="ide/index.html">Try in Browser IDE →</a>
          </div>
        </article>

        <article class="showcase-card">
          <div class="showcase-head">
            <span class="eyebrow">2 · Bounded-RAM Streaming + ISO &amp; Time</span>
            <h3>Stream Gigabytes in 1.28 MB RAM</h3>
            <p class="showcase-why"><strong>Why it shines:</strong> Pull-based <code>yield</code> streams plus <code>mem.limit(14&lt;MB&gt;)</code> enforce hard memory ceilings while built-in <code>std/time</code> and <code>std/iso</code> validate RFC 3339 timestamps and Mod-97 IBANs.</p>
          </div>
          <pre><code class="language-prpl">use "std/time"
use "std/iso"
use "std/decimal"

fn parse_settlements(lines: stream&lt;text&gt;) -&gt; stream&lt;text&gt; {
    for line in lines {
        let ts   = time.parse_rfc3339("2026-12-20T07:30:00Z") or continue
        let iban = iso.iban("DE89 3704 0044 0532 0130 00") or continue
        let net  = decimal.sub("100.00", "2.50") or continue
        yield "{time.format_date(ts)}|{iban}|{net}"
    }
}

fn main() {
    mem.limit(14&lt;MB&gt;) {
        let rows = read("ledger.ndjson") |&gt; parse_settlements
        for r in rows { print(r) }
    } or exit
}</code></pre>
          <div class="showcase-nits">
            <span class="nit-pill">Hard 14 MB cap</span>
            <span class="nit-pill">Lazy yield |&gt;</span>
            <span class="nit-pill">RFC 3339 std/time</span>
            <span class="nit-pill">Mod-97 IBAN</span>
          </div>
          <div class="showcase-foot">
            <a class="btn-secondary" href="benchmarks.html">1 GiB Benchmark</a>
            <a class="btn-secondary" href="guides/stdlib-reference.html">Stdlib Reference →</a>
          </div>
        </article>

        <article class="showcase-card">
          <div class="showcase-head">
            <span class="eyebrow">3 · Parallel cap + Units + Z3 Proofs</span>
            <h3>Bounded Parallelism &amp; Compile-Time Math</h3>
            <p class="showcase-why"><strong>Why it shines:</strong> <code>cap N</code> scales cleanly across cgroup CPU limits, physical units catch <code>m</code> vs <code>s</code> bugs at compile time (<code>E012</code>), and vendored Z3 proves invariants before code runs.</p>
          </div>
          <pre><code class="language-prpl">fn velocity(dist: float&lt;m&gt;, elapsed: float&lt;s&gt;) -&gt; float&lt;m/s&gt; {
    return dist / elapsed
}

fn clamp_port(p: int) -&gt; int(1, 65535) {
    if p &lt; 1 { return 1 }
    if p &gt; 65535 { return 65535 }
    return p
}

prove "clamp_port stays in valid TCP range" {
    requires p &gt;= -1000 and p &lt;= 100000
    let out = clamp_port(p)
    ensures out &gt;= 1 and out &lt;= 65535
}

fn score_batch(xs: int[]) -&gt; int[] {
    return [for x in xs cap 0 { x * x }]
}</code></pre>
          <div class="showcase-nits">
            <span class="nit-pill">Zero-cost &lt;m/s&gt; units</span>
            <span class="nit-pill">Vendored Z3 SMT</span>
            <span class="nit-pill">cgroup-aware cap 0</span>
            <span class="nit-pill">Refined int(1, 65535)</span>
          </div>
          <div class="showcase-foot">
            <a class="btn-secondary" href="PRPL-Syntax.html">Syntax Reference</a>
            <a class="btn-secondary" href="language/11-proofs-and-targets.html">Proofs Chapter →</a>
          </div>
        </article>
      </div>
    </section>
"""
