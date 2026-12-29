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


def _best_phase(pair: dict) -> tuple[str, dict]:
    base, opt = pair["baseline"], pair["optimized"]
    if base["median_ms"] < opt["median_ms"]:
        return "baseline", base
    return "optimized", opt


def _card(title: str, value: str, detail: str, href: str = "#language-comparison") -> str:
    return f"""<li><a class="lab-kpi-card" href="{escape(href, quote=True)}">
        <span class="lab-kpi-kicker">{escape(title)}</span>
        <strong class="lab-kpi-val">{escape(value)}</strong>
        <span class="lab-kpi-sub">{escape(detail)}</span>
      </a></li>"""


def _hypergraph_csr_receipt(root: Path) -> dict | None:
    path = root / "benchmarks/hypergraph_csr_receipt.json"
    if not path.is_file():
        return None
    return json.loads(path.read_text(encoding="utf-8"))


def kpi_strip(root: Path) -> str:
    data = load_results(root)
    if not data or not data["toolchains"]["prpl"].get("sha256"):
        return ""
    workloads = data["workloads"]
    cards = []
    for work, name in (("w1_ingest", "W1 · NDJSON ingest"), ("w2_signal", "W2 · Signal pipeline"),
                       ("w5_edge", "W5 · CLI startup"), ("w6_radix", "W6 · Image radix sort")):
        pair = workloads[work]["prpl"]
        phase, best = _best_phase(pair)
        opt = pair["optimized"]
        kicker = f"{name} · Best ({phase})" if phase == "baseline" else f"{name} · Optimized median"
        rss_mib = best["peak_rss_kib"] / 1024
        if phase == "baseline":
            detail = (
                f"baseline {best['median_ms']:.2f} ms vs opt {opt['median_ms']:.2f} ms · "
                f"{best['throughput']} {best['throughput_unit']} · {rss_mib:.2f} MiB RSS"
            )
        else:
            detail = f"{best['throughput']} {best['throughput_unit']} · {rss_mib:.2f} MiB peak RSS"
        cards.append(_card(kicker, f"{best['median_ms']:.2f} ms", detail))
    csr = _hypergraph_csr_receipt(root)
    if csr:
        cards.append(_card(
            "Hypergraph CSR · Warm 5-sweep",
            f"{csr['warm_5_sweep_csr_ms']:.2f} ms",
            f"{csr['speedup_factor']:.2f}× vs SQLite · {csr['cold_csr_build_ms']:.2f} ms cold CSR · {csr['nodes']:,} nodes",
            href="#dossier-hypergraph",
        ))
    return '<ul class="lab-kpi-grid" aria-label="PRPL live KPI highlights">' + "".join(cards) + "</ul>"


def hypergraph_csr_section(root: Path) -> str:
    csr = _hypergraph_csr_receipt(root)
    if not csr:
        return ""
    payload_mib = csr["payload_bytes"] / (1024 * 1024)
    total_mib = csr["total_bytes_with_id_maps"] / (1024 * 1024)
    parity = "Verified" if csr.get("sqlite_parity_verified") else "Unverified"
    checksum = escape(str(csr.get("topology_checksum", ""))[:16])
    return f"""<section class="bench-panel" id="hypergraph-csr">
      <p>Packed CSR source hypergraph indexed across <strong>{csr['indexed_files']:,} files</strong> ({csr['nodes']:,} nodes, {csr['edges']:,} hyperedges, {csr['incidence']:,} incidence entries). SQLite parity: <strong>{parity}</strong> (topology checksum <code>{checksum}…</code>).</p>
      <div class="table-scroll" tabindex="0">
        <table>
          <caption>Packed CSR Hypergraph Live Receipt (Lower time &amp; memory is better)</caption>
          <thead><tr><th>Metric</th><th>Measured</th><th>Context</th></tr></thead>
          <tbody>
            <tr><th scope="row">Cold CSR build</th><td><strong>{csr['cold_csr_build_ms']:.2f} ms</strong></td><td>{csr['indexed_files']:,} files · {csr['nodes']:,} nodes</td></tr>
            <tr><th scope="row">Warm 5-sweep (Packed CSR)</th><td><strong>{csr['warm_5_sweep_csr_ms']:.2f} ms</strong></td><td><strong>{csr['speedup_factor']:.2f}× faster</strong> than SQLite</td></tr>
            <tr><th scope="row">Warm 5-sweep (SQLite baseline)</th><td>{csr['warm_5_sweep_sqlite_ms']:.2f} ms</td><td>Same-host parity baseline</td></tr>
            <tr><th scope="row">Delta 100 add/delete</th><td><strong>{csr['delta_100_add_delete_us']:.2f} µs</strong></td><td>Incremental edit batch</td></tr>
            <tr><th scope="row">Packed CSR payload</th><td>{payload_mib:.2f} MiB</td><td>{total_mib:.2f} MiB total with ID maps</td></tr>
          </tbody>
        </table>
      </div>
      <p><a class="btn-secondary" href="benchmarks/hypergraph_csr_receipt.json">Inspect raw JSON receipt</a> · <a href="guides/incremental-native-builds.html#hypergraph">Explore the interactive hypergraph</a>.</p>
    </section>"""


