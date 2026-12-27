"""Publish measured language comparisons for the matching release candidate."""
from hashlib import sha256
from html import escape
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import tomllib

import lang_bench_tables as tables

BENCH_DIR = Path("lang-bench-360")
RESULTS_FILE = BENCH_DIR / "results.json"
ROSTER = Path(".agents/skills/lang-bench-360/languages.toml")
TIMED_ARGUMENTS = {
    "w1_ingest": "/tmp/bench_data/telemetry_512mb.ndjson",
    "w2_signal": "2000000",
    "w3_ledger": "1000000",
    "w4_concurrent": "",
    "w5_edge": "prpl-lang-bench-360-edge-payload",
    "w6_radix": "1000000",
}


def _verify_row(work: str, item: dict, vectors: dict) -> None:
    arg = TIMED_ARGUMENTS[work]
    if item["status"] != "ok" or item["verified"] is not True:
        raise ValueError(f"{work} has an unverified result")
    if item["timed_argument"] != arg or arg not in vectors or set(item["verified_arguments"]) != set(vectors):
        raise ValueError(f"{work} missing verification at timing size")
    tables.check_measurements(item)
    samples = item["samples_ms"]
    count = 30 if work == "w5_edge" else 10
    if item["runs"] != len(samples) or len(samples) < count or any(t <= 0 or not math.isfinite(t) for t in samples):
        raise ValueError(f"{work} incomplete samples")
    if round(statistics.median(samples), 3) != item["median_ms"]:
        raise ValueError(f"{work} median differs from samples")


def _verify_sources(root: Path, expected: dict) -> None:
    bench = root / BENCH_DIR
    files = list((bench / "harness").glob("*.py"))
    files.append(bench / "harness/historical_estimates.json")
    files.extend((bench / "workloads").rglob("*"))
    actual = {str(f.relative_to(bench)): sha256(f.read_bytes()).hexdigest() for f in files if f.is_file()}
    if not actual or expected != actual:
        raise ValueError("benchmark workloads or harness changed since the comparison")


def verify_release(root: Path, data: dict, expected: str) -> None:
    if not expected or data["toolchains"]["prpl"].get("sha256") != expected:
        raise ValueError("language comparison compiler differs from release compiler")
    _verify_sources(root, data["source_sha256"])
    roster = (root / ROSTER).read_bytes()
    if data["roster_sha256"] != sha256(roster).hexdigest():
        raise ValueError("language comparison roster changed")
    tools = data["toolchains"]
    configured = {target["id"] for target in tomllib.loads(roster.decode())["language"]}
    if configured != set(tools) or set(data["workloads"]) != set(TIMED_ARGUMENTS):
        raise ValueError("incomplete language comparison")
    active = {lang for lang in tools if tools[lang]["status"] == "verified"}
    if configured != active or data["prpl_z3_proof"]["passed"] is not True:
        raise ValueError("unexpected blocked tools or missing W3 proof")
    _verify_workloads(data, active)


def _verify_workers(work: str, item: dict) -> None:
    error = f"Missing or invalid PRPL worker evidence for {work[:2].upper()}"
    workers = item.get("worker_ids")
    if workers != list(range(8)) or any(type(value) is not int for value in workers):
        raise ValueError(error)
    cap, allowance, active = (item.get(k) for k in ("worker_cap", "worker_allowance", "active_workers"))
    if any(type(n) is not int for n in (cap, allowance, active)):
        raise ValueError(error)
    if cap < 8 or (work == "w4_concurrent" and cap != 8) or allowance != 8 or active != 8:
        raise ValueError(error)


def _verify_workloads(data: dict, active: set[str]) -> None:
    for work, languages in data["workloads"].items():
        if set(languages) != active:
            raise ValueError(f"{work} missing language")
        for language, pair in languages.items():
            if set(pair) != {"baseline", "optimized"}:
                raise ValueError(f"{work} missing phase")
            for item in pair.values():
                if language == "prpl" and work in ("w1_ingest", "w4_concurrent"):
                    _verify_workers(work, item)
                _verify_row(work, item, data["verification_vectors"][work])


def load_results(root: Path) -> dict | None:
    path = root / RESULTS_FILE
    expected = os.environ.get("PRPL_COMPILER_SHA256")
    if not path.is_file() and expected is None:
        return None
    data = json.loads(path.read_text(encoding="utf-8"))
    if expected is not None:
        verify_release(root, data, expected)
    return data


