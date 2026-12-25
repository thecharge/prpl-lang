"""Render the automated multi-language 360-degree benchmark comparison into benchmarks.html."""
from html import escape
import json
from pathlib import Path
import shutil

BENCH_DIR = Path("lang-bench-360")
RESULTS_FILE = BENCH_DIR / "results.json"
REPORT_FILE = BENCH_DIR / "VISUALIZATIONS" / "report.html"


def load_results(root: Path) -> dict | None:
    path = root / RESULTS_FILE
    if not path.is_file():
        return None
    return json.loads(path.read_text(encoding="utf-8"))


def copy_results(root: Path, out: Path) -> None:
    src_dir = root / BENCH_DIR
    if not (src_dir / "results.json").is_file():
        return
    dst_dir = out / "benchmarks" / "lang-bench-360"
    dst_dir.mkdir(parents=True, exist_ok=True)
    for name in ("results.json", "RESULTS_TABLE.md", "METHODOLOGY.md", "HONEST_ASSESSMENT.md"):
        src = src_dir / name
        if src.is_file():
            shutil.copy2(src, dst_dir / name)
    viz = src_dir / "VISUALIZATIONS"
    if viz.is_dir():
        dst_viz = dst_dir / "VISUALIZATIONS"
        if dst_viz.exists():
            shutil.rmtree(dst_viz)
        shutil.copytree(viz, dst_viz)


def _fmt_ms(entry: dict | None) -> str:
    if not isinstance(entry, dict) or entry.get("status") != "ok":
        return "—"
    ms = entry.get("median_ms")
    return f"{ms:.2f} ms" if isinstance(ms, (int, float)) else "—"


def _fmt_pair(workload: dict, lid: str) -> str:
    pair = workload.get(lid) if isinstance(workload, dict) else None
    if not isinstance(pair, dict):
        return "—"
    base = _fmt_ms(pair.get("baseline"))
    opt = _fmt_ms(pair.get("optimized"))
    if base == "—" and opt == "—":
        return "blocked"
    return f"{base} / <strong>{opt}</strong>"


def _fmt_footprint(workload: dict, lid: str) -> str:
    pair = workload.get(lid) if isinstance(workload, dict) else None
    if not isinstance(pair, dict):
        return "—"
    best = pair.get("optimized") or pair.get("baseline")
    if not isinstance(best, dict) or best.get("status") != "ok":
        return "blocked"
    kib = best.get("stripped_bytes", 0) / 1024.0
    rss = best.get("peak_rss_kib", 0) / 1024.0
    return f"{best.get('median_ms', 0):.2f} ms · {kib:.0f} KiB · {rss:.2f} MiB"


def _fmt_rss(workloads: dict, lid: str) -> str:
    w1 = (workloads.get("w1_ingest", {}).get(lid) or {}).get("optimized") or {}
    w5 = (workloads.get("w5_edge", {}).get(lid) or {}).get("optimized") or {}
    if w1.get("status") != "ok" and w5.get("status") != "ok":
        return "blocked"
    r1 = f"{w1['peak_rss_kib'] / 1024.0:.2f} MiB" if w1.get("status") == "ok" else "—"
    r5 = f"{w5['peak_rss_kib'] / 1024.0:.2f} MiB" if w5.get("status") == "ok" else "—"
    return f"{r1} / {r5}"


def _row_html(lid: str, info: dict, workloads: dict) -> str:
    name = escape(str(info.get("name", lid)))
    compiler = escape(str(info.get("compiler", "")).split("\n")[0][:42])
    status = escape(str(info.get("status", "ok")))
    blocker = escape(str(info.get("blocker", "")))
    note = blocker if blocker else compiler
    cells = [
        f"<strong>{name}</strong>",
        status,
        _fmt_pair(workloads.get("w1_ingest", {}), lid),
        _fmt_pair(workloads.get("w2_signal", {}), lid),
        _fmt_pair(workloads.get("w3_ledger", {}), lid),
        _fmt_pair(workloads.get("w4_concurrent", {}), lid),
        _fmt_footprint(workloads.get("w5_edge", {}), lid),
        _fmt_rss(workloads, lid),
        f"<small>{note}</small>",
    ]
    return "<tr>" + "".join(f"<td>{c}</td>" for c in cells) + "</tr>"


def section(root: Path) -> str:
    data = load_results(root)
    if not data:
        return ""
    toolchains = data.get("toolchains", {})
    workloads = data.get("workloads", {})
    rows = "\n          ".join(_row_html(lid, info, workloads) for lid, info in toolchains.items())
    prpl_ver = escape(str(toolchains.get("prpl", {}).get("compiler", "PRPL")))
    hw = data.get("hardware", {})
    host = escape(f"{hw.get('cpu_model', 'Linux x86-64')} · {hw.get('logical_cpus', '?')} CPUs")
    report_link = ""
    if (root / REPORT_FILE).is_file():
        report_link = (
            ' <a class="pill-link" href="benchmarks/lang-bench-360/VISUALIZATIONS/report.html">'
            "Open interactive 360° report &amp; SVG charts</a>"
        )
    return f"""<section class="bench-panel" id="language-comparison">
      <h2>360° Language Comparison ({len(toolchains)} Languages · {prpl_ver})</h2>
      <p>Automated Docker benchmark across 5 workloads (Baseline / <strong>Optimized</strong> median). Host: {host}. Blockers are reported verbatim.{report_link}</p>
      <div class="table-wrap">
      <table>
        <thead>
          <tr>
            <th>Language</th>
            <th>Status</th>
            <th>W1 Ingest (605 MiB)</th>
            <th>W2 Signal (2M ev)</th>
            <th>W3 Ledger (1M tx)</th>
            <th>W4 Concurrent (4M ops)</th>
            <th>W5 Cold / Size / RSS</th>
            <th>Peak RSS (W1 / W5)</th>
            <th>Toolchain / Blocker</th>
          </tr>
        </thead>
        <tbody>
          {rows}
        </tbody>
      </table>
      </div>
      <details class="bench-method">
        <summary>Methodology &amp; Verification Rules</summary>
        <ul>
          <li><strong>Docker isolation:</strong> All 9 toolchains install and run inside one Ubuntu 24.04 container.</li>
          <li><strong>Two-phase rule:</strong> Every language ships an idiomatic Baseline and a native-optimized Phase B binary.</li>
          <li><strong>Timing &amp; memory:</strong> Pinned with <code>taskset -c 0-7</code>, 10+ <code>hyperfine</code> runs after warmup. Peak RSS uses <code>/usr/bin/time -v</code>.</li>
          <li><strong>Correctness gate:</strong> Every binary must match identical golden-output hashes before timings count.</li>
          <li><strong>Datasets:</strong> W1 = 605 MiB NDJSON (4.2M lines). W2 = 2M events. W3 = 1M txns. W4 = 4M ops. W5 = CLI cold start.</li>
        </ul>
      </details>
    </section>"""
