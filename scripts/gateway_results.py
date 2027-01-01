"""Show the original and expanded workloads separately, each bound to its inputs."""
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import shutil
import sys
from zipfile import ZipFile

BASE = Path("benchmarks/gateway")
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/BASE))
import compare_reports
import evidence
sys.path.pop(0)

REVIEWED = {
    "samples.zip": "f7a9e51c5ae7728d925a6ae86cd2085abba1e6b106467b7d36b517e754a16e95",
    "comparison.json": "ce45337559733df22a0dbc75a1a0fd01bc89359c7bb659f0c44330176ee7a757",
}
PRESSURE = {
    "soak.json": "63fd40030552b2c69d0fa8d4525fabaa4996ffa4a3dfbccfa3f17692b19d47a3",
    "pressure.json": "871321c283bb4065e6ab32d52beb2ca4efdeae39c85e1c3fde8786c76c095e56",
    "pressure.tar.xz": "8c8237fa8e33cdd9f8cea7e78fd7e2ebcbab16a7d37d1e08b57acf08c7e6f9fb",
}


def pressure_run(root):
    base = root/BASE
    for name, digest in PRESSURE.items():
        if compare_reports.digest(base/"pressure"/name) != digest:
            raise ValueError(f"Unreviewed gateway pressure artifact {name}")
    report = json.loads((base/"pressure/pressure.json").read_text())
    with ZipFile(base/"samples.zip") as archive:
        identity = json.loads(archive.read("identity.json"))
    if report["binary"] != identity["binary"] or report["samples"] != PRESSURE["pressure.tar.xz"]:
        raise ValueError("Gateway pressure binary or sample mismatch")
    extended = json.loads((base/"pressure/soak.json").read_text())
    if extended["binary"] != report["binary"] or extended["sources"] != report["sources"]:
        raise ValueError("Extended gateway run used a different program")
    for name, digest in extended["test_files"].items():
        if compare_reports.digest(base/"pressure"/name) != digest:
            raise ValueError(f"Changed extended run input {name}")
    for name, digest in report["sources"].items():
        if name in compare_reports.TLS_ONLY_SOURCES:
            continue
        if compare_reports.digest(root/name) != digest:
            raise ValueError(f"Changed pressure input {name}")
    return report["runs"], extended["runs"]


def pressure_table(root):
    rows = []
    runs, extended = pressure_run(root)
    total = sum(r["calls"] for run in runs.values() for r in run["failures"])
    repeated = sum(r["repeated"] for run in runs.values() for r in run["failures"])
    worst = max(r["p99_ns"] for r in runs["4"]["failures"])/1e6
    size = (root/BASE/"pressure/pressure.tar.xz").stat().st_size/1048576
    slow = max(r["p100_ns"] for run in extended.values() for r in run["batches"])/1e6
    memory = [run["post_batch"][-1][2] for run in extended.values()]
    for workers, run in runs.items():
        rates = [r["rps"] for r in run["healthy"] if r["clients"] == 50]
        latency = [r["p99_ns"]/1e6 for r in run["healthy"] if r["clients"] == 100]
        outage = [r["offline_rps"] for r in run["failures"]]
        rows.append(f"""<tr><th scope="row">{workers}</th><td>{min(rates):,.0f}–{max(rates):,.0f}</td>
          <td>{min(latency):.3f}–{max(latency):.3f} ms</td><td>{min(outage):,.0f}–{max(outage):,.0f}</td>
          <td>{run["peak_kib"]:,} KiB</td></tr>""")
    return f"""<h3>Can the same gateway serve 100 clients?</h3>
      <p>These runs used the same gateway binary with a Go client and two Go upstreams.
      The earlier lookup run used Node for all three. The change in throughput measures the whole setup.</p>
      <p>Each worker setting ran three batches of 50,000 lookups at each client count.
      The last two columns cover twelve outages at 50 clients and peak sampled memory across the run.</p>
      <table><thead><tr><th>Workers</th><th>50 clients, requests/s</th><th>100 clients, p99</th>
      <th>Offline requests/s</th><th>Live RSS</th></tr></thead><tbody>{''.join(rows)}</tbody></table>
      <p>All {total:,} outage test calls returned the requested item. Both upstreams received {repeated:,} of those calls.
      The offline rate includes only calls started and completed while the primary was down.
      With four workers, the slowest outage batch reached {worst:.3f} ms p99.</p>
      <p><a href="benchmarks/gateway/pressure.json">Trial results and hardware</a> ·
      <a href="benchmarks/gateway/pressure.tar.xz" download>Request logs and memory samples ({size:.1f} MiB)</a></p>
      <p>A longer run stopped the primary 96 times per worker setting.
      The last twenty readings held at {memory[0]:,} KiB with four workers and {memory[1]:,} KiB with eight.
      All replies matched, including a request that took {slow:.1f} ms.</p>
      <p><a href="benchmarks/gateway/soak.json">Longer run, memory readings and per-batch results</a></p>"""


def verified(root):
    path = root/BASE
    files = {name: (path/name).read_bytes() for name in REVIEWED}
    for name, data in files.items():
        if sha256(data).hexdigest() != REVIEWED[name]:
            raise ValueError(f"Unreviewed gateway artifact {name}")
    with ZipFile(BytesIO(files["samples.zip"])) as archive:
        parts = {name: archive.read(name) for name in [*evidence.LOGS, "identity.json"]}
    if parts["gateway.json"] != (path/"gateway.json").read_bytes():
        raise ValueError("Gateway summary differs from the original run")
    report = json.loads(files["comparison.json"])
    compare_reports.verify(report)
    if report["compiler"] != json.loads(parts["identity.json"])["compiler"]:
        raise ValueError("Gateway compiler mismatch")
    original, mixed, stats = evidence.verify(parts)
    return original, mixed, stats, report


