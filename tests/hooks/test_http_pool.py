"""Compare live VM and compiled client reuse with server-side accept counts."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from contextlib import ExitStack
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
import unittest


PROGRAM = """use `std/http`

fn main(args: text[]) {
    let base = args.get(0) or exit `URL required`
    let a = http.get(`{base}/a`) or exit `GET`
    let b = http.post(`{base}/b`, `one`) or exit `POST`
    let c = http.put(`{base}/c`, `two`) or exit `PUT`
    let d = http.delete(`{base}/d`) or exit `DELETE`
    let e = http.request({ method: `PATCH`, url: `{base}/e`, body: `three` }) or exit `PATCH`
    print(a.body, b.body, c.body, d.body, e.body)
    print(is_err(http.post(`{base}/commit`, `posted`)))
    let f = http.fetch(`{base}/fresh`) or exit `recovery`
    print(f.body)
    print(is_err(http.fetch(`{base}/commit`, { method: `PATCH`, body: `patched` })))
    let g = http.get(`{base}/close`) or exit `close`
    print(g.body)
    print(is_err(http.get(`{base}/partial`)))
    let last = http.get(`{base}/again`) or exit `again`
    print(last.body)
    check_frames(base)
}

fn check_frames(base: text) {
    let split = http.get(`{base}/split`) or exit `chunked`
    print(split.body)
    let empty = http.get(`{base}/empty`) or exit `no content`
    print(empty.status)
    let final_reply = http.get(`{base}/end?q=a%2Bb&n=2`) or exit `after chunks`
    print(final_reply.body)
    let expiry = http.get(`{base}/expiry`) or exit `expired`
    let resumed = http.get(`{base}/resumed`) or exit `resumed`
    print(expiry.body, resumed.body)
    print(is_err(http.fetch(`{base}/stall`, { timeout_ms: 150 })))
    let recovered = http.get(`{base}/recovered`) or exit `recovered`
    print(recovered.body)
}
"""


class Probe(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def setup(self):
        super().setup()
        self.server.connections += 1
        self.serial = self.server.connections

    def log_message(self, *_):
        pass

    def do_GET(self):
        self.server.versions.add(self.request_version)
        data = self.rfile.read(int(self.headers.get("content-length", 0)))
        self.server.arrivals.append((self.serial, self.command, self.path, data))
        if self.path == "/expiry":
            self.close_connection = True
        if self.path == "/stall" and self.server.recovered.wait(1.5):
            return
        if self.path == "/recovered":
            self.server.recovered.set()
        if self.path == "/commit":
            self.close_connection = True
            return
        if self.path == "/empty":
            self.send_response(204)
            self.end_headers()
            return
        if self.path == "/split":
            self.send_response(200)
            self.send_header("Transfer-Encoding", "Chunked")
            self.end_headers()
            self.wfile.write(b"6\r\nx0\r\n\r\n")
            time.sleep(.02)
            self.wfile.write(b"\r\n1\r\n\xe2\r\n2\r\n\x82\xac\r\n0\r\nX-Test: done\r\n\r\n")
            return
        payload = self.path[1:].encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(payload) + int(self.path == "/partial")))
        if self.path in ("/close", "/partial"):
            self.send_header("Connection", "close")
            self.close_connection = True
        self.end_headers()
        self.wfile.write(payload)

    do_POST = do_PUT = do_DELETE = do_PATCH = do_GET


class Boundary(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def do_GET(self):
        mode, size = self.path[1:].split("/")
        count = int(size)
        if count > 1048576:
            self.close_connection = True
        self.send_response(200)
        if mode == "fixed":
            self.send_header("Content-Length", size)
        elif mode == "chunked":
            self.send_header("Transfer-Encoding", "chunked")
        else:
            self.send_header("Connection", "close")
            self.close_connection = True
        self.end_headers()
        try:
            if mode == "chunked":
                for n in (count // 2, count - count // 2):
                    self.wfile.write(f"{n:x}\r\n".encode() + b"x" * n + b"\r\n")
                self.wfile.write(b"0\r\n\r\n")
            else:
                self.wfile.write(b"x" * count)
        except (BrokenPipeError, ConnectionResetError):
            # The declared body can exceed the limit before the receiver reads its bytes.
            self.close_connection = True


class Connections(unittest.TestCase):
    def test_hot_destination_replaces_least_recently_used_idle_connection(self):
        for backend in [["--vm"], []]:
            with self.subTest(backend=backend), ExitStack() as stack:
                root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
                servers = [self.start_listener(stack) for _ in range(9)]
                # Touch zero before filling the ninth slot. Only one should be evicted.
                sequence = [*range(8), 0, 8, 8, 0, 1]
                program = "use `std/http`\n"
                for i, index in enumerate(sequence):
                    base = f"http://127.0.0.1:{servers[index].server_port}"
                    program += f"let r{i} = http.get(`{base}/{i}`) or exit `missing`\nprint(r{i}.body)\n"
                (root/"main.prpl").write_text(program)
                (root/"pkg.toml").write_text('[package]\nname="pool"\nversion="1.0.0"\nlevel=2\n'
                                             '[capabilities]\nnet=true\n')
                run = subprocess.run([self.cli, "run", *backend, "main.prpl"], cwd=root, text=True,
                                     capture_output=True, timeout=60)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertEqual(run.stdout.splitlines(), list(map(str, range(len(sequence)))))
                self.assertEqual([server.connections for server in servers], [1, 2, 1, 1, 1, 1, 1, 1, 1])

    @staticmethod
    def start_listener(stack):
        server = stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Probe))
        server.arrivals = []
        server.versions = set()
        server.connections = 0
        thread = threading.Thread(target=server.serve_forever, args=(.02,))
        thread.start()
        stack.callback(thread.join)
        stack.callback(server.shutdown)
        return server

    def test_body_limit_excludes_headers_and_chunk_framing(self):
        with tempfile.TemporaryDirectory() as work, ThreadingHTTPServer(("127.0.0.1", 0), Boundary) as server:
            base = f"http://127.0.0.1:{server.server_port}"
            program = "use `std/http`\nuse `std/text`\n"
            for mode in ("fixed", "chunked", "close"):
                program += f"""let {mode}_full = http.get(`{base}/{mode}/1048576`) or exit `full`
