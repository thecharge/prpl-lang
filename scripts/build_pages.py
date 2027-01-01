#!/usr/bin/env python3
"""Build and verify the deterministic static GitHub Pages documentation portal (`site/`)."""

from __future__ import annotations

import argparse
import hashlib
import html
import json
import re
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path

from performance_lab import comparison_charts, vector_charts, span_chart
import ledger_results
import gateway_results
import embedded_results
import lang_bench_results
import demand_results
import distributed_results
import guide_figures
import math_results
import taskfile_results
import workspace_results
from site_alpha6_benchmarks import copy_alpha6_receipts
from design_tokens import brand_css
from site_design_system import build_design_system_html
from site_explore import explore_doc, life_poster
from site_experiments import write_experiments
from site_demos import build_demos_html
from site_opentui_rune import build_opentui_rune_html
from site_pulse import build_pulse_html
from site_showcase import render_intro, render_setup_txt
from gauntlet_lab import gauntlet_table, prpl_lsd_dossier_html
from router_lab import router_table
from vector_evidence import engine_rows, reviewed_comparison
from vector_reports import validate_soak
from site_layout import build_nav_model, page_shell
from site_lessons import hypergraph_explorer, lesson, reference_index
import site_replay
from site_syntax import syntax_page
from site_markdown import extract_md_title, md_to_html
from site_sources import ROOT, public_file, workspace_version


VECTOR_REFERENCE = ROOT / "benchmarks/vector_db/results/dbpedia-100k/scaled"
VECTOR_ALPHA = VECTOR_REFERENCE.with_name("alpha8")


def vector_section() -> str:
    samples = validate_soak(ROOT / "benchmarks/vector_db/results/soak.txt")
    elapsed, searches, writes, updates, backups, retained = samples[-1]
    warm = next(row[-1] for row in samples if row[1] == 10000 and row[2] == row[3])
    lines = (VECTOR_REFERENCE / "progress.txt").read_text().splitlines()
    results = [engine_rows(VECTOR_REFERENCE, name + "-rest-sq8-m64-ef512", "dbpedia-openai-100K-1536-angular")
               for name in ("qdrant", "prpl")]
    reference, candidate = [rows[0]["upload"] for rows in results]
    imports = [float(line.split()[-1]) for line in lines if line.startswith("Total import time:")]
    if [float(line.split()[-1]) for line in lines if line.startswith("Upload time:")] != [reference, candidate]:
        raise ValueError("Vector upload times differ from the runner reports")
    if imports != [rows[0]["uploadAndIndex"] for rows in results]:
        raise ValueError("Vector import times differ from raw reports")
    source = (ROOT / "scripts/pages_assets/vector_db.html").read_text(encoding="utf-8")
    receipt = ROOT / "benchmarks/vector_db/results/lab"
    lab = vector_charts(results, imports, warm, retained, receipt)
    profile = (VECTOR_REFERENCE / "stages.txt").read_text()
    lab += span_chart(profile, "100K · inclusive worker time")
    current = comparison_charts(reviewed_comparison(VECTOR_ALPHA))
    return source.format(current=current, lab=lab, elapsed=elapsed, searches=searches, writes=writes, updates=updates,
                         backups=backups, warm=warm, retained=retained, reference=reference, candidate=candidate,
                         import_reference=imports[0], import_candidate=imports[1],
                         best=max(row["recall"] for row in results[1]))


def _perf_receipts_html() -> str:
    p = ROOT / "benchmarks/lang_bench_360/perf_receipt.json"
    if not p.is_file():
        return ""
    d = json.loads(p.read_text(encoding="utf-8"))
    p2, p3 = d["perf_2"], d["perf_3"]
    return (
        f'<details class="bench-disclosure" id="dossier-perf-receipts" data-cat="systems">'
        f"<summary>19 · Alpha 8.9 Evidence Receipts (PERF-2 W1/W5 &amp; PERF-3 W4 Shared-Table)</summary>"
        f'<section class="bench-panel"><span class="lab-hero-eyebrow">{html.escape(d["compiler_version"])} · {html.escape(d["generated_at"])}</span>'
        f"<h3>Tracked Compile, Footprint &amp; Shared-Table Concurrency Receipts</h3>"
        f'<ul><li><strong>W1 Cold Compile (PERF-2):</strong> {p2["w1_cold_compile_ms"]:.2f} ms (budget &lt; {p2["w1_cold_budget_ms"]:.0f} ms).</li>'
        f'<li><strong>W5 CLI Footprint (PERF-2):</strong> {p2["w5_binary_bytes"]:,} bytes, {p2["w5_peak_rss_kib"]:,} KiB peak RSS, {p2["w5_run_ms"]:.2f} ms run.</li>'
        f'<li><strong>W4 Shared-Table 8T (PERF-3):</strong> {p3["run_ms"]:.2f} ms, {p3["peak_rss_kib"]:,} KiB peak RSS, verified={p3["verified"]}.</li></ul>'
        f'<p><a href="benchmarks/lang_bench_360_perf_receipt.json">Raw PERF-2/PERF-3 JSON receipt</a> · '
        f'<a href="benchmarks/gateway/comparison.json">Refreshed Gateway C11 HTTP receipt</a></p></section></details>\n'
    )


def _gateway_html() -> str:
    return gateway_results.section(ROOT)


def _math_html() -> str:
    return math_results.section(ROOT)


def _gharchive_summary_html() -> str:
    path = ROOT / "benchmarks/jq_1gb/results/gharchive_report.json"
    if not path.is_file():
        return ""
    gh = json.loads(path.read_text(encoding="utf-8"))
    local = gh["prpl_jq_local"]
    jq_row = gh["jq"]
    dist = gh["prpl_jq_distributed_2node"]
    gib = gh["dataset_gib"]
    gb = gh["dataset_bytes"] / 1e9
    query = html.escape(gh["query"])
    return f"""<div class="callout callout-accent">
        <span class="eyebrow">Verified {gib:.2f} GiB Public GH Archive</span>
        <h3>Real {gb:.2f} GB GitHub Event Stream</h3>
        <p>Tested on public <a href="https://www.gharchive.org/">GH Archive</a> NDJSON (<code>{gib:.2f} GiB</code>). Query <code>{query}</code> matched <strong>{local['matches']:,} / {jq_row['matches']:,}</strong> rows identically.</p>
        <ul>
          <li><strong><code>prpl-jq</code> (local):</strong> {local['wall_s']:.2f} s, {local['mb_per_s']:.1f} MB/s, {local['peak_rss_mb']:.2f} MB peak RSS.</li>
          <li><strong><code>jq 1.7</code> (host):</strong> {jq_row['wall_s']:.2f} s, {jq_row['mb_per_s']:.1f} MB/s, {jq_row['peak_rss_mb']:.2f} MB peak RSS.</li>
          <li><strong><code>prpl-jq</code> (2-node TCP, {dist['dataset_mb']/1024:.0f} GiB slice):</strong> {dist['wall_s']:.2f} s, {dist['mb_per_s']:.1f} MB/s, {dist['peak_rss_mb']:.2f} MB RSS.</li>
        </ul>
        <p>Reproduce with <code>benchmarks/jq_1gb/download_public_dataset.sh</code> (<a href="benchmarks/gharchive_report.json">raw JSON</a>).</p>
      </div>"""


