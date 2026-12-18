"""Measure native HTTP read scaling and trace only the post-ingest search interval."""

import argparse
import concurrent.futures
import contextlib
import hashlib
import http.client
import json
import math
import os
from pathlib import Path
import re
import signal
import socket
import struct
import subprocess
import sys
import threading
import time

POINTS = 512
SEARCHES = 1000
PARALLEL = (16, 100)
ROOT = "/collections/scaling"


def vector(kind, index):
    digest = hashlib.sha256(f"5/{kind}/{index}".encode()).digest()
    return [v / 2147483648 for v in struct.unpack("<5i", digest[:20])]


def truth(points, query):
    def score(i):
        return sum(x * y for x, y in zip(points[i], query)) / math.hypot(*points[i])

    return set(sorted(range(len(points)), key=score, reverse=True)[:10])


def call(client, method, path, data):
    client.request(method, ROOT + path, json.dumps(data), {"Content-Type": "application/json"})
    response = client.getresponse()
    body = json.loads(response.read())
    if response.status != 200 or body["status"] != "ok":
        raise RuntimeError(body)
    return body["result"]


def prepare(client):
    call(client, "PUT", "", {
        "vectors": {"size": 5, "distance": "Cosine"},
        "hnsw_config": {"m": 8, "ef_construct": 32, "full_scan_threshold": 10},
    })
    points = [vector("point", i) for i in range(POINTS)]
    rows = [{"id": i, "vector": v} for i, v in enumerate(points)]
    call(client, "PUT", "/points?wait=false", {"points": rows})
    deadline = time.monotonic() + 60
    while True:
        info = call(client, "GET", "", {})
        if info["status"] == "green" and info["indexed_vectors_count"] == POINTS:
            break
        if time.monotonic() > deadline:
            raise TimeoutError("Incomplete index before search measurements")
        time.sleep(0.01)
    queries = [vector("query", i) for i in range(32)]
    return [(q, truth(points, q)) for q in queries]


def search(client, cases, i):
    q, expected = cases[i % len(cases)]
    data = {"limit": 10, "params": {"exact": False, "hnsw_ef": 64}}
    if i % 2:
        rows = call(client, "POST", "/points/search", dict(data, vector=q))
    else:
        rows = call(client, "POST", "/points/query", dict(data, query={"nearest": q}))["points"]
    if len(rows) != 10 or {row["id"] for row in rows} != expected:
        raise RuntimeError(f"Incorrect top ten for query {i}")


def measure(port, cases, clients):
    clock = []
    barrier = threading.Barrier(clients + 1, action=lambda: clock.append(time.monotonic()), timeout=30)

    def run(worker):
        with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=30)) as client:
            search(client, cases, worker)
            barrier.wait()
            for i in range(worker, SEARCHES, clients):
                search(client, cases, i)

    with concurrent.futures.ThreadPoolExecutor(clients) as pool:
        workers = [pool.submit(run, i) for i in range(clients)]
        barrier.wait()
        for worker in workers:
            worker.result()
        return SEARCHES / (time.monotonic() - clock[0])


def supervise(binary, port):
    # The tracer must be the child's parent under Linux ptrace_scope=1.
    child = subprocess.Popen([binary, "--port", port], stdin=subprocess.DEVNULL)
    print(child.pid, flush=True)
    if sys.stdin.readline().strip() == "trace":
        os.execlp("strace", "strace", "-f", "-c", "-p", str(child.pid))
    child.terminate()
    child.wait(timeout=5)


def traced(pid):
    tasks = list(Path(f"/proc/{pid}/task").glob("*/status"))
    return tasks and all(re.search(r"TracerPid:\s+[1-9]", p.read_text()) for p in tasks)


def trace(proc, pid, client, cases):
    proc.stdin.write("trace\n")
    proc.stdin.flush()
    for _ in range(500):
        if traced(pid):
            break
        if proc.poll() is not None:
            raise RuntimeError(proc.stderr.read())
        time.sleep(0.01)
    else:
        raise RuntimeError("Not all worker threads attached")
    for i in range(SEARCHES):
        search(client, cases, i)
    proc.send_signal(signal.SIGINT)
    proc.wait(timeout=10)
    os.killpg(proc.pid, signal.SIGTERM)
    report = proc.communicate(timeout=10)[1]
    print(report, end="")
    counts = {}
    for line in report.splitlines():
        fields = line.split()
        if len(fields) >= 5 and fields[0][0].isdigit():
            counts[fields[-1]] = int(fields[3])
    maps = sum(counts.get(name, 0) for name in ("mmap", "mmap2", "munmap"))
    if counts.get("sendmsg", 0) + counts.get("sendto", 0) < SEARCHES or maps >= 50:
        raise RuntimeError(f"Missing traffic or excessive mappings: {maps}")
    print(f"searches={SEARCHES} Recall@10=1.0 mmap+munmap={maps}")


def qualify(proc, pid, port):
    cores = sorted(os.sched_getaffinity(pid))
    if len(cores) < 4:
        raise RuntimeError("Require four available cores")
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=90)) as client:
        for _ in range(500):
            try:
                client.connect()
                break
            except ConnectionRefusedError:
                time.sleep(0.01)
        cases = prepare(client)
        for i in range(len(cases)):
            search(client, cases, i)
        rates = {}
        for width in (1, 4):
            for thread in Path(f"/proc/{pid}/task").iterdir():
                os.sched_setaffinity(int(thread.name), cores[:width])
            for clients in PARALLEL:
                rate = measure(port, cases, clients)
                rates[width, clients] = rate
                print(f"cores={width} parallel={clients} RPS={rate:.2f} Recall@10=1.0", flush=True)
        trace(proc, pid, client, cases)
        if any(rates[4, n] <= rates[1, n] for n in PARALLEL):
            raise RuntimeError("No multicore speedup")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("--supervise")
    args = parser.parse_args()
    if args.supervise:
        return supervise(args.binary, args.supervise)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    command = [sys.executable, __file__, args.binary, "--supervise", str(port)]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True, start_new_session=True) as proc:
        try:
            qualify(proc, int(proc.stdout.readline()), port)
        finally:
            with contextlib.suppress(ProcessLookupError):
                os.killpg(proc.pid, signal.SIGTERM)


if __name__ == "__main__":
    main()
