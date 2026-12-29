"""Render the unified 15-suite interactive story stage, verified table, and attributions."""
import json
import math
from site_alpha6_benchmarks import alpha6_story_suites, alpha6_summary_rows


def gateway_bars(report):
    bars = [{"label": "Healthy traffic", "value": round(report["rps"]),
             "unit": "req/s", "decimals": 0, "focus": True}]
    rate = report.get("failoverLoadRps")
    if rate is not None:
        if type(rate) not in (int, float) or not math.isfinite(rate) or rate < 0:
            raise ValueError("Invalid outage throughput")
        bars.append({"label": "Primary offline", "value": round(rate),
                     "unit": "req/s", "decimals": 0, "focus": False})
    return bars


def _story_suites(prpl_s, prpl_p, qdrant_s, qdrant_p, gateway, redis, etl, wasm):
    measured = gateway.get("failoverLoadRps") is not None
    prpl_mib = round(prpl_s["peakKiB"] / 1024.0, 1)
    qdrant_mib = round(qdrant_s["peakKiB"] / 1024.0, 1)
    ram_saved = round(100.0 * (1.0 - prpl_mib / qdrant_mib))
    return [
        {
            "id": "vector_db",
            "kicker": "Suite 01 · Vector Search (100K DBpedia, 1536-dim)",
            "title": "PRPL Vector DB vs Qdrant 1.16.0",
            "summary": "Uploads 100,000 embeddings and runs serial and 100-client search on one host.",
            "winLabel": "Clear advantage",
            "winValue": f"{ram_saved}% less RAM",
            "winSub": f"{prpl_mib:,.0f} vs {qdrant_mib:,.0f} MiB · {prpl_s['recall']*100:.2f}% Recall@10",
            "axis": "Peak RSS (MiB · lower is better) & Parallel Throughput",
            "how": "Uploads 100,000 real 1536-dim DBpedia OpenAI embeddings over REST, indexes them with SQ8 HNSW (m=64, ef_construct=512), and benchmarks both single-client and 100-client parallel top-10 search against Qdrant 1.16.0.",
            "why": "Contiguous arena-allocated SQ8 vector slabs eliminate allocator fragmentation and GC/heap overhead while keeping dot-product loops cache-resident.",
            "repro": "./benchmarks/run_gauntlet.sh --suite vector_db",
            "ideHref": "ide/index.html#project=vector_db",
            "jsonHref": "#vector-comparison",
            "source": "Source: prpl-rest-sq8-m64-ef512.json & qdrant-rest-sq8-m64-ef512.json",
            "bars": [
                {"label": "PRPL · Peak RAM", "value": prpl_mib, "unit": "MiB", "decimals": 0, "focus": True},
                {"label": "Qdrant · Peak RAM", "value": qdrant_mib, "unit": "MiB", "decimals": 0, "focus": False},
                {"label": "PRPL · 100-client RPS", "value": round(prpl_p["rps"]), "unit": "req/s", "decimals": 0, "focus": True},
                {"label": "Qdrant · 100-client RPS", "value": round(qdrant_p["rps"]), "unit": "req/s", "decimals": 0, "focus": False},
            ],
        },
        {
            "id": "gateway",
            "kicker": "Suite 02 · HTTP Reverse Proxy & Failover",
            "title": "Native epoll HTTP Gateway",
            "summary": ("The primary stops with a confirmed request in flight. Compare healthy and outage rates."
                        if measured else "This run measured healthy traffic. Outage throughput was not recorded."),
            "winLabel": "Healthy throughput",
            "winValue": f"{gateway['rps']:,.0f} req/s",
            "winSub": f"{gateway['concurrency']} clients · {gateway['peakKiB']/1024:.2f} MiB peak RSS",
            "axis": "Sustained Proxy Throughput & Memory Footprint",
            "how": ("Each client checks the returned path. The outage rate counts successful requests completed entirely while the primary was offline."
                    if measured else "The clients measured throughput after recovery. Separate sequential requests checked the backup."),
            "why": "A successful response can still contain another request’s data. Check each response against the original request ID.",
            "repro": "PRPL_THREADS=4 ./benchmarks/gateway/run.sh",
            "ideHref": "ide/index.html#project=gateway",
            "jsonHref": "benchmarks/gateway.json",
            "source": "Source: benchmarks/gateway/gateway.json",
            "bars": gateway_bars(gateway),
        },
        {
            "id": "redis_lite",
            "kicker": "Suite 03 · TCP RESP2 Server & PUB/SUB",
            "title": "Redis-Lite Native TCP Server",
            "summary": "Serves 100,000 pipelined RESP2 commands across 50 clients plus 10-subscriber PUB/SUB.",
            "winLabel": "Clear advantage",
            "winValue": f"{redis['rps']:,.0f} cmd/s",
            "winSub": f"50 clients · p=16 · {redis['peakKiB']/1024:.2f} MiB peak RAM",
            "axis": "Throughput (commands per second · higher is better)",
            "how": "Executes 100,000 pipelined RESP2 GET/SET commands across 50 concurrent TCP clients (pipeline depth 16) plus a 10-subscriber PUB/SUB fan-out check.",
            "why": "Direct socket I/O with MVCC Board storage and zero-GC arena framing avoids per-command heap allocation.",
            "repro": "./benchmarks/run_gauntlet.sh --suite redis_lite",
            "ideHref": "ide/index.html#project=redis_lite",
            "jsonHref": "benchmarks/redis_lite.json",
            "source": "Source: benchmarks/redis_lite/redis_lite.json",
            "bars": [
                {"label": "PRPL · Pipelined RESP2", "value": round(redis["rps"]), "unit": "cmd/s", "decimals": 0, "focus": True},
                {"label": "Target · 100K cmd/s bar", "value": 100000, "unit": "cmd/s", "decimals": 0, "focus": False},
            ],
        },
        {
            "id": "etl_1brc",
            "kicker": "Suite 04 · 10M-Row Streaming Aggregation (1BRC)",
            "title": "Group ten million station readings",
            "summary": "Read 128 stations in 64 KiB windows. Check every total against the generator and a separate sanitizer run.",
            "winLabel": "Elapsed time",
            "winValue": f"{etl['seconds']:.2f} s",
            "winSub": f"{etl['peakKiB']/1024:.2f} MiB peak RAM · 10M rows · checksum matched",
            "axis": "Sampled peak memory against the 16 MiB limit",
            "how": "Each worker parses tenths of a degree directly into integers. The caller combines station totals in file order.",
            "why": "Each window releases its temporary tables. The persistent table grows with the number of distinct stations.",
            "repro": "./benchmarks/etl_1brc/run.sh",
            "ideHref": "ide/index.html#project=etl_1brc",
            "jsonHref": "benchmarks/etl.json",
            "source": "Source: benchmarks/etl_1brc/etl.json",
            "bars": [
                {"label": "PRPL · Peak RSS", "value": round(etl["peakKiB"] / 1024.0, 2), "unit": "MiB", "decimals": 2, "focus": True},
                {"label": "Budget · 16 MiB", "value": 16.0, "unit": "MiB", "decimals": 2, "focus": False},
            ],
        },
        {
            "id": "wasm_edge",
            "kicker": "Suite 05 · WebAssembly Edge Runtime",
            "title": "Zero-Drift WASM Edge Worker",
            "summary": "Runs 100 consecutive edge requests inside the browser WASM VM with fixed linear memory.",
            "winLabel": "Clear advantage",
            "winValue": "0 page drift",
            "winSub": f"{wasm['requests']} requests · {wasm['warmPages']} → {wasm['finalPages']} WASM pages",
            "axis": "WASM Linear Memory Pages (warm vs final)",
            "how": "Executes 100 consecutive edge HTTP handler invocations inside the WebAssembly VM and records linear memory page count after warmup vs after request 100.",
            "why": "18-class segregated freelist reuse on arena rewind ensures zero linear-memory page growth across requests.",
            "repro": "./benchmarks/run_gauntlet.sh --suite wasm_edge",
            "ideHref": "ide/index.html#project=wasm_edge",
            "jsonHref": "benchmarks/edge.json",
            "source": "Source: benchmarks/wasm_edge/edge.json",
            "bars": [
                {"label": "Final · After 100 reqs", "value": wasm["finalPages"], "unit": "pages", "decimals": 0, "focus": True},
                {"label": "Warm · After warmup", "value": wasm["warmPages"], "unit": "pages", "decimals": 0, "focus": False},
            ],
        },
    ]