def build_benchmarks_html() -> tuple[str, list[tuple[int, str, str]]]:
    hypergraph_dossier = lang_bench_results.hypergraph_csr_section(ROOT)
    hypergraph_details = (
        f"""      <details class="bench-disclosure" id="dossier-hypergraph" data-cat="systems">
        <summary>18 · Packed CSR Source Hypergraph (107K Nodes vs SQLite)</summary>
        {hypergraph_dossier}
      </details>\n"""
        if hypergraph_dossier
        else ""
    )
    dossier_count = 13 if hypergraph_dossier else 12
    body = """\
    <header class="lab-hero">
      <div class="lab-hero-copy">
        <span class="lab-hero-eyebrow"><span class="lab-hero-dot"></span>Verified Benchmarks · Golden-Hash Checked</span>
        <h1>Performance Lab</h1>
        <p class="lab-hero-lead">Explore 17 same-host PRPL workloads, live Packed CSR hypergraph receipts, and 7-language 360° comparisons. Every metric loads live from JSON receipts with exact units, methodology, and reproduction commands.</p>
      </div>
      """ + lang_bench_results.kpi_strip(ROOT) + """
    </header>
    <nav class="lab-links" aria-label="Performance Lab sections">
      <a href="#gauntlet">17 Workloads</a>
      <a href="#language-comparison">360° Languages</a>
      <a href="#dossier-hypergraph">Hypergraph CSR</a>
      <a href="#vector-comparison">Vector 100K</a>
      <a href="#deep-dives">Evidence Workbench</a>
      <a href="benchmarks/lang-bench-360/VISUALIZATIONS/report.html">Full 360° Report ↗</a>
    </nav>
    """ + gauntlet_table(ROOT, VECTOR_ALPHA).strip() + """
    """ + lang_bench_results.section(ROOT) + """
    <section class="bench-panel lab-workbench" id="deep-dives">
      <div class="lb-head">
        <div>
          <h2>Collapsible Evidence Workbench</h2>
          <p>Each collapsed dossier loads on demand to keep this page responsive. Expand any dossier to inspect same-host hardware limits, methodology, OTel spans, and raw JSON receipts—including both where PRPL leads and where competitors lead.</p>
        </div>
        <div class="lab-filter-bar" role="group" aria-label="Filter evidence dossiers">
          <button type="button" class="ds-control lab-filter-btn" data-filter="all" aria-pressed="true">All (""" + str(dossier_count) + """)</button>
          <button type="button" class="ds-control lab-filter-btn" data-filter="web" aria-pressed="false">Vector &amp; Web</button>
          <button type="button" class="ds-control lab-filter-btn" data-filter="streams" aria-pressed="false">Streams &amp; Data</button>
          <button type="button" class="ds-control lab-filter-btn" data-filter="systems" aria-pressed="false">Math, TUI &amp; Systems</button>
        </div>
      </div>
""" + hypergraph_details + _perf_receipts_html() + """      <details class="bench-disclosure" id="dossier-prpl-lsd" data-cat="systems">
        <summary>17 · prpl-lsd 3-Way Benchmarks (PRPL vs Rust lsd 1.2.0 &amp; Blood blsd 0.1.0)</summary>
        """ + prpl_lsd_dossier_html() + """
      </details>
      <details class="bench-disclosure" id="dossier-taskfile" data-cat="systems">
        <summary>00 · Pure-PRPL Taskfile v3 Runner (prpl-task vs go-task v3.42.1)</summary>
        """ + taskfile_results.section(ROOT) + """
      </details>
      <details class="bench-disclosure" id="dossier-vector" data-cat="web">
        <summary>01 · Vector DB 100K (DBpedia SQ8 HNSW vs Qdrant 1.16.0)</summary>
        """ + vector_section() + """
      </details>
      <details class="bench-disclosure" id="dossier-http-ping" data-cat="web">
        <summary>02 · HTTP Ping Live Two-Worker Replay &amp; Latency</summary>
        """ + (ROOT / "scripts/pages_assets/http_ping.html").read_text(encoding="utf-8") + """
      </details>
      <details class="bench-disclosure" id="dossier-router" data-cat="web">
        <summary>03 · Compiled Radix HTTP Router (Static LUT + TLS Cache)</summary>
        """ + router_table(ROOT / "benchmarks/router/routers.json") + """
      </details>
      <details class="bench-disclosure" id="suite-gateway" data-cat="web">
        <summary>04 · Native epoll Gateway API &amp; Failover</summary>
        """ + _gateway_html() + """
      </details>
      <details class="bench-disclosure" id="suite-ledger" data-cat="streams">
        <summary>05 · Generated Payments Ledger (Integrity &amp; Scaling)</summary>
        """ + ledger_results.section(ROOT) + """
      </details>
      <details class="bench-disclosure" id="suite-demand" data-cat="streams">
        <summary>06 · Taxi Demand Forecast (Time-Series &amp; Memory Bounds)</summary>
        """ + demand_results.section(ROOT) + """
      </details>
      <details class="bench-disclosure" id="suite-math" data-cat="systems">
        <summary>07 · Scalar Math &amp; Exact Arithmetic Kernels</summary>
        """ + _math_html() + """
      </details>
      <details class="bench-disclosure" id="suite-terminal" data-cat="systems">
        <summary>08 · Agent Terminal &amp; Design Tokens TUI</summary>
        """ + workspace_results.section(ROOT) + """
      </details>
      <details class="bench-disclosure" id="suite-embedded" data-cat="systems">
        <summary>09 · Embedded MCU Replay &amp; Static Footprint</summary>
        """ + embedded_results.section(ROOT) + """
      </details>
      <details class="bench-disclosure" id="dossier-streams" data-cat="streams">
        <summary>10 · 1 GiB NDJSON OTel Stream, GH Archive, Grep vs Ripgrep &amp; Levenshtein</summary>
        <p id="bench-status" class="otel-meta-header">Loading benchmark_report.json…</p>

    <h2 id="methodology">Workloads and hardware limits</h2>
    <div class="bench-callouts">
      <div class="callout callout-accent">
        <span class="eyebrow">01 · Methodology</span>
        <h3>Same-Host Cgroup &amp; Corpus Limits</h3>
        <p>The streaming JSON suite scans NDJSON inside strict Docker <code>--memory=14m</code> limits. All figures load live from <code>benchmarks/benchmark_report.json</code>.</p>
        <p>The grep suite runs 5 workloads against <code>ripgrep</code> and <code>GNU grep</code>, loaded live from <code>benchmarks/grep_report.json</code>.</p>
      </div>
      """ + _gharchive_summary_html() + """
      <div class="callout callout-loss">
        <span class="eyebrow">Trade-offs &amp; Scope</span>
        <h3>Where Competitors Lead</h3>
        <ul>
          <li><strong>Regex alternation:</strong> <code>ripgrep</code> leads multi-threaded SIMD DFA alternation workloads.</li>
          <li><strong>Query breadth:</strong> <code>jq</code> supports arbitrary nested JSON transforms and a mature ecosystem.</li>
          <li><strong>No PCRE2 backtracking:</strong> <code>prpl-grep</code> omits <code>-P/--pcre2</code> to guarantee linear-time matching.</li>
        </ul>
      </div>
    </div>

    <div id="bench-kpis" class="bench-kpis"></div>

    <h2 id="head-to-head">1. Head-to-Head Peak RSS &amp; Throughput (14 MB Cap)</h2>
    <p>Under a strict 14 MB memory cap, Linux terminates <code>jq -s</code> with OOM (exit 137) while compiled PRPL streams with bounded scoped-arena resets.</p>
    <div class="bench-panel">
      <h3>Peak Resident Memory (RSS) vs. 14.0 MB Hard Cap</h3>
      <div id="chart-rss"></div>
    </div>
    <div class="bench-panel">
      <h3>Sustained Throughput (MB/s)</h3>
      <div id="chart-throughput"></div>
    </div>

    <h2 id="watermark-timeline">2. Scrubbable Memory Watermark Timeline</h2>
    <p>Click Play or drag the slider to watch both PRPL curves and the <code>jq -s</code> OOM spike draw smoothly.</p>
    <div class="bench-panel">
      <div id="chart-timeline"></div>
      <div class="timeline-controls">
        <button id="timeline-play" type="button">Play Timeline</button>
        <button id="timeline-zoom" type="button">Zoom PRPL (0–2.5 MB)</button>
        <input id="timeline-slider" type="range" min="0" max="32" step="0.05" value="32" aria-label="Scrub processed MB timeline">
      </div>
      <div id="timeline-hud" class="timeline-hud"></div>
    </div>

    <h2 id="distributed-otel">3. Distributed OTel Span Waterfall</h2>
    <p>Each pair shows a TCP call and the worker inside it. Choose either row to compare both measurements from <code>benchmarks/benchmark_report.json</code>.</p>
    <div class="bench-panel">
      <div id="otel-meta-header" class="otel-meta-header"></div>
      <div id="chart-topology" data-report='""" + distributed_results.SCAN + """'></div>
      <h3>Recorded calls in time order</h3>
      <div id="otel-waterfall" class="wf-list"></div>
      <div id="otel-detail" class="otel-detail"></div>
    </div>
    <p><a href="benchmarks/benchmark_report.json">Inspect the original scan report</a> or
    <a href="guides/distributed-stages.html#stage-replay">follow a smaller call line by line</a>.</p>

    <h2 id="prpl-grep-vs-ripgrep">4. prpl-grep vs. ripgrep (SIMD + Linear NFA)</h2>
    <p><code>prpl-grep</code> uses SIMD prefiltering and a linear-time Thompson NFA. Data loads live from <code>benchmarks/grep_report.json</code>.</p>
    <div id="grep-kpis" class="bench-kpis"></div>
    <div class="bench-panel">
      <h3>Throughput &amp; Peak RSS: W1 Literal, W2 -i Fold &amp; W3 Regex Alternation</h3>
      <div id="chart-grep-speed"></div>
    </div>
    <div class="bench-panel">
      <h3>Static Binary Size Comparison</h3>
      <div id="chart-grep-size"></div>
    </div>
    <div class="bench-panel">
      <h3>Sampled Grep Worker Calls</h3>
      <p>Compare sampled calls with worker times in the <a href="benchmarks/grep_report.json">grep report</a>.</p>
      <div id="grep-otel-meta" class="otel-meta-header" data-report='""" + distributed_results.GREP + """'></div>
      <div id="grep-otel-waterfall" class="wf-list"></div>
      <div id="grep-otel-detail" class="otel-detail"></div>
    </div>
    <p><a class="btn-primary" href="ide/index.html#example=prpl_grep">Run prpl-grep Live in Browser IDE →</a></p>

    <h2 id="levenshtein-race">5. Levenshtein Distance: Pure PRPL vs. C, Go, Rust, Zig, Node.js &amp; Python</h2>
    <p>All implementations verify the exact golden checksum and measure both execution latency and Peak RSS live from <code>benchmarks/levenshtein_report.json</code>.</p>

    <div id="lev-kpis" class="bench-kpis"></div>

    <div class="bench-panel">
      <h3>Interactive Bouncing-Balls Race (True Proportional Speed)</h3>
      <p id="lev-meta-line">Loading verified results from <code>benchmarks/levenshtein_report.json</code>...</p>
      <div class="timeline-controls" id="lev-controls" style="margin-bottom:10px;flex-wrap:wrap;">
        <button id="lev-play" type="button">Play</button>
        <button id="lev-restart" type="button">Restart</button>
        <button id="lev-mode" type="button">Mode: Bounce</button>
        <button class="lev-filter active" data-lev-filter="all" type="button">All 14</button>
        <button class="lev-filter" data-lev-filter="1t" type="button">Single-Core (1T)</button>
        <button class="lev-filter" data-lev-filter="prpl" type="button">PRPL Engines &amp; Cluster (8)</button>
        <span id="lev-clock" style="margin-left:auto;font-family:var(--font-mono);font-size:12px;color:var(--c-accent);">0.00 s</span>
      </div>
      <div style="width:100%;height:520px;background:#242424;border:1px solid #3d3d3d;border-radius:10px;overflow:hidden;">
        <canvas id="lev-race-canvas" style="display:block;width:100%;height:100%;"></canvas>
      </div>
    </div>

    <div class="bench-panel">
      <h3>Verified Measurements (Loaded Live from JSON)</h3>
      <div id="lev-table-wrap" style="overflow-x:auto;"></div>
      <pre style="margin-top:12px;"><code># Build &amp; test pure PRPL examples directly from main
prpl test examples/levenshtein/main.prpl
prpl test examples/levenshtein_myers/main.prpl

# Compile with Tree, Slab, or Heap memory engine (LLVM AVX-512)
prpl build --backend llvm --simd avx512 --mem-engine tree examples/levenshtein_myers/main.prpl -o ./lev_tree
prpl build --backend llvm --simd avx512 --mem-engine slab examples/levenshtein_myers/main.prpl -o ./lev_slab
prpl build --backend llvm --simd avx512 --mem-engine heap examples/levenshtein_myers/main.prpl -o ./lev_heap</code></pre>
    </div>

    <div class="hero-actions">
      <a class="btn-primary" href="ide/index.html#example=levenshtein">Run Levenshtein (WF + Myers64) Live in Browser IDE →</a>
      <a class="btn-secondary" href="https://github.com/thecharge/prpl-lang/tree/main/examples/levenshtein_myers" target="_blank" rel="noopener">View Pure PRPL Source on GitHub →</a>
    </div>
      </details>
    </section>
    """
    toc = [
        (2, "17 Interactive Workloads", "gauntlet"),
        (2, "7-Language 360° Comparison", "language-comparison"),
        (2, "Collapsible Evidence Workbench", "deep-dives"),
    ]
    return body, toc


