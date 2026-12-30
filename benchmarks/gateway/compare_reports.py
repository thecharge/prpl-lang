"""Replay a fixed, healthy report on three real HTTP/1.1 listeners. No outage rankings."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, closing
from hashlib import sha256
import http.client
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import tempfile
import threading
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SOURCE = ROOT/"examples/gateway/server.prpl"
TEMPLATES = {
    "report.nginx": "6ce56e72adb6e16a409a4a76e356a61a688b5f2868f3c673a38534f3530cd630",
    "report.envoy.yaml": "215880657cd7db9479a1c8cb401863b5d79df8b1b4c0c4b7edd7820607790190",
    "report-origin.mjs": "69a12190157613cbd8416a471e86f160d10e602afa7843c3ca163d1880833389",
}
BINARIES = {
    "nginx": "9272e18d294fa4ed4d6124765d59a1b08f1f4171d46c86be9cff6f2daafa6073",
    "envoy": "1d64506e25c1844f146162ddb2ece7010fa4e784faddb40a079021491f1f03cc",
}
DAILY = "/v1/reports/daily"
PAYLOAD = bytes(range(256))*32
CLIENTS, CALLS, WARM = 8, 512, 16
POLICY = dict(workers=1, clients=CLIENTS, requests=CALLS, warm=WARM, tls=False, access_log=False,
              active_limit=128, upstream_attempts=1, protocol="HTTP/1.1", close=True, method="GET",
              path=DAILY, response_bytes=len(PAYLOAD), digest=sha256(PAYLOAD).hexdigest(),
              window=16384, connect_ms=2000, idle_ms=5000, status=200, media="application/octet-stream")
ENGINES = ["prpl", "nginx", "envoy"]
ORDER = [name for i in range(3) for name in ENGINES[i:]+ENGINES[:i]]


def digest(path):
    with path.open("rb") as stream:
        return sha256(stream.read()).hexdigest()


def inputs():
    files = [SOURCE, SOURCE.with_name("pkg.toml"), Path(__file__).resolve()]
    native = ROOT/"crates/prpl-backend-c11/c_src"
    files += sorted(native.glob("http_*.c"))
    files.extend([native/"cpu_budget.c", ROOT/"crates/prpl-constants/src/http.rs"])
    return {str(file.relative_to(ROOT)): digest(file) for file in files}


TLS_ONLY_SOURCES = frozenset({
    "crates/prpl-backend-c11/c_src/http_tls.c",
    "benchmarks/gateway/compare_reports.py",
    "benchmarks/gateway/evidence.py",
})


def _plaintext_inputs(mapping):
    return {k: v for k, v in mapping.items() if k not in TLS_ONLY_SOURCES}


def require(valid, label):
    if not valid:
        raise ValueError(f"Unmatched report comparison: {label}")


def check_templates(folder):
    for name, expected in TEMPLATES.items():
        require(digest(folder/name) == expected, name)


def configuration(name, port, upstream):
    if name == "prpl":
        return json.dumps(["PRPL_THREADS=1", f"127.0.0.1:{port}", f"127.0.0.1:{upstream}", "127.0.0.1:1"])
    template = HERE/("report.nginx" if name == "nginx" else "report.envoy.yaml")
    return template.read_text().replace("LISTEN_PORT", str(port)).replace("ORIGIN_PORT", str(upstream))


def command(name, binary, config):
    if name == "nginx":
        return [binary, "-p", config.parent, "-e", "stderr", "-c", config]
    if name == "envoy":
        return [binary, "--concurrency", "1", "--disable-hot-restart", "--log-level", "critical", "-c", config]
    return [binary, *json.loads(config.read_text())[1:]]


def fetch(port):
    start = time.monotonic_ns()
    with closing(http.client.HTTPConnection("127.0.0.1", port, timeout=6)) as client:
        client.request("GET", DAILY, headers={"Connection": "close"})
        reply = client.getresponse()
        require(reply.version == 11 and reply.status == 200 and reply.will_close, "status or reuse")
        require(reply.headers.get_all("content-type") == [POLICY["media"]], "media")
        require(reply.headers.get_all("content-length") == [str(len(PAYLOAD))], "length")
        require("Content-Encoding" not in reply.headers and not reply.chunked, "encoding")
        require(reply.read() == PAYLOAD, "response bytes")
    return start, time.monotonic_ns()


def series(port, gate):
    gate.wait(timeout=10)
    return [fetch(port) for _ in range(CALLS//CLIENTS)]


def resources(pid):
    path = Path("/proc")/str(pid)
    stat = (path/"stat").read_text().rsplit(")", 1)[1].split()
    rss = next(row for row in (path/"status").read_text().splitlines() if row.startswith("VmHWM:"))
    return (int(stat[11])+int(stat[12]))/os.sysconf("SC_CLK_TCK"), int(rss.split()[1])


def measure(port, proc, cpu):
    for _ in range(300):
        require(proc.poll() is None, "listener died")
        try:
            fetch(port)
            break
        except ConnectionRefusedError:
            time.sleep(.01)
    else:
        raise TimeoutError("Listener startup failed")
    require(os.sched_getaffinity(proc.pid) == {cpu}, "CPU placement")
    for _ in range(WARM-1):
        fetch(port)
    before, _ = resources(proc.pid)
    gate = threading.Barrier(CLIENTS)
    with ThreadPoolExecutor(CLIENTS) as pool:
        futures = [pool.submit(series, port, gate) for _ in range(CLIENTS)]
        calls = [future.result() for future in futures]
    after, peak = resources(proc.pid)
    start = min(lane[0][0] for lane in calls)
    return dict(cpu_seconds=round(after-before, 6), peak_kib=peak,
                lanes=[[[a-start, b-start] for a, b in lane] for lane in calls])


@contextmanager
def process(cmd, env):
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, env=env) as proc:
        try:
            yield proc
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
                raise


def run(name, binary, base, cpu):
    env = {k: v for k, v in os.environ.items() if not k.startswith(("PRPL_", "GATEWAY_"))}
    with process(["node", HERE/"report-origin.mjs"], env) as origin:
        require(select.select([origin.stdout], [], [], 5)[0], "origin startup")
        upstream = int(origin.stdout.readline())
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        cfg = base/("report.yaml" if name == "envoy" else "report.conf")
        cfg.write_text(configuration(name, port, upstream))
        args = ["taskset", "-c", str(cpu), *command(name, binary, cfg)]
        with process(args, env | dict(PRPL_THREADS="1", PRPL_OTEL_MODE="off")) as proxy:
            result = measure(port, proxy, cpu)
        origin.terminate()
        line = origin.communicate(timeout=6)[0]
        require(origin.returncode == 0, "origin exit")
    return result | dict(engine=name, origin=json.loads(line), policy=POLICY.copy(), port=port,
                         upstream=upstream, configuration=digest(cfg), cpu=cpu)


def summary(lanes):
    require(len(lanes) == CLIENTS, "concurrency")
    elapsed = 0
    durations = []
    for lane in lanes:
        require(len(lane) == CALLS//CLIENTS, "sample count")
        previous = 0
        for start, end in lane:
            require(previous <= start < end, "sample order")
            durations.append(end-start)
            previous = end
        elapsed = max(previous, elapsed)
    require(min(lane[0][0] for lane in lanes) == 0, "sample origin")
    durations.sort()
    percentiles = [round(durations[(CALLS*p+99)//100-1]/1000, 3) for p in (50, 95, 99, 100)]
    return dict(rate=round(CALLS*1e9/elapsed, 2), latency_us=percentiles)


def verify(report):
    check_templates(HERE)
    require(_plaintext_inputs(report["inputs"]) == _plaintext_inputs(inputs()) and report["templates"] == TEMPLATES, "source")
    require(all(report["binaries"][k] == v for k, v in BINARIES.items()), "proxy digest")
    rows = report["runs"]
    require([row["engine"] for row in rows] == ORDER, "rotation")
    for row in rows:
        require(row["policy"] == POLICY and row["cpu"] == rows[0]["cpu"], "policy")
        cfg = configuration(row["engine"], row["port"], row["upstream"])
        require(row["configuration"] == sha256(cfg.encode()).hexdigest(), "configuration")
        require(row["origin"] == dict.fromkeys(["requests", "accepted", "finished", "closed"], CALLS+WARM),
                "origin counts")
        require(row["peak_kib"] > 0 and row["cpu_seconds"] >= 0, "process counters")
        require(row["summary"] == summary(row["lanes"]), "statistics")


def collect(cli, folder):
    check_templates(HERE)
    binaries = dict(nginx=folder/"nginx/usr/sbin/nginx", envoy=folder/"envoy")
    for name, path in binaries.items():
        require(digest(path) == BINARIES[name], name)
    cpu = min(os.sched_getaffinity(0))
    with tempfile.TemporaryDirectory() as work:
        base = Path(work)
        binaries["prpl"] = base/"gateway"
        subprocess.run([cli, "build", SOURCE, "-o", binaries["prpl"]], check=True, timeout=150)
        runs = []
        for name in ORDER:
            result = run(name, binaries[name], base, cpu)
            result["summary"] = summary(result["lanes"])
            print(name, result["summary"], flush=True)
            runs.append(result)
        return dict(inputs=inputs(), templates=TEMPLATES.copy(), compiler=digest(cli),
                    binaries={k: digest(v) for k, v in binaries.items()}, runs=runs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("proxies", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    report = collect(args.cli.resolve(), args.proxies.resolve())
    verify(report)
    with args.output.open("x") as stream:
        json.dump(report, stream, separators=(",", ":"))
        stream.write("\n")


if __name__ == "__main__":
    main()
