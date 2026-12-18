"""Verify non-blocking async epoll HTTP header reads under 50 stalled slowloris clients."""

import os
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def main():
    prpl = sys.argv[1] if len(sys.argv) > 1 else str(ROOT / "target/release/prpl")
    port = free_port()
    src = f'''use "std/http"

fn handle(req: record): record {{
    return {{ status: 200, content_type: "text/plain", body: "ok" }}
}}

export fn main() {{
    let _ = http.serve("127.0.0.1:{port}", handle, 0, {{ read_routes: ["GET /ping"] }}) or exit "serve failed"
}}
'''
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        prog = Path(tmp) / "server.prpl"
        exe = Path(tmp) / "server"
        prog.write_text(src, encoding="utf-8")
        subprocess.run([prpl, "build", "--level", "3", str(prog), "-o", str(exe)], check=True)
        proc = subprocess.Popen([str(exe)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        slow_sockets = []
        try:
            # Wait for listener readiness
            deadline = time.monotonic() + 5.0
            while time.monotonic() < deadline:
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                        break
                except OSError:
                    time.sleep(0.02)

            # Open 50 stalled slowloris clients sending only partial HTTP headers
            for _ in range(50):
                s = socket.create_connection(("127.0.0.1", port), timeout=1.0)
                s.sendall(b"GET /ping HTTP/1.1\r\nHost: local")
                slow_sockets.append(s)

            # Fire 100 complete HTTP requests while all 50 slow clients stay stalled
            started = time.monotonic()
            with socket.create_connection(("127.0.0.1", port), timeout=2.0) as fast:
                for _ in range(100):
                    fast.sendall(b"GET /ping HTTP/1.1\r\nHost: local\r\n\r\n")
                    data = b""
                    while b"\r\n\r\n" not in data or not data.endswith(b"ok"):
                        chunk = fast.recv(4096)
                        assert chunk, "unexpected EOF on fast client"
                        data += chunk
                    assert b"200 OK" in data, f"unexpected response: {data!r}"
            elapsed_ms = (time.monotonic() - started) * 1000.0
            assert elapsed_ms < 500.0, f"slowloris blocked event loop ({elapsed_ms:.1f} ms)"

            # Finish one slow client's header and verify it resumes and gets 200 OK
            slow_sockets[0].sendall(b"\r\n\r\n")
            resumed = slow_sockets[0].recv(4096)
            assert b"200 OK" in resumed and b"ok" in resumed, f"slow client failed to resume: {resumed!r}"
            print(f"Async epoll non-blocking test passed: 100 requests in {elapsed_ms:.1f} ms under 50 stalled slowloris clients + resumed slow client.")
        finally:
            for s in slow_sockets:
                s.close()
            proc.terminate()
            proc.wait(timeout=5)


if __name__ == "__main__":
    main()
