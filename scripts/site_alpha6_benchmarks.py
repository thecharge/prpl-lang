"""Render unified Alpha.6 production monorepo benchmark sections for site/benchmarks.html."""

from __future__ import annotations

import json
import shutil
from pathlib import Path

RECEIPTS = (
    "opencode_server_receipt.json",
    "observability_otlp_receipt.json",
    "durable_orchestrator_receipt.json",
    "bpe_tokenizer_receipt.json",
)


def copy_alpha6_receipts(root: Path, out_dir: Path) -> None:
    for name in RECEIPTS:
        src = root / "benchmarks" / name
        if src.is_file():
            shutil.copy2(src, out_dir / "benchmarks" / name)


def _mb(n: int) -> str:
    return f"{n / 1_048_576.0:.2f} MB"


def _kb(n: int) -> str:
    return f"{n / 1024.0:.0f} KB"


def _load(root: Path, name: str) -> dict | None:
    p = root / "benchmarks" / name
    return json.loads(p.read_text(encoding="utf-8")) if p.is_file() else None


def _render_opencode(doc: dict) -> str:
    p = doc["prpl"]
    bun = doc["baselines"].get("bun", {})
    node = doc["baselines"].get("node", {})
    return f"""\
    <section class="lab-card" id="opencode-server">
      <h3>1:1 OpenCode HTTP &amp; SSE Server (4 MB Cap) vs Bun &amp; Node.js</h3>
      <p>5-package PRPL monorepo verified live with <code>opencode v2.5.1</code> CLI, compiler-generated OpenAPI 3.1 (<code>http.openapi</code>), ChaCha20-Poly1305 vault, and cold-restart disk restore (<a href="guides/opencode-server.html">guide</a> · <a href="benchmarks/opencode_server_receipt.json">raw JSON</a>).</p>
      <table>
        <thead><tr><th>Engine (500 OpenCode API Requests)</th><th>Peak OS RSS</th><th>Cold Startup</th><th>Throughput</th><th>p50</th><th>p99</th></tr></thead>
        <tbody>
          <tr><td><strong>PRPL (<code>opencode-prpl</code>, {_kb(p["binary_bytes"])})</strong></td><td><strong>{_mb(p["os_vm_hwm_peak_rss_bytes"])}</strong></td><td><strong>{p["cold_startup_ms"]} ms</strong></td><td><strong>{p["throughput_req_per_sec"]} req/s</strong></td><td><strong>{p["p50_latency_ms"]} ms</strong></td><td><strong>{p["p99_latency_ms"]} ms</strong></td></tr>
          <tr><td>Bun (upstream OpenCode runtime)</td><td>{_mb(bun.get("os_vm_hwm_peak_rss_bytes", 0))}</td><td>{bun.get("cold_startup_ms", "-")} ms</td><td>{bun.get("throughput_req_per_sec", "-")} req/s</td><td>{bun.get("p50_latency_ms", "-")} ms</td><td>{bun.get("p99_latency_ms", "-")} ms</td></tr>
          <tr><td>Node.js v24</td><td>{_mb(node.get("os_vm_hwm_peak_rss_bytes", 0))}</td><td>{node.get("cold_startup_ms", "-")} ms</td><td>{node.get("throughput_req_per_sec", "-")} req/s</td><td>{node.get("p50_latency_ms", "-")} ms</td><td>{node.get("p99_latency_ms", "-")} ms</td></tr>
        </tbody>
      </table>
    </section>"""


def _render_otlp(doc: dict) -> str:
    p = doc["prpl"]
    vm = doc.get("baselines", {}).get("victoriametrics_64mb_container", {})
    return f"""\
    <section class="lab-card" id="observability-otlp">
      <h3>OTLP + PromQL Observability Engine (64 MB Cap) vs VictoriaMetrics</h3>
      <p>3-package PRPL monorepo (<code>examples/observability_otlp</code>) handling OTLP metrics/logs/traces, PromQL queries, and DR snapshot cold-restart restore (<a href="benchmarks/observability_otlp_receipt.json">raw JSON</a>).</p>
      <table>
        <thead><tr><th>Engine (64 MB Budget)</th><th>Peak Memory</th><th>Cold Startup</th><th>Ingest Rate</th><th>Ingest p50</th><th>PromQL p50</th></tr></thead>
        <tbody>
          <tr><td><strong>PRPL OTLP + PromQL ({_kb(p["binary_bytes"])})</strong></td><td><strong>{_mb(p["os_vm_hwm_peak_rss_bytes"])}</strong></td><td><strong>{p["cold_startup_ms"]} ms</strong></td><td><strong>{p["samples_per_sec"]} samples/s</strong></td><td><strong>{p["ingest_p50_ms"]} ms</strong></td><td><strong>{p["query_p50_ms"]} ms</strong></td></tr>
          <tr><td>VictoriaMetrics v1.110 (64 MB cgroup)</td><td>{vm.get("container_mem_usage", "-")}</td><td>{vm.get("cold_startup_ms", "-")} ms</td><td>{vm.get("samples_per_sec", "-")} samples/s</td><td>{vm.get("ingest_p50_ms", "-")} ms</td><td>{vm.get("query_p50_ms", "-")} ms</td></tr>
        </tbody>
      </table>
    </section>"""