def build_site(out_dir: Path) -> None:
    if out_dir.exists():
        raise FileExistsError(out_dir)
    (out_dir / "assets").mkdir(parents=True, exist_ok=True)
    (out_dir / ".nojekyll").write_text("", encoding="utf-8")
    (out_dir / "assets" / "site.css").write_text(
        brand_css(ROOT)
        + (ROOT / "scripts/pages_assets/site.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/lessons.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/replay.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/vector_db.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/http_ping.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/experiments.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/benchmarks-lab.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/ledger.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/demand.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/math.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/terminal.css").read_text(encoding="utf-8")
        + (ROOT / "scripts/pages_assets/explore.css").read_text(encoding="utf-8"),
        encoding="utf-8",
    )

    # Copy external strict-CSP JS modules & Mermaid
    assets_src = ROOT / "scripts" / "pages_assets"
    for js_name in (
        "hypergraph.js", "site.js", "explore.js", "design_system.js", "pulse_wasm.js", "opentui_rune_wasm.js", "demos_wasm.js", "lessons.js", "lessons.json", "replay.js", "benchmarks.js", "benchmarks-motion.js", "vector_db.js", "http_ping.js", "benchmark-chart.js",
        "benchmark-summary.js", "benchmark-trace.js", "benchmark-grep.js", "benchmark-levenshtein.js",
    ):
        shutil.copy2(assets_src / js_name, out_dir / "assets" / js_name)
    mermaid_src = ROOT / "web" / "vendor" / "mermaid.min.js"
    if mermaid_src.is_file():
        shutil.copy2(mermaid_src, out_dir / "assets" / "mermaid.min.js")
    docs_assets = ROOT / "docs" / "assets"
    if docs_assets.is_dir():
        shutil.copytree(docs_assets, out_dir / "assets", dirs_exist_ok=True)

    groups, sections = build_nav_model()
    write_landing_pages(out_dir, groups, sections)
    write_experiments(out_dir, groups, sections)
    write_benchmark_page(out_dir, groups, sections)
    write_docs(out_dir, groups, sections)
    _ensure_scrollable_focusable(out_dir)
    write_search_index(out_dir, sections)
    copy_ide(out_dir)
    write_host_files(out_dir)
    # Keep inbound bookmarks working without adding the old address to search or the sitemap.
    (out_dir / "guides/language-comparison.html").write_text(
        '<!doctype html><html lang="en"><head><meta charset="utf-8">\n'
        '<meta name="robots" content="noindex"><meta http-equiv="refresh" content="0;url=typed-csv.html">\n'
        '<title>Validate a CSV field</title></head><body>\n'
        '<a href="typed-csv.html">Validate a CSV field</a></body></html>\n',
        encoding="utf-8",
    )