def _token_summary_table(data: dict) -> str:
    tokens = data.get("measured_tokens") or {}
    tools = data["toolchains"]
    workloads = data["workloads"]
    if not tokens:
        return ""
    ordered = sorted(tokens.items(), key=lambda kv: kv[1]["llm_tokens"])
    prpl_tok = tokens.get("prpl", {}).get("llm_tokens", 0)
    rows = []
    for lang_id, info in ordered:
        name = escape(tools.get(lang_id, {}).get("name", lang_id))
        llm_tok = int(info["llm_tokens"])
        code_tok = int(info["code_tokens"])
        w1 = _best_phase(workloads["w1_ingest"][lang_id])[1]["median_ms"]
        w2 = _best_phase(workloads["w2_signal"][lang_id])[1]["median_ms"]
        w5 = _best_phase(workloads["w5_edge"][lang_id])[1]["median_ms"]
        w6 = _best_phase(workloads["w6_radix"][lang_id])[1]["median_ms"]
        is_prpl = lang_id == "prpl"
        label = f"<strong>{name}</strong>" if is_prpl else name
        tok_cell = f"<strong>{llm_tok / 1000:.1f}k</strong> ({llm_tok:,})" if is_prpl else f"{llm_tok / 1000:.1f}k ({llm_tok:,})"
        rows.append(
            f"<tr><th scope='row'>{label}</th><td>{tok_cell}</td><td>{code_tok:,}</td>"
            f"<td>{w1:.2f} ms</td><td>{w2:.2f} ms</td><td>{w5:.2f} ms</td><td>{w6:.2f} ms</td></tr>"
        )
    proof = data.get("prpl_z3_proof") or {}
    proof_note = (
        f" · Z3 W3 proof passed in <strong>{proof['time_ms']:.1f} ms</strong>"
        if proof.get("passed") and "time_ms" in proof
        else ""
    )
    return f"""<p class="lb-token-note">Measured across all 6 shared workloads: PRPL uses <strong>{prpl_tok / 1000:.1f}k LLM tokens</strong> ({prpl_tok:,} tokens — lowest of {len(ordered)} languages){proof_note}.</p>
      <div class="table-scroll" tabindex="0">
        <table>
          <caption>{len(ordered)}-Language Live Summary (Best baseline/optimized median per workload · Lower is better)</caption>
          <thead>
            <tr><th>Language</th><th>LLM Tokens</th><th>Code Tokens</th><th>W1 Ingest</th><th>W2 Signal</th><th>W5 Startup</th><th>W6 Radix</th></tr>
          </thead>
          <tbody>{''.join(rows)}</tbody>
        </table>
      </div>"""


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
    table_html = _token_summary_table(data)
    return f"""<section class="bench-panel lb-ref-card" id="language-comparison">
      <div class="lb-head">
        <div>
          <span class="lab-hero-eyebrow">{len(verified) + 1} languages measured</span>
          <h2>{len(verified) + 1}-Language 360° Systems Comparison</h2>
          {warning}<p>Compare {version} with {escape(", ".join(verified))}. The host uses {host}.</p>
          <p>Each cell shows the faster of baseline and optimized median builds. Compare both builds, peak RSS, and binary sizes in the full report.</p>
          <p>W4 uses private shards in PRPL. Shared tables experience different contention, so W4 has no ranking.</p>
        </div>
        <div class="lb-ref-actions">
          <a class="ds-control primary" href="{href}/VISUALIZATIONS/report.html">Open 360° Report &amp; Charts →</a>
          <a class="ds-control" href="{href}/results.json">Raw JSON</a>
        </div>
      </div>
      {table_html}
    </section>"""