print(text.byte_len({mode}_full.body))
print(is_err(http.get(`{base}/{mode}/1048577`)))
let {mode}_next = http.get(`{base}/{mode}/64`) or exit `recovery`
print(text.byte_len({mode}_next.body))
"""
            root = Path(work)
            (root / "main.prpl").write_text(program)
            (root / "pkg.toml").write_text('[package]\nname="bounds"\nversion="1.0.0"\nlevel=2\n'
                                           '[capabilities]\nnet=true\n')
            thread = threading.Thread(target=server.serve_forever, args=(.02,))
            thread.start()
            try:
                for backend in [["--vm"], []]:
                    with self.subTest(backend=backend):
                        run = subprocess.run([self.cli, "run", *backend, "main.prpl"], text=True,
                                             capture_output=True, timeout=60, cwd=root)
                        self.assertEqual(run.returncode, 0, run.stderr)
                        self.assertEqual(run.stdout.splitlines(), ["1048576", "true", "64"] * 3)
            finally:
                server.shutdown()
                thread.join()

    def test_pool(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "main.prpl").write_text(PROGRAM)
            (root / "pkg.toml").write_text('[package]\nname="pool"\nversion="1.0.0"\nlevel=2\n'
                                           '[capabilities]\nnet=true\n')
            for backend in [["--vm"], []]:
                with self.subTest(backend=backend), ThreadingHTTPServer(("127.0.0.1", 0), Probe) as server:
                    server.arrivals = []
                    server.recovered = threading.Event()
                    server.versions = set()
                    server.connections = 0
                    thread = threading.Thread(target=server.serve_forever, args=(.02,))
                    thread.start()
                    try:
                        base = f"http://127.0.0.1:{server.server_port}"
                        run = subprocess.run([self.cli, "run", *backend, "main.prpl", "--", base],
                                             text=True, capture_output=True, timeout=60, cwd=root)
                    finally:
                        server.shutdown()
                        thread.join()
                    self.assertEqual(run.returncode, 0, run.stderr)
                    self.assertEqual(run.stdout.splitlines(),
                                     ["a b c d e", "true", "fresh", "true", "close", "true", "again",
                                      "x0", "", "€", "204", "end?q=a%2Bb&n=2",
                                      "expiry resumed", "true", "recovered"])
                    self.assertEqual(server.versions, {"HTTP/1.1"})
                    self.assertEqual(server.connections, 7)
                    self.assertEqual(server.arrivals, [
                        (1, "GET", "/a", b""), (1, "POST", "/b", b"one"),
                        (1, "PUT", "/c", b"two"), (1, "DELETE", "/d", b""),
                        (1, "PATCH", "/e", b"three"), (1, "POST", "/commit", b"posted"),
                        (2, "GET", "/fresh", b""), (2, "PATCH", "/commit", b"patched"),
                        (3, "GET", "/close", b""), (4, "GET", "/partial", b""),
                        (5, "GET", "/again", b""), (5, "GET", "/split", b""),
                        (5, "GET", "/empty", b""), (5, "GET", "/end?q=a%2Bb&n=2", b""),
                        (5, "GET", "/expiry", b""), (6, "GET", "/resumed", b""),
                        (6, "GET", "/stall", b""), (7, "GET", "/recovered", b"")])


if __name__ == "__main__":
    Connections.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