_MD_IMG_BLOCK_RE = re.compile(r'<p>!<a href="([^"]+\.(?:webp|png|jpe?g|svg))">([^<]+)</a></p>')
_MD_IMG_INLINE_RE = re.compile(r'!<a href="([^"]+\.(?:webp|png|jpe?g|svg))">([^<]+)</a>')
PLATFORM_TOC: list[tuple[int, str, str]] = [
    (2, "Diátaxis Documentation Index", "diataxis-index-heading"),
    (2, "Design System & Cross-Platform UI", "design-system-heading"),
    (3, "Design System", "design-system"), (3, "Terminal UI (TUI)", "tui"),
    (3, "Desktop", "desktop"), (3, "Mobile & Android", "mobile-android"),
    (3, "TV (10-Foot)", "tv"), (3, "Web & WebAssembly", "web-wasm"),
    (2, "Embedded & FPGA Hardware", "hardware-tracks-heading"),
    (3, "Embedded & Microcontrollers", "embedded-mcus"), (3, "FPGA & Hardware (HDL)", "fpga-hdl"),
]


def _render_md_images(body: str) -> str:
    s = "width:100%;height:auto;border-radius:8px;display:block;"
    body = _MD_IMG_BLOCK_RE.sub(rf'<figure class="guide-figure"><img src="\1" alt="\2" loading="lazy" style="{s}"><figcaption>\2</figcaption></figure>', body)
    return _MD_IMG_INLINE_RE.sub(rf'<img src="\1" alt="\2" loading="lazy" style="{s}">', body)


def _platform_hub_html(prefix: str) -> str:
    return (ROOT / "scripts/pages_assets/diataxis_platforms.html").read_text(encoding="utf-8").format(prefix=prefix)


def _home_showcase_html() -> str:
    return (ROOT / "scripts/pages_assets/home_showcase.html").read_text(encoding="utf-8").format(life_poster=life_poster())