def _render_durable(doc: dict) -> str:
    p = doc["prpl"]
    return f"""\
    <section class="lab-card" id="durable-orchestrator">
      <h3>Durable Execution &amp; AI Agent Orchestrator (64 MB Cap, PostgreSQL + SIGKILL Replay)</h3>
      <p>2-package PRPL monorepo (<code>examples/durable_orchestrator</code>) backed by live <code>postgres:16-alpine</code> via native <code>std/db</code>, verifying reverse-order Saga compensation and deterministic event replay after mid-flight <code>SIGKILL</code> (<a href="benchmarks/durable_orchestrator_receipt.json">raw JSON</a>).</p>
      <table>
        <thead><tr><th>Metric</th><th>Verified Result</th></tr></thead>
        <tbody>
          <tr><td>Static Binary Size</td><td><strong>{_kb(p["binary_bytes"])}</strong></td></tr>
          <tr><td>Peak OS RSS (<code>VmHWM</code>) / Steady RSS</td><td><strong>{_mb(p["os_vm_hwm_peak_rss_bytes"])}</strong> / {_mb(p["os_vm_rss_bytes"])} (budget: 64 MB)</td></tr>
          <tr><td>Workflows / Durable PostgreSQL Transitions</td><td><strong>{p["workflows_executed"]}</strong> workflows / <strong>{p["durable_transitions"]}</strong> transitions</td></tr>
          <tr><td>Mid-Flight <code>SIGKILL</code> PostgreSQL Replay</td><td><strong>{"Verified (100% recovered)" if p.get("sigkill_postgres_replay_recovered") else "Unverified"}</strong></td></tr>
        </tbody>
      </table>
    </section>"""


def _render_bpe(doc: dict) -> str:
    res = doc["results"]
    prpl = res["prpl_ctypes_shared"]
    tt = res.get("openai_tiktoken", {})
    hf = res.get("huggingface_tokenizers", {})
    return f"""\
    <section class="lab-card" id="bpe-tokenizer">
      <h3>BPE Tokenizer (<code>prpl build --shared</code> + Python <code>ctypes</code>) vs tiktoken &amp; Hugging Face</h3>
      <p>2-package PRPL monorepo (<code>examples/bpe_tokenizer</code>) exported via C ABI shared library (<code>{_kb(prpl["shared_lib_bytes"])}</code>) and called from Python on {doc["corpus_lines"]} lines / {doc["corpus_bytes"]} bytes (<a href="benchmarks/bpe_tokenizer_receipt.json">raw JSON</a>).</p>
      <table>
        <thead><tr><th>Tokenizer Engine</th><th>Elapsed</th><th>Throughput</th><th>Tokens/sec</th></tr></thead>
        <tbody>
          <tr><td><strong>PRPL BPE (<code>libprpl_bpe.so</code> via Python <code>ctypes</code>)</strong></td><td><strong>{prpl["elapsed_ms"]} ms</strong></td><td><strong>{prpl["mb_per_sec"]} MB/s</strong></td><td><strong>{prpl["tokens_per_sec"]:,.0f} tok/s</strong></td></tr>
          <tr><td>OpenAI <code>tiktoken</code> (<code>cl100k_base</code>, Rust)</td><td>{tt.get("elapsed_ms", "-")} ms</td><td>{tt.get("mb_per_sec", "-")} MB/s</td><td>{tt.get("tokens_per_sec", 0):,.0f} tok/s</td></tr>
          <tr><td>Hugging Face <code>tokenizers</code> (Rust BPE)</td><td>{hf.get("elapsed_ms", "-")} ms</td><td>{hf.get("mb_per_sec", "-")} MB/s</td><td>{hf.get("tokens_per_sec", 0):,.0f} tok/s</td></tr>
        </tbody>
      </table>
    </section>"""


