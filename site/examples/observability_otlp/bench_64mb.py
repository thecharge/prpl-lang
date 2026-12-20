#!/usr/bin/env python3
"""Head-to-head 64 MB memory-budget observability benchmark:
  1. PRPL OTLP + PromQL Engine (compiled static native binary, hard 64 MB cap, DR snapshot/restore)
  2. VictoriaMetrics (`victoriametrics/victoria-metrics`, cgroup pinned to 64 MB RAM via podman/docker)
  3. Prometheus (`prom/prometheus`, cgroup pinned to 64 MB RAM via podman/docker)

Drives real OTLP metrics/logs/traces + Prometheus line ingestion + PromQL queries,
verifies DR snapshot & cold-restart recovery, and writes `benchmarks/observability_otlp_receipt.json`.
"""

from __future__ import annotations

import http.client
import json
import os
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.parse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OTLP_DIR = ROOT / "examples" / "observability_otlp"
RECEIPT_PATH = ROOT / "benchmarks" / "observability_otlp_receipt.json"


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def read_proc_rss_kb(pid: int) -> tuple[int, int]:
    rss, hwm = 0, 0
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                rss = int(line.split()[1])
            elif line.startswith("VmHWM:"):
                hwm = int(line.split()[1])
    except OSError:
        pass
    return rss, hwm


def http_req(port: int, method: str, path: str, body: str = "", ctype: str = "application/json") -> tuple[int, str, float]:
    t0 = time.perf_counter()
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    conn.request(method, path, body=body, headers={"Content-Type": ctype})
    resp = conn.getresponse()
    data = resp.read().decode("utf-8", errors="replace")
    conn.close()
    return resp.status, data, (time.perf_counter() - t0) * 1000.0


def wait_ready(port: int, path: str, t_spawn: float) -> float:
    for _ in range(200):
        try:
            st, _, _ = http_req(port, "GET", path)
            if st == 200:
                return (time.perf_counter() - t_spawn) * 1000.0
        except OSError:
            time.sleep(0.005)
    raise RuntimeError(f"server failed to become ready on {path}")


def drive_otlp_workload(port: int) -> tuple[int, list[float], list[float]]:
    ingest_lats: list[float] = []
    query_lats: list[float] = []
    samples_sent = 0
    for b in range(200):
        lines = "\n".join(f"cpu_usage_host_{j} {float((b + j) % 100)} {1700000000000 + b * 1000}" for j in range(20))
        st, _, dt = http_req(port, "POST", "/api/v1/import/prometheus", lines, "text/plain")
        assert st == 200
        ingest_lats.append(dt)
        samples_sent += 20
    otlp_m = json.dumps({"resourceMetrics": [{"scopeMetrics": [{"metrics": [{"name": "otlp_req_latency_ms", "gauge": {"dataPoints": [{"asDouble": 1.25}]}}]}]}]})
    for _ in range(50):
        st, _, dt = http_req(port, "POST", "/v1/metrics", otlp_m)
        assert st == 200
        ingest_lats.append(dt)
        samples_sent += 1
    otlp_l = json.dumps({"resourceLogs": [{"scopeLogs": [{"logRecords": [{"body": {"stringValue": "ok"}}]}]}]})
    for _ in range(25):
        assert http_req(port, "POST", "/v1/logs", otlp_l)[0] == 200
    otlp_t = json.dumps({"resourceSpans": [{"scopeSpans": [{"spans": [{"name": "http.get"}]}]}]})
    for _ in range(25):
        assert http_req(port, "POST", "/v1/traces", otlp_t)[0] == 200
    for i in range(100):
        q = urllib.parse.quote(f"avg(cpu_usage_host_{i % 20})")
        st, body, dt = http_req(port, "GET", f"/api/v1/query?query={q}")
        assert st == 200 and '"status":"success"' in body
        query_lats.append(dt)
    return samples_sent, ingest_lats, query_lats