def write_landing_pages(out_dir: Path, groups, sections) -> None:

    home_body = f"""\
{render_intro()}
    <nav class="lab-links" aria-label="Language tools">
      <a href="#diataxis-index">Diátaxis index</a>
      <a href="#design-system-and-platforms">Design System &amp; UI</a>
      <a href="#embedded-and-fpga">Embedded &amp; FPGA</a>
      <a href="benchmarks.html#language-comparison">360° language benchmarks</a>
      <a href="guides/incremental-native-builds.html#hypergraph">Explore the hypergraph</a>
    </nav>
    {_platform_hub_html("")}
    {_home_showcase_html()}

    <div class="section-head">
      <h2>Resources</h2>
    </div>
    <div class="cards">
      <a class="card" href="guides/types-and-conversions.html">
        <span class="eyebrow">Types &amp; Units</span>
        <h3>Types, Conversions &amp; Validation</h3>
        <p>Fixed-width ints (<code>i8</code>–<code>i256</code>), exact <code>Decimal</code>, <code>std/time</code>, <code>std/iso</code>, <code>std/encoding</code>, <code>std/crypto</code>, and checked physical units.</p>
      </a>
      <a class="card" href="PRPL-Syntax.html">
        <span class="eyebrow">Reference</span>
        <h3>Language Reference</h3>
        <p>Complete grammar: reserved keywords, all operators (including unary), types, error handling, decorators, and tests.</p>
      </a>
      <a class="card" href="language/index.html">
        <span class="eyebrow">Book</span>
        <h3>16-Chapter Language Book</h3>
        <p>Step-by-step guide from hello world to GPU kernels, bare-metal MCUs, distributed stages, bounded arenas, and HTTP APIs.</p>
      </a>
      <a class="card" href="examples/README.html#lab">
        <span class="card-kicker">Examples</span>
        <h3>Interactive lab</h3>
        <p>Compare two views of a thermostat, run PRPL Pulse or edit the WebAssembly experiments.</p>
      </a>
      <a class="card" href="benchmarks.html">
        <span class="eyebrow">Performance Lab</span>
        <h3>17 interactive benchmarks</h3>
        <p>Compare workloads with Qdrant, Bun, VictoriaMetrics, PostgreSQL, Rust lsd, Blood blsd, and 7-language 360° runs. Inspect each JSON receipt.</p>
      </a>
    </div>"""
    (out_dir / "index.html").write_text(
        page_shell("Home", home_body, "", "index.html", "", groups, sections, PLATFORM_TOC),
        encoding="utf-8",
    )

    docs_hub_body = """
    <h1>Guides by task</h1>
    <p>Explore PRPL's core strengths and task-focused guides. For a first run, start with the
    <a href="README.html">installation and greeting lesson</a>.</p>
""" + _platform_hub_html("") + """

    <h2 id="core-strengths">Core strengths</h2>
    <div class="cards">
      <a class="card" href="language/13-gpu-kernels.html">
        <span class="eyebrow">GPU Compute · Chapter 13</span>
        <h3>GPU Kernels (CUDA, ROCm, SPIR-V, WGSL)</h3>
        <p>Write <code>@gpu</code> kernels once and compile to PTX, ROCm, SPIR-V, or WGSL without rewriting code.</p>
      </a>
      <a class="card" href="language/14-embedded-mcus.html">
        <span class="eyebrow">Bare-Metal · Chapter 14</span>
        <h3>Embedded MCUs &amp; Static Arenas</h3>
        <p>Target STM32, ESP32-C3/C6/C61, RP2040, and CH32V003 in 2 KiB RAM with zero GC.</p>
      </a>
      <a class="card" href="language/15-distributed-stages.html">
        <span class="eyebrow">Distributed · Chapter 15</span>
        <h3>Multi-Node <code>@stage</code> &amp; <code>@checkpoint</code></h3>
        <p>Scale from <code>cap</code> parallel loops to multi-node TCP workers with resumable checkpoints.</p>
      </a>
      <a class="card" href="language/11-proofs-and-targets.html">
        <span class="eyebrow">Formal Safety · Chapter 11</span>
        <h3>Z3 Formal Proofs &amp; SI Physical Units</h3>
        <p>Prove numeric invariants at compile time and prevent unit mismatch bugs before code runs.</p>
      </a>
      <a class="card" href="guides/memory-and-cluster.html">
        <span class="eyebrow">Zero-GC RAM · Guide</span>
        <h3>Bounded Memory Arenas &amp; MVCC Board</h3>
        <p>Enforce hard <code>mem.limit</code> budgets with tree, slab, or heap engines and lock-free state sharing.</p>
      </a>
      <a class="card" href="language/16-native-algorithms.html">
        <span class="eyebrow">Native Speed · Chapter 16</span>
        <h3>Built-In <code>std/sort</code> &amp; <code>std/search</code></h3>
        <p>Use parallel MSD+LSD radix sort, Eytzinger layouts, and static B-trees compiled to native C11.</p>
      </a>
    </div>

    <h2 id="getting-started">Build a tool</h2>
    <div class="cards">
      <a class="card" href="guides/taskfile-runner.html">
        <h3>Taskfile v3 Runner</h3><p>Run parallel tasks, check cached outputs and trace a release with <code>prpl-task</code>.</p>
      </a>
      <a class="card" href="guides/http-services.html">
        <h3>Web</h3><p>Send a request from a browser form. Validate its fields and inspect the server response.</p>
      </a>
      <a class="card" href="guides/typed-csv.html">
        <h3>Read a CSV file</h3><p>Turn fields into a typed record. Locate a bad value and correct it.</p>
      </a>
      <a class="card" href="guides/ffi-and-interop.html">
        <h3>Share an array (FFI)</h3><p>Pass data between PRPL and a C or host application with checked buffer lifetimes.</p>
      </a>
    </div>
    <h2 id="guides-and-reference">Run and inspect a program</h2>
    <div class="cards">
      <a class="card" href="guides/observability-otel.html">
        <h3>Trace a request (OTel)</h3><p>Inspect linked OpenTelemetry spans across local runs and distributed workers.</p>
      </a>
      <a class="card" href="guides/editors-and-lsp.html">
        <h3>Set up an editor (LSP)</h3><p>Connect VS Code, Neovim, or Zed to the built-in language server.</p>
      </a>
      <a class="card" href="guides/targets-and-os.html">
        <h3>Desktop, Server &amp; WASM</h3><p>Cross-compile native Linux, macOS, Windows, and browser WebAssembly targets.</p>
      </a>
    </div>
    <p><a href="ide/#project=starter">Open the starter in the editor</a>.
    In <code>main.prpl</code>, click inside <code>greet</code> and press <kbd>F12</kbd>.
    The editor opens <code>greeting.prpl</code> at the function that builds your message.</p>
""" + lesson("starter", "Run your first program") + """
    <details class="ref-collapse">
      <summary><strong>Quick Reference Index: Syntax, Types &amp; All Built-in Functions</strong></summary>
""" + reference_index() + """
    </details>"""
    docs_hub_toc = [
        (2, "Core strengths", "core-strengths"),
        (2, "Build a tool", "getting-started"),
        (2, "Run and inspect a program", "guides-and-reference"),
        (2, "Run your first program", "starter-heading"),
    ]
    (out_dir / "docs.html").write_text(
        page_shell("Guides by task", docs_hub_body, "", "docs.html", "", groups, sections, docs_hub_toc, ["assets/lessons.js"]),
        encoding="utf-8",
    )


def write_project_archive(out_dir: Path, name: str) -> None:
    workspace = ROOT / "examples" / name
    with zipfile.ZipFile(out_dir / "benchmarks" / f"{name}.zip", "w") as archive:
        for path in sorted(workspace.rglob("*")):
            monitor = name == "gateway" and path in (workspace/"watch.py", workspace/"prpl_http_observer.h")
            if public_file(path) and (monitor or path.suffix in {".prpl", ".dict", ".toml", ".md"} or path == workspace / "config.json"):
                entry = zipfile.ZipInfo(path.relative_to(workspace).as_posix())
                entry.create_system = 3
                entry.external_attr = 0o100644 << 16
                archive.writestr(entry, path.read_bytes())


