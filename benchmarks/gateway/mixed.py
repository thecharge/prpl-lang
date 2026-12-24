"""Exercise five gateway routes together, including journal entries and binary reports."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing, contextmanager
import http.client
from hashlib import sha256
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time

from compare_reports import require, resources, digest, DAILY

CLIENTS, ROUNDS = 8, 8
BODY = bytes(range(256))*128
KINDS = ["weighted", "transfer", "priority", "events", "report"]


def specs(index):
    payload = json.dumps(dict(source=17, destination=22, amount=100+index))
    return [
        (f"/v1/transactions/{index}?unit=EUR", None, {}),
        ("/v1/transfers", payload, {"Content-Type": "application/json", "Idempotency-Key": f"order-{index}"}),
        (f"/v1/priority/{index}", None, {}),
        ("/v1/events", None, {}),
        (DAILY, None, {}),
    ]


def request(port, path, body=None, headers=None):
    with closing(http.client.HTTPConnection("127.0.0.1", port, timeout=8)) as client:
        start = time.monotonic_ns()
        client.request("POST" if body else "GET", path, body, headers or {})
        response = client.getresponse()
        data = response.read()
        end = time.monotonic_ns()
        media = response.getheader("Content-Type")
        if path == DAILY:
            value = sha256(data).hexdigest()
        elif path == "/v1/events":
            value = data.decode()
        else:
            value = json.loads(data)
        return dict(start=start, end=end, status=response.status, media=media, value=value,
                    upstream=response.getheader("x-gateway-upstream"), path=path)


@contextmanager
def serve(binary, *args):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    addr = f"127.0.0.1:{port}"
    listen = addr if binary.name == "gateway" else str(port)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GATEWAY_", "PRPL_"))}
    with subprocess.Popen([binary, listen, *args], env=env | dict(PRPL_THREADS="4", PRPL_OTEL_MODE="off")) as proc:
        try:
            for _ in range(300):
                require(proc.poll() is None, "failed to listen")
                try:
                    health = request(port, "/health")
                    require(health["value"]["status"] == "ok", "health check")
                    break
                except ConnectionRefusedError:
                    time.sleep(.01)
            else:
                raise TimeoutError("Server startup timeout")
            yield addr, port, proc.pid
        finally:
            proc.terminate()
            try:
                require(proc.wait(timeout=9) == 0, "graceful exit")
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
                raise


def client(port, lane, barrier):
    barrier.wait(timeout=10)
    calls = []
    for position in range(ROUNDS):
        index = position*CLIENTS + lane
        for kind, args in zip(KINDS, specs(index), strict=True):
            calls.append(request(port, *args) | dict(kind=kind, index=index))
    return calls


def measure(work, primary, backup, journal):
    with serve(work/"gateway", primary, backup) as (_, port, pid):
        require(request(port, "/ready")["status"] == 200, "readiness")
        before, _ = resources(pid)
        gate = threading.Barrier(CLIENTS)
        with ThreadPoolExecutor(CLIENTS) as pool:
            jobs = [pool.submit(client, port, i, gate) for i in range(CLIENTS)]
            rows = [item for job in jobs for item in job.result()]
        after, peak = resources(pid)
    effects = {p.name: json.loads(p.read_bytes()) for p in journal.iterdir()}
    return dict(rows=rows, journal=effects, cpu_seconds=round(after-before, 6), peak_kib=peak,
                clients=CLIENTS, rounds=ROUNDS, workers=4, tracing=False, tls=False,
                binary=digest(work/"gateway"), service=digest(work/"upstream"))


def record(work):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        journal = root/"journal"
        journal.mkdir()
        (root/"daily.bin").write_bytes(BODY)
        with serve(work/"upstream", journal, root) as (primary, _, _):
            with serve(work/"upstream", "", root) as (backup, _, _):
                return measure(work, primary, backup, journal)


if __name__ == "__main__":
    path = Path(sys.argv[1]).resolve()
    result = record(path)
    with (path/"mixed.json").open("x") as output:
        json.dump(result, output, separators=(",", ":"))
        output.write("\n")
