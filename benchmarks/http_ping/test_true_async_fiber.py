"""Prove true end-to-end colorless async (S-EXE-3): 20 concurrent sleeping and proxying requests on 1 single thread."""

import concurrent.futures
import http.server
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class SlowUpstream(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        time.sleep(0.15)
        body = b"upstream-ok"
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, fmt, *args):
        pass


def fetch(port, path):
    with socket.create_connection(("127.0.0.1", port), timeout=5.0) as s:
        s.sendall(f"GET {path} HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n".encode())
        out = b""
        while True:
            chunk = s.recv(4096)
            if not chunk:
                break
            out += chunk
        return out


def wait_ready(port):
    deadline = time.monotonic() + 5.0
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                return
        except OSError:
            time.sleep(0.02)


class FastAcceptServer(http.server.ThreadingHTTPServer):
    request_queue_size = 128


def main():
    prpl = sys.argv[1] if len(sys.argv) > 1 else str(ROOT / "target/release/prpl")
    up_port = free_port()
    srv_port = free_port()
    upstream = FastAcceptServer(("127.0.0.1", up_port), SlowUpstream)
    up_thread = threading.Thread(target=upstream.serve_forever, daemon=True)
    up_thread.start()

    src = f'''use `std/http`

fn handle(req: record): record {{
    if req.path == `/sleep` {{
        sleep(150)
        return {{ status: 200, content_type: `text/plain`, body: `slept` }}
    }}
    if req.path == `/proxy` {{
        let r = http.get(`http://127.0.0.1:{up_port}/slow`) or {{ status: 502, body: `err` }}
        return {{ status: r.status, content_type: `text/plain`, body: r.body }}
    }}
    return {{ status: 404, content_type: `text/plain`, body: `missing` }}
}}

export fn main() {{
    let _ = http.serve(`127.0.0.1:{srv_port}`, handle, 0, {{ read_routes: [`GET /sleep`, `GET /proxy`] }}) or exit `serve failed`
}}
'''
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        prog = Path(tmp) / "async_srv.prpl"
        exe = Path(tmp) / "async_srv"
        prog.write_text(src, encoding="utf-8")
        subprocess.run([prpl, "build", "--level", "3", str(prog), "-o", str(exe)], check=True)
        # Pin to 1 single CPU core => prpl_http_worker_count() == 1 worker thread!
        proc = subprocess.Popen(
            ["taskset", "-c", "0", str(exe)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        try:
            wait_ready(srv_port)

            # 1. 20 concurrent /sleep (150 ms each) on 1 SINGLE worker thread!
            # Blocking would take 3,000 ms; true async fibers finish in ~160-250 ms.
            t0 = time.monotonic()
            with concurrent.futures.ThreadPoolExecutor(max_workers=20) as ex:
                results = list(ex.map(lambda _: fetch(srv_port, "/sleep"), range(20)))
            sleep_ms = (time.monotonic() - t0) * 1000.0
            assert all(b"200 OK" in r and b"slept" in r for r in results), results[0]
            assert sleep_ms < 700.0, f"sleep blocked single worker ({sleep_ms:.1f} ms >= 700 ms)"

            # 2. 20 concurrent /proxy (150 ms slow upstream each) on 1 SINGLE worker thread!
            # Blocking would take 3,000 ms; true async fibers finish in ~170-300 ms.
            t1 = time.monotonic()
            with concurrent.futures.ThreadPoolExecutor(max_workers=20) as ex:
                results = list(ex.map(lambda _: fetch(srv_port, "/proxy"), range(20)))
            proxy_ms = (time.monotonic() - t1) * 1000.0
            bad = [r for r in results if not (b"200 OK" in r and b"upstream-ok" in r)]; assert not bad, f"{len(bad)}/20 failed: {bad[0]!r}"
            assert proxy_ms < 700.0, f"http.get blocked single worker ({proxy_ms:.1f} ms >= 700 ms)"

            print(
                f"TRUE ASYNC S-EXE-3 PASSED (1 core M:N): "
                f"20x sleep(150ms) in {sleep_ms:.1f} ms | 20x http.get(150ms) in {proxy_ms:.1f} ms"
            )
        finally:
            proc.terminate()
            proc.wait(timeout=5)

        # 3. Multi-core M:N test (all host CPU cores, 60 concurrent requests + proxy)
        mc_port = free_port()
        mc_prog = Path(tmp) / "mc_srv.prpl"
        mc_exe = Path(tmp) / "mc_srv"
        mc_prog.write_text(src.replace(f"127.0.0.1:{srv_port}", f"127.0.0.1:{mc_port}"), encoding="utf-8")
        subprocess.run([prpl, "build", "--level", "3", "--sanitize", str(mc_prog), "-o", str(mc_exe)], check=True)
        mc_proc = subprocess.Popen([str(mc_exe)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            wait_ready(mc_port)
            t2 = time.monotonic()
            with concurrent.futures.ThreadPoolExecutor(max_workers=40) as ex:
                results = list(ex.map(lambda i: fetch(mc_port, "/sleep" if i % 2 == 0 else "/proxy"), range(40)))
            mc_ms = (time.monotonic() - t2) * 1000.0
            bad = [r for r in results if b"200 OK" not in r]
            assert not bad, f"{len(bad)}/40 failed under multi-core ASan+UBSan: {bad[0]!r}"
            assert mc_ms < 1000.0, f"multi-core async stalled ({mc_ms:.1f} ms)"
            print(f"TRUE ASYNC S-EXE-3 PASSED (multi-core ASan+UBSan): 40x mixed sleep+proxy in {mc_ms:.1f} ms")
        finally:
            mc_proc.terminate()
            mc_proc.wait(timeout=5)
            upstream.shutdown()


if __name__ == "__main__":
    main()