def write_benchmark_page(out_dir: Path, groups, sections) -> None:
    # 2. Interactive Benchmarks & OTel Explorer (`site/benchmarks.html`)
    (out_dir / "benchmarks").mkdir(parents=True, exist_ok=True)
    for name in ("vector_db", "gateway"):
        write_project_archive(out_dir, name)
    vector = ROOT / "benchmarks/vector_db"
    shutil.copy2(vector / "media/hnsw.mp4", out_dir / "benchmarks/hnsw.mp4")
    for name in ("traversal.jsonl", "scaling.txt", "soak.txt", "indexed.txt"):
        shutil.copy2(vector / "results" / name, out_dir / "benchmarks" / name)
    for name in ("prefix.txt", "native.txt", "vm.txt", "lock-wall.txt"):
        shutil.copy2(vector / "results/lab" / name, out_dir / "benchmarks" / name)
    shutil.copy2(ROOT / "benchmarks/router/routers.json", out_dir / "benchmarks/routers.json")
    for suite, name in (
        ("gateway", "gateway.json"),
        ("redis_lite", "redis_lite.json"),
        ("etl_1brc", "etl.json"),
        ("wasm_edge", "edge.json"),
    ):
        shutil.copy2(ROOT / "benchmarks" / suite / name, out_dir / "benchmarks" / name)
    reference = VECTOR_REFERENCE
    for engine, rows in reviewed_comparison(VECTOR_ALPHA).items():
        shutil.copy2(VECTOR_ALPHA / (rows[0]["name"] + ".json"),
                     out_dir / "benchmarks" / f"alpha8-{engine.lower()}.json")
    shutil.copy2(reference / "stages.txt", out_dir / "benchmarks/stages.txt")
    shutil.copy2(reference / "progress.txt", out_dir / "benchmarks/progress.txt")
    shutil.copy2(reference / "qdrant-rest-sq8-m64-ef512.json", out_dir / "benchmarks/reference.json")
    shutil.copy2(reference / "prpl-rest-sq8-m64-ef512.json", out_dir / "benchmarks/candidate.json")
    ping = ROOT / "benchmarks/http_ping"
    hashes = json.loads((ping / "media/media.json").read_text(encoding="utf-8"))
    report = ping / "report.json"
    if report.resolve() != report or not report.is_file():
        raise ValueError("Missing HTTP benchmark report")
    if hashlib.sha256(report.read_bytes()).hexdigest() != hashes[report.name]:
        raise ValueError("Stale HTTP report hash. See benchmarks/http_ping/REVIEW.md")
    shutil.copy2(report, out_dir / "benchmarks/http_ping.json")
    distributed_results.publish(out_dir / "benchmarks")
    for src_rel, dst_name in (
        ("benchmarks/jq_1gb/results/gharchive_report.json", "gharchive_report.json"),
        ("benchmarks/levenshtein/levenshtein_report.json", "levenshtein_report.json"),
        ("benchmarks/hypergraph_csr_receipt.json", "hypergraph_csr_receipt.json"),
        ("benchmarks/lang_bench_360/perf_receipt.json", "lang_bench_360_perf_receipt.json"),
    ):
        src_p = ROOT / src_rel
        if src_p.is_file():
            shutil.copy2(src_p, out_dir / "benchmarks" / dst_name)
    copy_alpha6_receipts(ROOT, out_dir)
    ledger_results.copy_results(ROOT, out_dir)
    demand_results.copy_results(ROOT, out_dir)
    math_results.copy_results(ROOT, out_dir)
    workspace_results.copy_results(ROOT, out_dir)
    gateway_results.copy_results(ROOT, out_dir)
    embedded_results.copy_results(ROOT, out_dir)
    taskfile_results.copy_results(ROOT, out_dir)
    lang_bench_results.copy_results(ROOT, out_dir)
    bench_body, bench_toc = build_benchmarks_html()
    (out_dir / "benchmarks.html").write_text(
        page_shell("Performance lab & OTel Explorer", bench_body, "", "benchmarks.html", "Benchmarks", groups, sections, bench_toc, extra_scripts=["assets/benchmarks.js", "assets/benchmarks-motion.js", "assets/http_ping.js", "assets/vector_db.js"]),
        encoding="utf-8",
    )
    ds_body, ds_toc = build_design_system_html(ROOT)
    ds_body = ds_body + "\n" + _platform_hub_html("")
    ds_toc = ds_toc + PLATFORM_TOC
    (out_dir / "design-system.html").write_text(
        page_shell("PRPL design system and terminal controls", ds_body, "", "design-system.html", "Design System", groups, sections, ds_toc, extra_scripts=["assets/design_system.js"]),
        encoding="utf-8",
    )
    pulse_body, pulse_toc = build_pulse_html(ROOT)
    (out_dir / "pulse.html").write_text(
        page_shell("PRPL Pulse — Live Monitor & Benchmark Lab", pulse_body, "", "pulse.html", "Pulse", groups, sections, pulse_toc, extra_scripts=["assets/pulse_wasm.js"]),
        encoding="utf-8",
    )
    otui_body, otui_toc = build_opentui_rune_html(ROOT)
    (out_dir / "opentui-rune.html").write_text(
        page_shell("OpenTUI + Rune Pure-PRPL Adapter", otui_body, "", "opentui-rune.html", "OpenTUI + Rune", groups, sections, otui_toc, extra_scripts=["assets/opentui_rune_wasm.js"]),
        encoding="utf-8",
    )
    demos_body, demos_toc = build_demos_html(ROOT)
    (out_dir / "demos.html").write_text(
        page_shell("PRPL Interactive Demos & Playable Animations", demos_body, "", "demos.html", "Interactive Demos", groups, sections, demos_toc, extra_scripts=["assets/demos_wasm.js"]),
        encoding="utf-8",
    )


def _copy_docs_assets(out_dir: Path) -> None:
    sample = ROOT / "docs/data/people.csv"
    if not public_file(sample):
        raise ValueError("Missing tracked README sample data")
    (out_dir / "data").mkdir(exist_ok=True)
    shutil.copy2(sample, out_dir / "data/people.csv")


def _write_root_docs(out_dir: Path, groups, sections) -> None:
    for src_md, out_rel, page_title, crumb in (
        (ROOT / "README.md", "README.html", "Quick Start & Install", "Getting Started"),
        (ROOT / "docs" / "PRPL-Syntax.md", "PRPL-Syntax.html", "Syntax Reference", "Reference"),
        (ROOT / "docs" / "DESIGN.md", "DESIGN.html", "Human–Agent Co-Design", "Reference"),
    ):
        if not src_md.is_file():
            continue
        scripts = []
        if out_rel == "README.html":
            body, toc = md_to_html(src_md.read_text(encoding="utf-8"), "ide/index.html", source=str(src_md))
            body += lesson("starter", "Run the starter") + lesson("csv", "Try typed CSV")
            scripts.append("assets/lessons.js")
        elif out_rel == "PRPL-Syntax.html":
            body, toc = syntax_page(src_md)
        else:
            body, toc = md_to_html(src_md.read_text(encoding="utf-8"), "ide/index.html", source=str(src_md))
        (out_dir / out_rel).write_text(
            page_shell(page_title, body, "", out_rel, crumb, groups, sections, toc, scripts),
            encoding="utf-8",
        )


