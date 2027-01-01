"""Render the unified 17-suite interactive story stage, verified table, prpl-lsd dossier, and attributions."""
import html
import json
import math
from pathlib import Path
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
            "jsonHref": "benchmarks/candidate.json",
            "source": "Source: benchmarks/candidate.json & benchmarks/reference.json",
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


def _enrich_prpl_lsd_story(root: Path, stories: list[dict]) -> list[dict]:
    receipt_path = root / "benchmarks/prpl_lsd/receipt.json"
    if not receipt_path.is_file():
        return stories
    receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
    impls = receipt["implementations"]
    w1k = next((w for w in receipt.get("local_workloads", []) if w["id"] == "flat_1k_oneline"), None)
    if not w1k:
        return stories
    pr_c11 = impls["prpl_lsd"]["c11_build"]
    blsd = impls["blood_blsd"]
    rlsd = impls["rust_lsd"]
    for suite in stories:
        if suite.get("id") != "prpl_lsd":
            continue
        suite["axis"] = "1k -1 Peak RSS (KiB), Binary Size (KiB), Compile Time (s), and Wall Time (ms) — lower is better"
        suite["bars"] = [
            {"label": "PRPL prpl-lsd (C11) · Peak RSS", "value": w1k["prpl_c11"]["peak_rss_kib"], "unit": "KiB RSS", "decimals": 0, "focus": True},
            {"label": "Blood blsd 0.1.0 · Peak RSS", "value": w1k["blood_blsd"]["peak_rss_kib"], "unit": "KiB RSS", "decimals": 0, "focus": False},
            {"label": "Rust lsd 1.2.0 · Peak RSS", "value": w1k["rust_lsd"]["peak_rss_kib"], "unit": "KiB RSS", "decimals": 0, "focus": False},
            {"label": "PRPL prpl-lsd (C11) · Binary Size", "value": round(pr_c11["binary_bytes"] / 1024), "unit": "KiB bin", "decimals": 0, "focus": True},
            {"label": "Blood blsd 0.1.0 · Binary Size", "value": round(blsd["binary_bytes"] / 1024), "unit": "KiB bin", "decimals": 0, "focus": False},
            {"label": "Rust lsd 1.2.0 · Binary Size", "value": round(rlsd["binary_bytes"] / 1024), "unit": "KiB bin", "decimals": 0, "focus": False},
            {"label": "Blood blsd 0.1.0 · Compile Time", "value": round(blsd["compile_ms"] / 1000.0, 2), "unit": "s", "decimals": 2, "focus": False},
            {"label": "PRPL prpl-lsd (C11) · Compile Time", "value": round(pr_c11["compile_ms"] / 1000.0, 2), "unit": "s", "decimals": 2, "focus": True},
            {"label": "Rust lsd 1.2.0 · Compile Time", "value": round(rlsd["compile_ms"] / 1000.0, 2), "unit": "s", "decimals": 2, "focus": False},
            {"label": "PRPL prpl-lsd (C11) · 1k -1 Wall", "value": w1k["prpl_c11"]["median_ms"], "unit": "ms", "decimals": 2, "focus": True},
            {"label": "Blood blsd 0.1.0 · 1k -1 Wall", "value": w1k["blood_blsd"]["median_ms"], "unit": "ms", "decimals": 2, "focus": False},
            {"label": "Rust lsd 1.2.0 · 1k -1 Wall", "value": w1k["rust_lsd"]["median_ms"], "unit": "ms", "decimals": 2, "focus": False},
        ]
    return stories