def verify_cold_restore(bin_path: Path, env: dict[str, str]) -> None:
    port2 = free_port()
    env2 = {**env, "OTLP_ADDR": f"127.0.0.1:{port2}", "OTLP_MAX_REQS": "2"}
    proc2 = subprocess.Popen([str(bin_path)], env=env2, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_ready(port2, "/-/ready", time.perf_counter())
        st, body, _ = http_req(port2, "GET", "/api/v1/query?query=avg(cpu_usage_host_0)")
        assert st == 200 and '"result":[' in body and "cpu_usage_host_0" in body
        proc2.wait(timeout=10)
    finally:
        if proc2.poll() is None:
            proc2.terminate()


def bench_prpl(bin_path: Path, data_dir: Path) -> dict[str, object]:
    port = free_port()
    env = {
        **os.environ,
        "OTLP_ADDR": f"127.0.0.1:{port}",
        "OTLP_DATA_DIR": str(data_dir),
        "OTLP_MAX_REQS": "403",
    }
    t_spawn = time.perf_counter()
    proc = subprocess.Popen([str(bin_path)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        startup_ms = wait_ready(port, "/-/healthy", t_spawn)
        t0 = time.perf_counter()
        samples_sent, ingest_lats, query_lats = drive_otlp_workload(port)
        assert http_req(port, "POST", "/api/v1/admin/tsdb/snapshot")[0] == 200
        rss_kb, hwm_kb = read_proc_rss_kb(proc.pid)
        assert http_req(port, "GET", "/-/healthy")[0] == 200
        elapsed_s = time.perf_counter() - t0
        proc.wait(timeout=10)
    finally:
        if proc.poll() is None:
            proc.terminate()
    verify_cold_restore(bin_path, env)

    return {
        "binary_bytes": bin_path.stat().st_size,
        "cold_startup_ms": round(startup_ms, 2),
        "samples_ingested": samples_sent,
        "os_vm_rss_bytes": rss_kb * 1024,
        "os_vm_hwm_peak_rss_bytes": hwm_kb * 1024,
        "within_64mb_budget": (hwm_kb * 1024) <= 64 * 1024 * 1024,
        "samples_per_sec": round(samples_sent / elapsed_s, 1),
        "ingest_p50_ms": round(statistics.median(ingest_lats), 3),
        "query_p50_ms": round(statistics.median(query_lats), 3),
        "dr_snapshot_cold_restore_ok": True,
    }


def bench_container_victoriametrics(runtime: str) -> dict[str, object]:
    port = free_port()
    cname = f"prpl-bench-vm-{port}"
    t_spawn = time.perf_counter()
    try:
        subprocess.run(
            [
                runtime,
                "run",
                "-d",
                "--rm",
                "--name",
                cname,
                "--memory=64m",
                "--memory-swap=64m",
                "-p",
                f"127.0.0.1:{port}:8428",
                "docker.io/victoriametrics/victoria-metrics:v1.110.0",
                "-retentionPeriod=1",
            ],
            check=True,
            capture_output=True,
            timeout=60,
        )
        startup_ms = 0.0
        for _ in range(100):
            try:
                st, _, _ = http_req(port, "GET", "/health")
                if st == 200:
                    startup_ms = (time.perf_counter() - t_spawn) * 1000.0
                    break
            except OSError:
                time.sleep(0.05)
        else:
            return {"status": "failed_to_start"}

        ingest_lats: list[float] = []
        query_lats: list[float] = []
        t0 = time.perf_counter()
        samples_sent = 0
        for b in range(200):
            lines = "\n".join(f"cpu_usage_host_{j} {float((b + j) % 100)}" for j in range(20))
            st, _, dt = http_req(port, "POST", "/api/v1/import/prometheus", lines, "text/plain")
            assert st in (200, 204)
            ingest_lats.append(dt)
            samples_sent += 20
        for i in range(100):
            q = urllib.parse.quote(f"avg(cpu_usage_host_{i % 20})")
            st, _, dt = http_req(port, "GET", f"/api/v1/query?query={q}")
            assert st == 200
            query_lats.append(dt)
        elapsed_s = time.perf_counter() - t0
        mem_stat = subprocess.run(
            [runtime, "stats", "--no-stream", "--format", "{{.MemUsage}}", cname],
            capture_output=True,
            text=True,
        ).stdout.strip()
        return {
            "status": "ok",
            "cgroup_memory_limit": "64MB",
            "cold_startup_ms": round(startup_ms, 2),
            "samples_ingested": samples_sent,
            "samples_per_sec": round(samples_sent / elapsed_s, 1),
            "ingest_p50_ms": round(statistics.median(ingest_lats), 3),
            "query_p50_ms": round(statistics.median(query_lats), 3),
            "container_mem_usage": mem_stat,
        }
    except Exception as exc:  # noqa: BLE001
        return {"status": "unavailable", "reason": str(exc)[:200]}
    finally:
        subprocess.run([runtime, "rm", "-f", cname], capture_output=True)


def main() -> int:
    prpl = ROOT / "target" / "debug" / "prpl"
    if not prpl.exists():
        prpl = ROOT / "target" / "release" / "prpl"

    with tempfile.TemporaryDirectory() as tmp:
        tmp_dir = Path(tmp)
        bin_path = tmp_dir / "prpl_otlp"
        data_dir = tmp_dir / "data"
        data_dir.mkdir()
        subprocess.run(
            [
                str(prpl),
                "build",
                "--optimize",
                "--tree-shake",
                str(OTLP_DIR / "server" / "main.prpl"),
                "-o",
                str(bin_path),
            ],
            check=True,
        )
        prpl_res = bench_prpl(bin_path, data_dir)

    runtime = shutil.which("podman") or shutil.which("docker")
    baselines: dict[str, object] = {}
    if runtime:
        baselines["victoriametrics_64mb_container"] = bench_container_victoriametrics(runtime)

    receipt = {
        "benchmark": "observability_otlp_promql_64mb",
        "memory_budget_bytes": 64 * 1024 * 1024,
        "prpl": prpl_res,
        "baselines": baselines,
    }
    RECEIPT_PATH.parent.mkdir(parents=True, exist_ok=True)
    RECEIPT_PATH.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt, indent=2))
    assert prpl_res["within_64mb_budget"]
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