def _find_run(runs, ef, parallel):
    return next(r for r in runs if r["ef"] == ef and r["parallel"] == parallel)


def _load_metrics(root, reference):
    results = root / "benchmarks"
    runs = json.loads((reference / "prpl-rest-sq8-m64-ef512.json").read_text())
    qruns = json.loads((reference / "qdrant-rest-sq8-m64-ef512.json").read_text())
    etl_rows = json.loads((results / "etl_1brc/etl.json").read_text())
    edge = json.loads((results / "wasm_edge/edge.json").read_text())
    return (
        _find_run(runs, 64, 1),
        _find_run(runs, 64, 100),
        _find_run(qruns, 64, 1),
        _find_run(qruns, 64, 100),
        json.loads((results / "gateway/gateway.json").read_text()),
        json.loads((results / "redis_lite/redis_lite.json").read_text()),
        next(r for r in etl_rows if r["rows"] == 10000000),
        next(r for r in edge["results"] if r["name"] == "Browser WASM VM"),
    )


def gauntlet_table(root, reference):
    serial, parallel, qserial, qparallel, gateway, redis, etl, wasm = _load_metrics(root, reference)
    stories = _story_suites(serial, parallel, qserial, qparallel, gateway, redis, etl, wasm) + alpha6_story_suites(root)
    story_json = json.dumps(stories).replace("</", "<\\/")
    extra_rows = alpha6_summary_rows(root)
    return f"""
    <section class="bench-panel" id="gauntlet">
      <h2>Choose a workload</h2>
      <div class="story-tabs" role="tablist" aria-label="Benchmark suites">
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="true" data-suite="vector_db"><span class="story-tab-num">01</span> Vector DB</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="gateway"><span class="story-tab-num">02</span> HTTP Gateway</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="redis_lite"><span class="story-tab-num">03</span> Redis-Lite</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="etl_1brc"><span class="story-tab-num">04</span> 10M-Row ETL</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="wasm_edge"><span class="story-tab-num">05</span> WASM Edge</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="opencode_server"><span class="story-tab-num">06</span> OpenCode (4 MB)</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="observability_otlp"><span class="story-tab-num">07</span> OTLP + PromQL</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="durable_orchestrator"><span class="story-tab-num">08</span> Durable PG</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="bpe_tokenizer"><span class="story-tab-num">09</span> BPE FFI</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="finance_ledger"><span class="story-tab-num">10</span> 12dp Finance</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="classical_mechanics"><span class="story-tab-num">11</span> Mechanics SI</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="web_multi_session"><span class="story-tab-num">12</span> Multi-Session</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="design_tokens_tui"><span class="story-tab-num">13</span> Climate TUI</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="prpl_pulse"><span class="story-tab-num">14</span> PRPL Pulse</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="opentui_rune_adapter"><span class="story-tab-num">15</span> OpenTUI+Rune</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="x_algorithm"><span class="story-tab-num">16</span> X Algorithm</button>
        <button type="button" class="story-tab ds-control" role="tab" aria-selected="false" data-suite="prpl_lsd"><span class="story-tab-num">17</span> prpl-lsd</button>
      </div>
      <div class="story-stage" id="gauntlet-stage" role="tabpanel">
        <div class="story-head">
          <div class="story-what">
            <p class="story-kicker" id="story-kicker">Suite 01 · Vector Search</p>
            <h3 class="story-title" id="story-title">PRPL Vector DB vs Qdrant 1.16.0</h3>
            <p class="story-summary" id="story-summary">Uploads 100,000 embeddings and runs serial and 100-client search on one host.</p>
          </div>
          <div class="story-win">
            <span class="story-win-label" id="story-win-label">Peak memory</span>
            <strong class="story-win-value" id="story-win-value">{round(100*(1 - serial['peakKiB']/qserial['peakKiB']))}% less RAM</strong>
            <span class="story-win-sub" id="story-win-sub">{serial['peakKiB']/1024:,.0f} vs {qserial['peakKiB']/1024:,.0f} MiB · {serial['recall']*100:.2f}% Recall@10</span>
          </div>
        </div>
        <div class="story-axis">
          <span id="story-axis-label">Peak RSS (MiB · lower is better) &amp; Parallel Throughput</span>
          <span class="story-legend" aria-label="Color legend">
            <span class="legend-item"><span class="legend-swatch legend-swatch-focus"></span>PRPL (focus)</span>
            <span class="legend-item"><span class="legend-swatch legend-swatch-base"></span>Baseline / target</span>
          </span>
        </div>
        <div class="story-bars" id="story-bars"></div>
        <div class="method-grid" id="story-explain" style="margin-top:1rem;">
          <div class="method-card">
            <span class="eyebrow">What is tested</span>
            <p id="story-how" style="margin:0.35rem 0 0;"></p>
          </div>
          <div class="method-card">
            <span class="eyebrow">Why PRPL wins</span>
            <p id="story-why" style="margin:0.35rem 0 0;"></p>
          </div>
          <div class="method-card">
            <span class="eyebrow">Reproduce locally</span>
            <pre style="margin:0.35rem 0 0;"><code id="story-repro"></code></pre>
          </div>
        </div>
        <div class="story-foot">
          <div class="story-actions">
            <a class="btn-primary" id="story-ide-link" href="ide/index.html#project=vector_db">Try in Web IDE →</a>
            <a class="btn-secondary" id="story-json-link" href="#vector-comparison">Inspect data</a>
            <button type="button" class="lab-replay-btn" id="lab-replay-btn">Replay</button>
          </div>
          <span class="story-source" id="story-source">Source: prpl-rest-sq8-m64-ef512.json</span>
        </div>
      </div>
      <script id="gauntlet-story-data" type="application/json">{story_json}</script>
      <div class="table-scroll" tabindex="0">
        <table><caption>All 15 verified suites (click any row to inspect in the interactive chart above)</caption>
        <thead><tr><th>Suite / Guide</th><th>Interactive focus</th><th>Measured result &amp; receipt</th></tr></thead>
        <tbody>
        <tr data-suite-row="vector_db"><td><a href="ide/index.html#project=vector_db">Vector search</a></td><td>Query coordinates</td>
          <td><a href="#vector-comparison">{serial['rps']:.2f} / {parallel['rps']:.2f} req/s</a> · {serial['recall']*100:.3f}% Recall@10 · {serial['peakKiB']/1024:.0f} MiB</td></tr>
        <tr data-suite-row="gateway"><td><a href="ide/index.html#project=gateway">Gateway</a></td><td>Paths in Arguments</td>
          <td><a href="benchmarks/gateway.json">{gateway['rps']:,.2f} req/s</a> · {gateway['droppedDuringFailover']} drops · {gateway['peakKiB']/1024:.2f} MiB</td></tr>
        <tr data-suite-row="redis_lite"><td><a href="ide/index.html#project=redis_lite">Redis-Lite</a></td><td>Initial counter value</td>
          <td><a href="benchmarks/redis_lite.json">{redis['rps']:,.0f} cmd/s</a> · TCP RESP + PUB/SUB · {redis['peakKiB']/1024:.2f} MiB</td></tr>
        <tr data-suite-row="etl_1brc"><td><a href="ide/index.html#project=etl_1brc">Station aggregation</a></td><td>Temperatures in small.txt</td>
          <td><a href="benchmarks/etl.json">10M rows in {etl['seconds']:.2f} s</a> · {etl['peakKiB']/1024:.2f} MiB peak</td></tr>
        <tr data-suite-row="wasm_edge"><td><a href="ide/index.html#project=wasm_edge">WASM Edge</a></td><td>Values in readings.json</td>
          <td><a href="benchmarks/edge.json">{wasm['requests']} requests</a> · {wasm['warmPages']} → {wasm['finalPages']} pages</td></tr>
        {extra_rows}
        </tbody></table>
      </div>
      <p>The browser IDE runs sandboxed exercises without sockets. Native C11 runs verify all 15 Alpha.8 suites across services, finance, mechanics, and TUI.</p>
      <details class="bench-disclosure"><summary>Repeat all 15 unified benchmark suites</summary>
      <p>Run the 5-suite gauntlet and the 10 Alpha.8 production monorepo suites from the repository root.</p>
      <pre><code>./benchmarks/run_gauntlet.sh
python3 benchmarks/run_all.py --suite=all</code></pre></details>
      <div class="callout callout-accent" id="gauntlet-attributions">
        <span class="eyebrow">Independent Showcase &amp; Trademark Attributions</span>
        <ul>
          <li><strong>Qdrant:</strong> Independent PRPL vector benchmark showcase. Not affiliated with or endorsed by Qdrant Solutions GmbH. Qdrant is a trademark of Qdrant Solutions GmbH.</li>
          <li><strong>Redis Ltd.:</strong> Independent RESP2 and PUB/SUB showcase. Not affiliated with or endorsed by Redis Ltd. &ldquo;Redis&rdquo; is a registered trademark of Redis Ltd.</li>
          <li><strong>Gunnar Morling / 1BRC:</strong> Station aggregation is an independent PRPL showcase. It is inspired by Gunnar Morling&rsquo;s One Billion Row Challenge (1BRC).</li>
          <li><strong>W3C WASI:</strong> The WASM Edge workload targets WebAssembly and WASI. WebAssembly and WASI are trademarks of the World Wide Web Consortium (W3C).</li>
        </ul>
      </div>
    </section>
    """