def copy_results(root: Path, out: Path) -> None:
    data = load_results(root)
    if not data:
        return
    src = root / BENCH_DIR
    dst = out / "benchmarks" / BENCH_DIR
    dst.mkdir(parents=True, exist_ok=True)
    for name in ("results.json", "RESULTS_TABLE.md", "METHODOLOGY.md", "HONEST_ASSESSMENT.md"):
        shutil.copy2(src / name, dst / name)
    method = dst / "METHODOLOGY.md"
    content = method.read_text(encoding="utf-8")
    for rel in (f"../{ROSTER}", "harness/bench_runner.py", "harness/reference.py", "harness/historical_estimates.json"):
        path = (src / rel).resolve(strict=True).relative_to(root.resolve())
        url = f"{tables.REPOSITORY}/blob/{tables.source_tag(data)}/{path}"
        content = content.replace(f"]({rel})", f"]({url})")
    method.write_text(content, encoding="utf-8")
    shutil.copytree(src / "VISUALIZATIONS", dst / "VISUALIZATIONS", dirs_exist_ok=True)
    report = dst / "VISUALIZATIONS/report.html"
    report.write_text(portal_report(report.read_text(encoding="utf-8"), data), encoding="utf-8")


def portal_report(html: str, data: dict) -> str:
    """Apply the portal's keyboard and zoom behavior to the standalone measurement report."""
    html = tables.annotate(html, data)
    header = '<header class="top">'
    main = '<main class="report-main">'
    if html.count(header) != 1 or html.count(main) != 1 or html.count("</style>") != 1:
        raise ValueError("Unexpected comparison report layout")
    skip = '<a class="skip-link" href="#main-content">Skip to main content</a>'
    styles = """  .report-main { overflow-wrap: anywhere; }
    .report-card svg { min-width: 760px; }
    @media (max-width: 420px) {
      .report-main, .report-card, .report-meta { padding: .5rem; }
    }
  </style>"""
    css = Path(__file__).with_name("pages_assets") / "comparison.css"
    styles = css.read_text(encoding="utf-8") + styles
    html = html.replace(header, skip + "\n  " + header)
    html = html.replace(main, '<main class="report-main" id="main-content" tabindex="-1">')
    return html.replace("</style>", styles)


def _median(workloads: dict, work: str) -> str:
    row = workloads[work]["prpl"]["optimized"]
    return f"{row['median_ms']:.2f} ms"


def _card(title: str, value: str, detail: str) -> str:
    return f"""<li><a class="lab-kpi-card" href="#language-comparison">
        <span class="lab-kpi-kicker">{escape(title)}</span>
        <strong class="lab-kpi-val">{escape(value)}</strong>
        <span class="lab-kpi-sub">{escape(detail)}</span>
      </a></li>"""


def kpi_strip(root: Path) -> str:
    data = load_results(root)
    if not data or not data["toolchains"]["prpl"].get("sha256"):
        return ""
    workloads = data["workloads"]
    cards = []
    for work, name in (("w1_ingest", "W1 · NDJSON ingest"), ("w2_signal", "W2 · Signal pipeline"),
                       ("w5_edge", "W5 · CLI startup"), ("w6_radix", "W6 · Image radix sort")):
        row = workloads[work]["prpl"]["optimized"]
        detail = f"{row['throughput']} {row['throughput_unit']} · {row['peak_rss_kib'] / 1024:.2f} MiB peak RSS"
        cards.append(_card(f"{name} · Optimized median", _median(workloads, work), detail))
    return '<ul class="lab-kpi-grid" aria-label="PRPL optimized medians">' + "".join(cards) + "</ul>"


def section(root: Path) -> str:
    data = load_results(root)
    if not data:
        return ""
    tools = data["toolchains"]
    verified = [tool["name"] for key, tool in tools.items() if key != "prpl" and tool["status"] == "verified"]
    version = escape(tools["prpl"]["compiler"])
    warning = "" if tools["prpl"].get("sha256") else "<p>Historical run. Release compiler identity unverified.</p>"
    host = escape(data["hardware"]["cpu_model"])
    href = "benchmarks/lang-bench-360"
    return f"""<section class="bench-panel lb-ref-card" id="language-comparison">
      <div class="lb-head">
        <div>
          <span class="lab-hero-eyebrow">{len(verified) + 1} languages measured</span>
          <h2>{len(verified) + 1}-Language 360° Systems Comparison</h2>
          {warning}<p>Compare {version} with {escape(", ".join(verified))}. The host uses {host}.</p>
          <p>Speed ranks use optimized median time. Memory ranks use optimized peak RAM. Compare both builds and file sizes in the report.</p>
          <p>System load can affect small timing differences. Check the raw measurements before drawing conclusions.</p>
          <p>W4 uses private shards in PRPL. Shared tables experience different contention, so W4 has no ranking.</p>
        </div>
        <div class="lb-ref-actions">
          <a class="ds-control primary" href="{href}/VISUALIZATIONS/report.html">Open 360° Report &amp; Charts →</a>
          <a class="ds-control" href="{href}/results.json">Raw JSON</a>
        </div>
      </div>
    </section>"""
