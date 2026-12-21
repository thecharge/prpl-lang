#!/usr/bin/env python3
"""Live multi-session HTTP memory isolation & zero-leak benchmark for PRPL Performance Lab."""

from __future__ import annotations

import concurrent.futures
import json
import os
import socket
import statistics
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def read_proc_rss(pid: int) -> tuple[int, int]:
    rss = hwm = 0
    try:
        for line in Path(f"/proc/{pid}/status").read_text(encoding="utf-8").splitlines():
            if line.startswith("VmRSS:"):
                rss = int(line.split()[1]) * 1024
            elif line.startswith("VmHWM:"):
                hwm = int(line.split()[1]) * 1024
    except OSError:
        pass
    return rss, hwm


def http_json(url: str, method: str = "GET", payload: dict | None = None, token: str | None = None) -> tuple[int, dict]:
    data = json.dumps(payload).encode("utf-8") if payload is not None else None
    headers = {"Content-Type": "application/json"}
    if token:
        headers["x-session-token"] = token
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=5) as resp:
            return resp.status, json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as e:
        return e.code, json.loads(e.read().decode("utf-8") or "{}")


def main() -> None:
    src = ROOT / "examples/web_multi_session/main.prpl"
    with tempfile.TemporaryDirectory(prefix="prpl_ms_bench_") as td:
        bin_path = Path(td) / "web_multi_session_bin"
        subprocess.run(
            ["cargo", "run", "--locked", "-q", "-p", "prpl-cli", "--", "build", "--backend", "c11", "-o", str(bin_path), str(src)],
            cwd=ROOT,
            check=True,
        )
        bin_bytes = bin_path.stat().st_size
        port = free_port()
        base = f"http://127.0.0.1:{port}"
        proc = subprocess.Popen([str(bin_path), f"127.0.0.1:{port}", "0"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            for _ in range(100):
                try:
                    st, _ = http_json(f"{base}/health")
                    if st == 200:
                        break
                except Exception:
                    time.sleep(0.05)

            sessions = []
            for t in ("tenant-eu", "tenant-us", "tenant-ap", "tenant-uk"):
                st, s = http_json(f"{base}/sessions", "POST", {"tenant": t, "budget_kb": 512})
                assert st == 201
                sessions.append(s)

            latencies_ms: list[float] = []
            leaks = 0
            t0 = time.perf_counter()

            def worker(idx: int) -> None:
                nonlocal leaks
                s = sessions[idx % len(sessions)]
                other = sessions[(idx + 1) % len(sessions)]
                t_req = time.perf_counter()
                st, body = http_json(
                    f"{base}/sessions/{s['id']}/work",
                    "POST",
                    {"payload": f"{s['tenant']}-private-{idx}", "rounds": 30, "payload_kb": 16},
                    token=s["token"],
                )
                latencies_ms.append((time.perf_counter() - t_req) * 1000.0)
                assert st == 200 and body.get("ok") is True
                if other["tenant"] in json.dumps(body):
                    leaks += 1

            with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
                list(pool.map(worker, range(400)))
            elapsed = time.perf_counter() - t0

            # Verify cross-session hijack rejection & OOM containment audit
            st_hijack, _ = http_json(f"{base}/sessions/{sessions[0]['id']}", "GET", token=sessions[1]["token"])
            assert st_hijack == 403
            st_audit, audit = http_json(f"{base}/isolation/audit")
            assert st_audit == 200 and audit["prog_a_oom_contained"] is True and audit["prog_b_ok"] is True
            st_h, health = http_json(f"{base}/health")
            assert st_h == 200
            rss, hwm = read_proc_rss(proc.pid)
        finally:
            proc.terminate()
            proc.wait(timeout=5)

    latencies_ms.sort()
    receipt = {
        "suite": "web_multi_session_isolation",
        "requests": 400,
        "concurrent_tenants": 4,
        "cross_session_leaks": leaks,
        "cross_session_hijack_status": st_hijack,
        "oom_contained": True,
        "prpl": {
            "binary_bytes": bin_bytes,
            "throughput_req_per_sec": round(400.0 / elapsed, 1),
            "p50_ms": round(statistics.median(latencies_ms), 3),
            "p95_ms": round(latencies_ms[int(len(latencies_ms) * 0.95)], 3),
            "post_load_arena_bytes": health["mem_used"],
            "os_vm_rss_bytes": rss,
            "os_vm_hwm_peak_rss_bytes": hwm,
        },
    }
    out_path = ROOT / "benchmarks/web_multi_session_receipt.json"
    out_path.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