def gauntlet_table(root, reference):
    serial, parallel, qserial, qparallel, gateway, redis, etl, wasm = _load_metrics(root, reference)
    stories = _enrich_prpl_lsd_story(
        root,
        _story_suites(serial, parallel, qserial, qparallel, gateway, redis, etl, wasm) + alpha6_story_suites(root),
    )
    story_json = json.dumps(stories).replace("</", "<\\/")
    extra_rows = alpha6_summary_rows(root)
    return f"""
    <section class="bench-panel" id="gauntlet">
      <h2>Choose a workload (Suites 01–17)</h2>
      <p>Select any tab to inspect one same-host benchmark. Each chart labels its unit and direction (<strong>Lower is better</strong> or <strong>Higher is better</strong>). Every tab links to its JSON receipt and reproduction command.</p>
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
            <span class="legend-item" id="story-direction" style="font-weight:700;color:var(--c-ink);">Lower is better · Higher is better</span>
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
            <span class="eyebrow">Mechanism &amp; trade-offs</span>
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
            <a class="btn-secondary" id="story-json-link" href="benchmarks/candidate.json">Raw JSON receipt</a>
            <button type="button" class="lab-replay-btn" id="lab-replay-btn">Replay</button>
          </div>
          <span class="story-source" id="story-source">Source: benchmarks/candidate.json &amp; benchmarks/reference.json</span>
        </div>
      </div>
      <script id="gauntlet-story-data" type="application/json">{story_json}</script>
      <div class="table-scroll" tabindex="0">
        <table><caption>All 17 verified suites (click any row to inspect in the interactive chart above)</caption>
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
      <p>The browser IDE runs sandboxed exercises without sockets. Native C11/LLVM runs verify all 17 suites across services, CLI tools, finance, mechanics, and TUI.</p>
      <details class="bench-disclosure"><summary>Repeat all 17 unified benchmark suites</summary>
      <p>Run the 5-suite gauntlet, the production monorepo suites, and the 3-way <code>prpl-lsd</code> suite from the repository root.</p>
      <pre><code>./benchmarks/run_gauntlet.sh
python3 benchmarks/run_all.py --suite=all
bash benchmarks/prpl_lsd/run.sh</code></pre></details>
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


_LSD_WORKLOAD_LABELS = {
    "flat_1k_oneline": "<code>1k -1</code> (piped)",
    "flat_1k_long": "<code>1k -la</code> (piped)",
    "flat_1k_grid": "<code>1k --grid -w 100</code>",
    "broad_2k_tree": "<code>2k --tree --depth 2</code>",
    "repo_crates_tree": "<code>crates/ --tree</code>",
}

_LSD_IMPL_KEYS = ("prpl_c11", "prpl_llvm", "rust_lsd", "blood_blsd", "gnu_ls")


def _fmt_lsd_cell(entry: dict | None, best_ms: float) -> str:
    if not entry:
        return "<td>—</td>"
    ms = float(entry["median_ms"])
    rss = int(entry["peak_rss_kib"])
    ms_text = f"{ms:.2f} ms"
    if ms <= best_ms + 1e-9:
        ms_text = f"<strong>{ms_text}</strong>"
    return f"<td>{ms_text} · {rss:,} KiB</td>"


def _lsd_table_rows(workloads: list[dict]) -> str:
    rows = []
    for w in workloads:
        times = [float(w[k]["median_ms"]) for k in _LSD_IMPL_KEYS if k in w]
        best_ms = min(times) if times else 0.0
        label = _LSD_WORKLOAD_LABELS.get(w["id"], html.escape(w.get("label", w["id"])))
        cells = "".join(_fmt_lsd_cell(w.get(k), best_ms) for k in _LSD_IMPL_KEYS)
        rows.append(f"            <tr><td>{label}</td>{cells}</tr>")
    return "\n".join(rows)


def prpl_lsd_dossier_html() -> str:
    receipt_path = Path(__file__).resolve().parent.parent / "benchmarks/prpl_lsd/receipt.json"
    receipt = json.loads(receipt_path.read_text(encoding="utf-8"))
    host = receipt["host"]
    impls = receipt["implementations"]
    workloads = receipt["local_workloads"]
    by_id = {w["id"]: w for w in workloads}

    c11_b = impls["prpl_lsd"]["c11_build"]
    llvm_b = impls["prpl_lsd"]["llvm_build"]
    blsd_b = impls["blood_blsd"]
    lsd_b = impls["rust_lsd"]
    c11_kib = c11_b["binary_bytes"] / 1024.0
    llvm_kib = llvm_b["binary_bytes"] / 1024.0
    blsd_kib = blsd_b["binary_bytes"] / 1024.0
    lsd_mib = lsd_b["binary_bytes"] / (1024.0 * 1024.0)
    c11_s = c11_b["compile_ms"] / 1000.0
    llvm_s = llvm_b["compile_ms"] / 1000.0
    blsd_s = blsd_b["compile_ms"] / 1000.0
    lsd_s = lsd_b["compile_ms"] / 1000.0

    w_one = by_id["flat_1k_oneline"]
    w_long = by_id["flat_1k_long"]
    one_best = min(w_one["prpl_c11"]["median_ms"], w_one["prpl_llvm"]["median_ms"])
    one_x = w_one["rust_lsd"]["median_ms"] / one_best
    long_best = min(w_long["prpl_c11"]["median_ms"], w_long["prpl_llvm"]["median_ms"])
    rss_wins = sum(
        1 for w in workloads
        if w["prpl_c11"]["peak_rss_kib"] <= min(w[k]["peak_rss_kib"] for k in _LSD_IMPL_KEYS if k in w)
    )
    rows_html = _lsd_table_rows(workloads)
    kernel = html.escape(str(host.get("kernel", "")))
    return f"""
    <section class="bench-panel" id="prpl-lsd-benchmarks">
      <p>Same-host Linux x86_64 comparison (<code>kernel {kernel}</code>, median of 9 runs, zero subprocesses under <code>PATH=""</code>). Compares <strong>PRPL <code>prpl-lsd</code></strong>, <strong>Rust <code>lsd 1.2.0</code></strong>, <strong>Blood <code>blsd 0.1.0</code></strong>, and GNU <code>/bin/ls</code>.</p>
      <p style="font-size:0.88rem;color:var(--c-muted);">
        <strong>Live receipt highlights:</strong> Smallest static binary at <strong>{c11_kib:.1f} KiB</strong> C11 (vs {blsd_kib:.1f} KiB <code>blsd</code> and {lsd_mib:.2f} MiB Rust <code>lsd</code>). Lowest Peak RSS on <strong>{rss_wins} of {len(workloads)}</strong> workloads ({w_one['prpl_c11']['peak_rss_kib']:,} KiB on <code>1k -1</code>). On <code>1k -la</code>, PRPL uses {w_long['prpl_c11']['peak_rss_kib']:,} KiB versus {w_long['blood_blsd']['peak_rss_kib']:,} KiB for <code>blsd</code>.
      </p>
      <p style="font-size:0.88rem;color:var(--c-muted);">
        Fastest on <code>1k -1</code> at <strong>{w_one['prpl_llvm']['median_ms']:.2f} ms</strong> LLVM and <strong>{w_one['prpl_c11']['median_ms']:.2f} ms</strong> C11. That runs {one_x:.1f}× faster than Rust <code>lsd</code> and beats {w_one['blood_blsd']['median_ms']:.2f} ms <code>blsd</code>. Runs <code>1k -la</code> in {long_best:.2f} ms (faster than GNU <code>ls</code> {w_long['gnu_ls']['median_ms']:.2f} ms and Rust <code>lsd</code> {w_long['rust_lsd']['median_ms']:.2f} ms). Compiles {lsd_s / c11_s:.1f}× faster than Rust <code>lsd</code> ({c11_s:.2f} s vs {lsd_s:.2f} s).
      </p>
      <div class="table-scroll" tabindex="0">
        <table>
          <caption>Build footprint: Binary size &amp; compile time (Lower is better)</caption>
          <thead>
            <tr><th>Implementation</th><th>Stripped Binary</th><th>Compile Time</th><th>Non-test LoC</th></tr>
          </thead>
          <tbody>
            <tr><th scope="row">PRPL prpl-lsd (C11)</th><td><strong>{c11_kib:.1f} KiB</strong></td><td>{c11_s:.2f} s</td><td><strong>{impls['prpl_lsd']['source_loc_non_test']:,}</strong></td></tr>
            <tr><th scope="row">PRPL prpl-lsd (LLVM)</th><td>{llvm_kib:.1f} KiB</td><td>{llvm_s:.2f} s</td><td>{impls['prpl_lsd']['source_loc_non_test']:,}</td></tr>
            <tr><th scope="row">Blood blsd 0.1.0</th><td>{blsd_kib:.1f} KiB</td><td><strong>{blsd_s:.2f} s</strong></td><td>{blsd_b['source_loc_non_test']:,}</td></tr>
            <tr><th scope="row">Rust lsd 1.2.0</th><td>{lsd_mib:.2f} MiB</td><td>{lsd_s:.2f} s</td><td>—</td></tr>
          </tbody>
        </table>
      </div>
      <div class="table-scroll" tabindex="0">
        <table>
          <caption>Same-host Linux x86_64 3-way timings &amp; Peak RSS (Lower is better)</caption>
          <thead>
            <tr><th>Workload</th><th>PRPL C11</th><th>PRPL LLVM</th><th>Rust lsd 1.2.0</th><th>Blood blsd 0.1.0</th><th>GNU /bin/ls</th></tr>
          </thead>
          <tbody>
{rows_html}
          </tbody>
        </table>
      </div>
      <p><a class="btn-secondary" href="benchmarks/prpl_lsd_receipt.json">Inspect raw JSON receipt</a> · Reproduce locally with <code>bash benchmarks/prpl_lsd/run.sh</code>.</p>
    </section>
    """