def _write_section_page(
    md_file: Path, dst_dir: Path, section_name: str, section_label: str, groups, sections
) -> None:
    is_book = section_name == "language" and md_file.stem == "book"
    body, toc = md_to_html(
        md_file.read_text(encoding="utf-8"),
        "../ide/index.html",
        md_rel_dir=section_name,
        include_h1_in_toc=is_book,
        source=str(md_file),
    )
    body = _render_md_images(body)
    title = extract_md_title(md_file)
    rel = f"{section_name}/{md_file.stem}.html"
    if section_name == "std" and rel not in sections:
        sections[rel] = "Reference"
        shutil.copy2(md_file, dst_dir / md_file.name)
    scripts = []
    if guide_figures.is_fresh(rel, body):
        body = guide_figures.render(rel, body)
    body = explore_doc(rel, body)
    if rel == "language/index.html":
        body = body + "\n" + _platform_hub_html("../")
        toc = toc + PLATFORM_TOC
    if site_replay.has_fresh_replay(rel, body):
        body = site_replay.insert(rel, body, scripts)
    if rel == "guides/incremental-native-builds.html":
        body += hypergraph_explorer()
        scripts.append("assets/hypergraph.js")
    if rel == "guides/typed-csv.html":
        body += lesson("csv", "Edit the CSV row")
        scripts.append("assets/lessons.js")
    (dst_dir / f"{md_file.stem}.html").write_text(
        page_shell(title, body, "../", rel, section_label, groups, sections, toc, scripts),
        encoding="utf-8",
    )


def _copy_example_files(out_dir: Path) -> None:
    examples_root = ROOT / "examples"
    for ex_file in sorted(examples_root.rglob("*")):
        if not ex_file.is_file() or ex_file.is_symlink():
            continue
        rel = ex_file.relative_to(examples_root)
        if any(part in {"target", ".prpl", "__pycache__", ".git"} for part in rel.parts):
            continue
        if len(rel.parts) == 1 and ex_file.suffix == ".md":
            continue
        if public_file(ex_file):
            dst = out_dir / "examples" / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ex_file, dst)


def write_docs(out_dir: Path, groups, sections) -> None:
    # 3. Root README.md & PRPL-Syntax.md
    _write_root_docs(out_dir, groups, sections)

    # 4. Multi-page sections: language/, internals/, guides/, guidelines/, dev/, examples/, std/ (when present)
    section_specs = [
        (ROOT / "docs" / "language", "language", "PRPL Language Book"),
        (ROOT / "docs" / "internals", "internals", "Compiler Internals"),
        (ROOT / "docs" / "guides", "guides", "Capability Guides"),
        (ROOT / "docs" / "guidelines", "guidelines", "Engineering Standards"),
        (ROOT / "docs" / "dev", "dev", "Local Development"),
        (ROOT / "examples", "examples", "Runnable Examples"),
        (ROOT / "docs" / "std", "std", "Standard Library"),
    ]
    for src_dir, section_name, section_label in section_specs:
        if not src_dir.is_dir():
            continue
        dst_dir = out_dir / section_name
        dst_dir.mkdir(parents=True, exist_ok=True)
        for md_file in sorted(src_dir.glob("*.md")):
            if public_file(md_file):
                _write_section_page(md_file, dst_dir, section_name, section_label, groups, sections)

    _copy_docs_assets(out_dir)
    _copy_example_files(out_dir)


def _copy_reference_assets(out_dir: Path) -> None:
    skills_root = ROOT / "docs/skills"
    if skills_root.is_dir():
        for skill_asset in sorted(skills_root.rglob("*")):
            if skill_asset.is_file() and public_file(skill_asset):
                destination = out_dir / skill_asset.relative_to(ROOT / "docs")
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(skill_asset, destination)
    if (ROOT / "LICENSE").is_file():
        shutil.copy2(ROOT / "LICENSE", out_dir / "LICENSE")
    shutil.copy2(ROOT / "crates/prpl-stdlib/src/iso/UNICODE-LICENSE", out_dir / "UNICODE-LICENSE")
    for llm_file in ("llms.txt", "llms-full.txt"):
        src_llm = ROOT / "docs" / llm_file
        if src_llm.is_file():
            shutil.copy2(src_llm, out_dir / llm_file)
    (out_dir / "setup.txt").write_text(render_setup_txt(), encoding="utf-8")
    if (ROOT / "tests" / "grammar" / "prpl.gbnf").is_file():
        shutil.copy2(ROOT / "tests" / "grammar" / "prpl.gbnf", out_dir / "prpl.gbnf")
    (out_dir / "docs").mkdir(parents=True, exist_ok=True)
    shutil.copy2(ROOT / "docs" / "kb.json", out_dir / "docs" / "kb.json")
    if (ROOT / "docs" / "DESIGN.md").is_file():
        shutil.copy2(ROOT / "docs" / "DESIGN.md", out_dir / "docs" / "DESIGN.md")
        shutil.copy2(ROOT / "docs" / "DESIGN.md", out_dir / "DESIGN.md")
    (out_dir / "guides").mkdir(parents=True, exist_ok=True)
    for guide_md in sorted((ROOT / "docs" / "guides").glob("*.md")):
        if public_file(guide_md):
            shutil.copy2(guide_md, out_dir / "guides" / guide_md.name)
    schemas_dir = ROOT / "site" / "schemas"
    if schemas_dir.is_dir():
        (out_dir / "schemas").mkdir(parents=True, exist_ok=True)
        for sf in sorted(schemas_dir.glob("*.json")):
            shutil.copy2(sf, out_dir / "schemas" / sf.name)


def _ensure_scrollable_focusable(out_dir: Path) -> None:
    """Ensure every rendered <pre> block is keyboard-focusable for horizontal scrolling."""
    pre_re = re.compile(r"<pre(?![^>]*\btabindex=)(?=[\s>])")
    for html_page in sorted(out_dir.rglob("*.html")):
        if "ide" in html_page.parts or "vendor" in html_page.parts:
            continue
        text = html_page.read_text(encoding="utf-8")
        updated = pre_re.sub('<pre tabindex="0"', text)
        if updated != text:
            html_page.write_text(updated, encoding="utf-8")


def write_search_index(out_dir: Path, sections: dict[str, str]) -> None:
    # 5. Copy canonical docs/kb.json, LICENSE, llms.txt, llms-full.txt, and emit complete site-wide search index
    _copy_reference_assets(out_dir)
    search_index = []
    tag_re = re.compile(r"<[^>]+>")
    for html_page in sorted(out_dir.rglob("*.html")):
        if "ide" in html_page.parts or "vendor" in html_page.parts:
            continue
        rel_href = html_page.relative_to(out_dir).as_posix()
        if rel_href not in sections:
            continue
        raw_html = html_page.read_text(encoding="utf-8")
        tm = re.search(r"<title>([^<]+)</title>", raw_html)
        ptitle = html.unescape(tm.group(1)).replace(" — PRPL Docs", "") if tm else rel_href
        main_m = re.search(r"<main[^>]*>(.*?)</main>", raw_html, re.S)
        body_part = main_m.group(1) if main_m else raw_html
        body_part = re.sub(r'<div class="breadcrumbs">.*?</div>', "", body_part, flags=re.S)
        body_part = re.sub(r"<footer[^>]*>.*?</footer>", "", body_part, flags=re.S)
        snippet = tag_re.sub(" ", body_part)
        snippet = re.sub(r"\s+", " ", html.unescape(snippet)).strip()[:24000]
        search_index.append({"title": ptitle, "href": rel_href, "section": sections[rel_href], "text": snippet})
    (out_dir / "assets" / "search_index.json").write_text(
        json.dumps(search_index, indent=2) + "\n", encoding="utf-8"
    )