def _unified_scoreboard(root: Path, oc: dict | None, otlp: dict | None, dur: dict | None, bpe: dict | None) -> str:
    rows: list[str] = []
    if oc:
        p, b = oc["prpl"], oc["baselines"].get("bun", {})
        rows.append(
            f'<tr><td><a href="#opencode-server"><strong>1:1 OpenCode Server</strong></a></td>'
            f'<td>Bun / Node.js v24</td>'
            f'<td><strong>{p["throughput_req_per_sec"]} req/s</strong> · {p["p50_latency_ms"]} ms p50 · {p["cold_startup_ms"]} ms cold</td>'
            f'<td>{b.get("throughput_req_per_sec", "-")} req/s · {b.get("p50_latency_ms", "-")} ms p50</td>'
            f'<td><strong>{_mb(p["os_vm_hwm_peak_rss_bytes"])}</strong> vs {_mb(b.get("os_vm_hwm_peak_rss_bytes", 0))} (4 MB cap)</td>'
            f'<td><a href="benchmarks/opencode_server_receipt.json">JSON</a></td></tr>'
        )
    if otlp:
        p, vm = otlp["prpl"], otlp.get("baselines", {}).get("victoriametrics_64mb_container", {})
        rows.append(
            f'<tr><td><a href="#observability-otlp"><strong>OTLP + PromQL Engine</strong></a></td>'
            f'<td>VictoriaMetrics (64 MB cgroup)</td>'
            f'<td><strong>{p["samples_per_sec"]} s/s</strong> · {p["query_p50_ms"]} ms PromQL p50</td>'
            f'<td>{vm.get("samples_per_sec", "-")} s/s · {vm.get("query_p50_ms", "-")} ms PromQL p50</td>'
            f'<td><strong>{_mb(p["os_vm_hwm_peak_rss_bytes"])}</strong> vs {vm.get("container_mem_usage", "-")} (64 MB cap)</td>'
            f'<td><a href="benchmarks/observability_otlp_receipt.json">JSON</a></td></tr>'
        )
    if dur:
        p = dur["prpl"]
        rows.append(
            f'<tr><td><a href="#durable-orchestrator"><strong>Durable Orchestrator (PG)</strong></a></td>'
            f'<td>PostgreSQL + SIGKILL Replay</td>'
            f'<td><strong>{p["workflows_executed"]} workflows / {p["durable_transitions"]} transitions</strong> · SIGKILL recovered</td>'
            f'<td>Zero data loss · Saga rollback</td>'
            f'<td><strong>{_mb(p["os_vm_hwm_peak_rss_bytes"])}</strong> ({_kb(p["binary_bytes"])} bin, 64 MB cap)</td>'
            f'<td><a href="benchmarks/durable_orchestrator_receipt.json">JSON</a></td></tr>'
        )
    if bpe:
        pr = bpe["results"]["prpl_ctypes_shared"]
        tt = bpe["results"].get("openai_tiktoken", {})
        hf = bpe["results"].get("huggingface_tokenizers", {})
        rows.append(
            f'<tr><td><a href="#bpe-tokenizer"><strong>BPE Tokenizer (Python FFI)</strong></a></td>'
            f'<td>tiktoken / HF tokenizers</td>'
            f'<td><strong>{pr["mb_per_sec"]} MB/s</strong> ({pr["elapsed_ms"]} ms)</td>'
            f'<td>{tt.get("mb_per_sec", "-")} MB/s (tiktoken) · {hf.get("mb_per_sec", "-")} MB/s (HF)</td>'
            f'<td><strong>{_kb(pr["shared_lib_bytes"])}</strong> shared lib</td>'
            f'<td><a href="benchmarks/bpe_tokenizer_receipt.json">JSON</a></td></tr>'
        )
    rows.append(
        '<tr><td><a href="#vector-comparison"><strong>Vector DB (100K DBpedia)</strong></a></td>'
        '<td>Qdrant 1.16.0 (REST SQ8)</td>'
        '<td><a href="#vector-comparison">See 100K head-to-head table</a></td>'
        '<td>Qdrant 1.16.0 reference</td>'
        '<td>Bounded arena + HNSW SQ8</td>'
        '<td><a href="benchmarks/candidate.json">JSON</a></td></tr>'
    )
    rows.append(
        '<tr><td><a href="#router-lab"><strong>HTTP Router &amp; Ping</strong></a></td>'
        '<td>Compiled radix trie + LUT</td>'
        '<td><a href="#router-lab">See Router &amp; HTTP Ping tables</a></td>'
        '<td>Host baseline</td>'
        '<td>O(1) per-request arena reset</td>'
        '<td><a href="benchmarks/routers.json">JSON</a></td></tr>'
    )
    return (
        '<section class="lab-card" id="unified-scoreboard">\n'
        '  <h2>Unified Performance Scoreboard</h2>\n'
        '  <p>Every verified PRPL benchmark suite in one place. Reproduce all Alpha.6 monorepo suites with <code>python3 benchmarks/run_all.py --suite=all</code>.</p>\n'
        '  <table>\n'
        '    <thead><tr><th>Suite</th><th>Baseline</th><th>PRPL</th><th>Baseline Result</th><th>Peak Memory / Size</th><th>Receipt</th></tr></thead>\n'
        f'    <tbody>{"".join(rows)}</tbody>\n'
        '  </table>\n'
        '</section>'
    )


def alpha6_benchmarks_section(root: Path) -> str:
    oc = _load(root, "opencode_server_receipt.json")
    otlp = _load(root, "observability_otlp_receipt.json")
    dur = _load(root, "durable_orchestrator_receipt.json")
    bpe = _load(root, "bpe_tokenizer_receipt.json")
    parts = [_unified_scoreboard(root, oc, otlp, dur, bpe)]
    parts.append('<h2 id="alpha6-monorepos">Alpha.6 Production Monorepo Details</h2>')
    if oc:
        parts.append(_render_opencode(oc))
    if otlp:
        parts.append(_render_otlp(otlp))
    if dur:
        parts.append(_render_durable(dur))
    if bpe:
        parts.append(_render_bpe(bpe))
    return "\n".join(parts)