def copy_results(root, out):
    folder = out/BASE
    folder.mkdir(exist_ok=True, parents=True)
    for name in [*REVIEWED, *compare_reports.TEMPLATES]:
        shutil.copyfile(root/BASE/name, folder/name)
    for name in PRESSURE:
        shutil.copyfile(root/BASE/"pressure"/name, folder/name)


def timing(name, count, values):
    cells = "".join(f"<td>{value:.3f}</td>" for value in values)
    return f'<tr><th scope="row">{name}</th><td>{count:,}</td>{cells}</tr>'


def table(title, data):
    return f"""<div class="table-scroll" tabindex="0"><table>
    <caption>{title} · milliseconds per request</caption>
    <thead><tr><th scope="col">Traffic</th><th scope="col">Calls</th>
    <th scope="col">Median</th><th scope="col">p95</th><th scope="col">p99</th>
    <th scope="col">Slowest</th></tr></thead><tbody>{data}</tbody></table></div>"""


def original_table(report):
    phases = {"healthy": "Healthy", "before": "Before stop", "loss": "Stopping",
              "outage": "Offline", "restart": "Restarting", "recovery": "Recovered"}
    metrics = dict(healthy=report["healthyLatencyMs"], **report["latencyMs"])
    return table("Original lookup workload", "".join(timing(name, metrics[key]["count"],
                 [metrics[key][q] for q in ("p50", "p95", "p99", "worst")]) for key, name in phases.items()))


def mixed_table(mixed, stats):
    names = dict(weighted="Weighted lookup", transfer="Journal transfer", priority="Priority lookup",
                 events="Event feed", report="32 KiB download")
    return table("Mixed API workload", "".join(timing(name, len(mixed["journal"]), stats["latency"][key])
                                               for key, name in names.items()))


def proxy_table(report):
    lines = []
    for key, name in (("prpl", "PRPL"), ("nginx", "NGINX 1.24.0"), ("envoy", "Envoy 1.40.2")):
        selected = [r for r in report["runs"] if r["engine"] == key]
        cells = "".join(f'<td>{r["summary"]["rate"]:,.0f}</td>' for r in selected)
        peak = max(row["peak_kib"] for row in selected)
        lines.append(f'<tr><th scope="row">{name}</th>{cells}<td>{peak:,}</td></tr>')
    return f"""<details><summary>Compare the same 8 KiB report on three servers</summary>
      <p>Each run used eight clients, one worker and one CPU. The order rotated over three runs.
      Each request opened a fresh connection. All 512 responses per run matched the same bytes.</p>
      <div class="table-scroll" tabindex="0"><table><caption>Healthy downloads per second and peak process memory</caption>
      <thead><tr><th scope="col">Server</th><th scope="col">Run 1</th><th scope="col">Run 2</th>
      <th scope="col">Run 3</th><th scope="col">Peak KiB</th></tr></thead><tbody>{"".join(lines)}</tbody></table></div>
      <p>These short loopback runs include client and backend time. TLS, access logs and retries were off.
      The servers count connections differently near saturation. These measurements cover healthy traffic below the limits.</p>
      <p><a href="benchmarks/gateway/comparison.json">Inspect every timing</a> ·
      <a href="benchmarks/gateway/report.nginx">NGINX configuration</a> ·
      <a href="benchmarks/gateway/report.envoy.yaml">Envoy configuration</a> ·
      <a href="benchmarks/gateway/report-origin.mjs">Report source</a></p></details>"""


def section(root):
    report, mixed, stats, comparison = verified(root)
    return f"""<section class="bench-panel" id="gateway-api">
    <span class="lab-hero-eyebrow">Linux x86-64 · local HTTP</span>
    <h2>Did every lookup survive the outage?</h2>
    <p>The primary stopped while it held item 2000. All 10,000 lookups returned the requested item exactly once.
    The gateway retried {report["retries"]:,} requests. The client saw no duplicate replies.</p>
    <p>With 50 clients, the healthy run served {report["rps"]:,.0f} requests per second.
    That falls short of the 50,000 target. Peak gateway memory was {report["peakKiB"]:,} KiB.
    During {report["outageMs"]:.1f} ms offline, {report["outageSuccesses"]:,} requests started and finished on backup.
    Each row shows how long requests took. The p99 column covers 99 percent of calls.</p>
    {original_table(report)}
    <h3>What changes when clients also write and download?</h3>
    <p>Eight clients completed 320 calls at {stats["rate"]:,.0f} requests per second. Peak gateway memory was {mixed["peak_kib"]:,} KiB.
    Each client repeated the five steps eight times. Both backends stayed online.
    All 64 transfers matched their journal entries. Each event page contained at most 32 selections.</p>
    {mixed_table(mixed, stats)}
    <p>Both runs used four gateway workers. Each mixed request opened a new connection.
    The lookup test reused connections. These rates measure different work.</p>
    {pressure_table(root)}
    {proxy_table(comparison)}
    <p><a href="examples/README.html#gateway">Run the gateway</a> ·
    <a href="benchmarks/gateway/samples.zip">Download both request logs, journal entries and source digests</a></p>
    </section>"""