def copy_ide(out_dir: Path) -> None:
    ide_dst = out_dir / "ide"
    ide_dst.mkdir(parents=True, exist_ok=True)
    for fname in (
        "index.html", "app.js", "share.js", "commands.js", "docs-view.js",
        "layout.js", "telemetry.js", "theme.js", "monaco-lsp.js", "messages.js",
        "prpl-lang.js", "wasm-bridge.js", "prpl-worker.js", "style.css",
        "projects.json", "docs_data.json", "runtime-config.json",
    ):
        src_f = ROOT / "web" / fname
        if public_file(src_f):
            shutil.copy2(src_f, ide_dst / fname)
    for tour_f in ("tour.js",):
        cand = ROOT / "site/ide" / tour_f
        if cand.is_file():
            shutil.copy2(cand, ide_dst / tour_f)
    for dname in ("pkg", "vendor"):
        src_d = ROOT / "web" / dname
        for path in sorted(src_d.rglob("*")):
            if public_file(path):
                dst = ide_dst / dname / path.relative_to(src_d)
                dst.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(path, dst)


def write_host_files(out_dir: Path) -> None:
    # 7. Custom domain & static-host config for https://prpl.sndv.xyz
    #    (supports both Cloudflare Pages via _headers and GitHub Pages via CNAME)
    (out_dir / "CNAME").write_text("prpl.sndv.xyz\n", encoding="utf-8")
    (out_dir / "_headers").write_text(
        "/*\n"
        "  X-Content-Type-Options: nosniff\n"
        "  X-Frame-Options: DENY\n"
        "  Referrer-Policy: strict-origin-when-cross-origin\n"
        "  Permissions-Policy: camera=(), microphone=(), geolocation=()\n"
        "/ide/pkg/*.wasm\n"
        "  Content-Type: application/wasm\n"
        "  Cache-Control: public, max-age=31536000, immutable\n"
        "/assets/*\n"
        "  Cache-Control: public, max-age=3600\n",
        encoding="utf-8",
    )
    (out_dir / "robots.txt").write_text(
        "User-agent: *\nAllow: /\nSitemap: https://prpl.sndv.xyz/sitemap.xml\n",
        encoding="utf-8",
    )
    sitemap_urls = []
    for html_page in sorted(out_dir.rglob("*.html")):
        if "vendor" in html_page.parts:
            continue
        rel_p = html_page.relative_to(out_dir).as_posix()
        sitemap_urls.append(f"  <url><loc>https://prpl.sndv.xyz/{rel_p}</loc></url>")
    (out_dir / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
        + "\n".join(sitemap_urls)
        + "\n</urlset>\n",
        encoding="utf-8",
    )


def check_links(site_dir: Path) -> list[str]:
    broken: list[str] = []
    href_re = re.compile(r'(?:href|src)="([^"]+)"')
    for html_file in sorted(site_dir.rglob("*.html")):
        if "vendor" in html_file.parts:
            continue
        text = html_file.read_text(encoding="utf-8")
        for match in href_re.finditer(text):
            target = match.group(1)
            if target.startswith(("http://", "https://", "#", "mailto:", "data:")):
                continue
            target_path = (html_file.parent / re.split(r"[?#]", target, maxsplit=1)[0]).resolve()
            if not target_path.exists():
                broken.append(f"{html_file.relative_to(site_dir)} -> {target}")
    return broken


def compare_trees(a: Path, b: Path) -> list[str]:
    diffs: list[str] = []
    a_files = {p.relative_to(a) for p in a.rglob("*") if p.is_file()}
    b_files = {p.relative_to(b) for p in b.rglob("*") if p.is_file()}
    for extra in sorted(a_files - b_files):
        diffs.append(f"missing in generated: {extra}")
    for missing in sorted(b_files - a_files):
        diffs.append(f"missing in committed site/: {missing}")
    for rel in sorted(a_files & b_files):
        if (a / rel).read_bytes() != (b / rel).read_bytes():
            diffs.append(f"content differs: {rel}")
    return diffs


def publish_local(out_dir: Path, verify_links: bool) -> int:
    """Keep the last working site until the complete replacement passes validation."""
    if out_dir.is_symlink() or (out_dir.exists() and not out_dir.is_dir()):
        raise ValueError(f"Expected a site directory: {out_dir}")
    if out_dir.exists() and any(out_dir.iterdir()) and not (out_dir / ".nojekyll").is_file():
        raise ValueError(f"Refusing to replace an unrelated directory: {out_dir}")
    out_dir.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".prpl-pages-", dir=out_dir.parent) as temp:
        ready = Path(temp) / "ready"
        previous = Path(temp) / "previous"
        build_site(ready)
        if verify_links and (broken := check_links(ready)):
            print("BROKEN LINKS:", broken, file=sys.stderr)
            return 1
        count = sum(p.is_file() for p in ready.rglob("*"))
        if out_dir.exists():
            out_dir.rename(previous)
        try:
            ready.rename(out_dir)
        except BaseException:
            if previous.exists():
                previous.rename(out_dir)
            raise
    detail = ", 0 broken links" if verify_links else ""
    print(f"Built static GitHub Pages bundle in {out_dir} ({count} files{detail}).")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Build and verify PRPL GitHub Pages bundle.")
    parser.add_argument("--out", default=str(ROOT / "site"), help="Output directory (default: site/)")
    parser.add_argument("--check-links", action="store_true", help="Fail if any internal link is broken")
    parser.add_argument("--check-drift", action="store_true", help="Verify committed site/ matches a fresh build")
    args = parser.parse_args()

    out_dir = Path(args.out).absolute()
    if args.check_drift:
        if not out_dir.exists():
            print("DRIFT: site/ does not exist; run python3 scripts/build_pages.py", file=sys.stderr)
            return 1
        with tempfile.TemporaryDirectory(prefix="prpl_pages_") as tmp:
            tmp_dir = Path(tmp) / "site"
            build_site(tmp_dir)
            broken = check_links(tmp_dir)
            if broken:
                print("BROKEN LINKS:", broken, file=sys.stderr)
                return 1
            diffs = compare_trees(out_dir, tmp_dir)
            if diffs:
                print("DRIFT in site/:", diffs[:10], file=sys.stderr)
                return 1
        print("GitHub Pages site/ matches fresh build (0 drift, 0 broken links).")
        return 0

    return publish_local(out_dir, args.check_links)


if __name__ == "__main__":
    raise SystemExit(main())
