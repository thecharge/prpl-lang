"""Exercise partial request and response I/O on one compiled application worker."""
from contextlib import contextmanager
import http.client
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import MagicMock, patch

from test_http_admission import connect, free_port, wait_for_cutoff

ROOT = Path(__file__).resolve().parents[2]
ECHO = """use `std/http`
use `std/mem`

fn echo(req: record): record {
    return { status: 200, content_type: `text/plain`, body: req.body }
}

fn main(args: text[]) {
    let port = args.get(0) or exit `port required`
    let count = mem.limit(8<MB>) {
        return http.serve(`127.0.0.1:{port}`, echo, 0, { max_body_bytes: 2<MB> })
    } or exit `server failed`
    print(count)
}
"""
PREFIX = b'{"batch":{"vectors":[[1,2]]}'
JSON = PREFIX + b'}'
BLOCK = b"abcdefgh" * 98304


def request(size, close=False):
    mode = "close" if close else "keep-alive"
    return (f"POST / HTTP/1.1\r\nHost: local\r\nConnection: {mode}\r\n"
            f"Content-Length: {size}\r\n\r\n").encode()


def observe_credit(source):
    # Neither handler keeps application state. All shared request credit must return at idle.
    checks = [
        ("prpl_credit = &server->available;\n    prpl_depth = server->depth;\n    prpl_http_clients",
         "prpl_credit = &server->available;\n    opening_credit = atomic_load(prpl_credit);\n"
         "    prpl_depth = server->depth;\n    prpl_http_clients"),
        ("prpl_http_forget(set->pending[idx]);",
         "prpl_http_forget(set->pending[idx]);\n"
         "    if (set->count == 1) assert(opening_credit == atomic_load(prpl_credit));"),
        ("prpl_http_wake(server);\n    prpl_credit = NULL;\n    prpl_client_pool_clear();",
         "prpl_http_wake(server);\n    assert(opening_credit == atomic_load(prpl_credit));\n"
         "    prpl_credit = NULL;\n    prpl_client_pool_clear();"),
    ]
    for before, after in checks:
        if source.count(before) != 1:
            raise ValueError(before)
        source = source.replace(before, after)
    return source.replace("static void prpl_http_forget(",
                          "#include <assert.h>\nstatic PRPL_TLS int64_t opening_credit;\n"
                          "static void prpl_http_forget(")


def build(cli, source, binary):
    code = binary.with_suffix(".c")
    subprocess.run([cli, "build", "--emit-c", source, "-o", code], check=True, timeout=60)
    code.write_text(observe_credit(code.read_text()))
    flags = ["-O2"]
    if os.getenv("PRPL_FLOW_SAN") == "1":
        flags = ["-O1", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-no-pie"]
    wrapper = Path(__file__).with_name("http_short_write.c")
    subprocess.run(["gcc", "-std=c11", "-UNDEBUG", *flags, code, wrapper, "-Wl,--wrap=sendmsg",
                    "-lm", "-pthread", "-o", binary],
                   check=True, timeout=120)


@unittest.skipUnless(sys.platform.startswith("linux") and os.uname().machine in ("x86_64", "aarch64"),
                     "requires epoll with the native fiber scheduler")
class Cutoff(unittest.TestCase):
    def test_reset_alone_never_proves_cutoff(self):
        with patch.object(socket, "create_connection", side_effect=ConnectionResetError):
            with self.assertRaisesRegex(AssertionError, "consistently refuse"):
                wait_for_cutoff(1, time.monotonic() + .06)
        steps = [ConnectionResetError, MagicMock(), ConnectionRefusedError, ConnectionRefusedError]
        with patch.object(socket, "create_connection", side_effect=steps) as calls:
            wait_for_cutoff(1, time.monotonic() + 1)
            self.assertEqual(calls.call_count, 4)
        with patch.object(socket, "create_connection", side_effect=[ConnectionRefusedError, MagicMock()]):
            with self.assertRaisesRegex(AssertionError, "reopened"):
                wait_for_cutoff(1, time.monotonic() + 1)


class Flow(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        root = Path(temp.name)
        cls.echo = root / "echo"
        cls.ingest = root / "ingest"
        source = root / "echo.prpl"
        (root / "pkg.toml").write_bytes((ROOT / "benchmarks/vector_db/pkg.toml").read_bytes())
        source.write_text(ECHO)
        build(cls.cli, source, cls.echo)
        build(cls.cli, ROOT / "benchmarks/vector_db/ingest.prpl", cls.ingest)

    @contextmanager
    def running(self, binary):
        self.port = free_port()
        env = dict(os.environ, PRPL_THREADS="1")
        with subprocess.Popen([binary, str(self.port)], stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, env=env) as server:
            self.server = server
            try:
                with connect(self.port):
                    pass
                yield
            finally:
                server.terminate()
                output, err = server.communicate(timeout=10)
                self.assertEqual(server.returncode, 0, err)
                self.assertFalse(err, err)
                self.total = int(output)

    def ready(self, data=b"ok"):
        with connect(self.port) as client:
            client.settimeout(1.0)
            client.sendall(request(len(data), True) + data)
            with http.client.HTTPResponse(client) as response:
                response.begin()
                self.assertEqual(response.status, 200)
                body = response.read()
                if data == JSON:
                    self.assertEqual(json.loads(body), {"rows": 1, "dimensions": 2, "checksum": 3})
                else:
                    self.assertEqual(body, data)

    def test_deadline(self):
        with self.running(self.echo), connect(self.port) as slow, connect(self.port) as head:
            start = time.monotonic()
            slow.sendall(request(len(BLOCK)) + b"a")
            head.sendall(b"POST / HTTP/1.1\r\nHost: ")
            for _ in range(4):
                time.sleep(.8)
                self.ready()
                slow.sendall(b"b")
                head.sendall(b"x")
            slow.settimeout(3)
            head.settimeout(3)
            self.assertIn(slow.recv(80).split(b" ")[1:2], ([], [b"400"], [b"408"]))
            self.assertEqual(head.recv(1), b"")
            self.assertTrue(4.5 <= time.monotonic() - start < 6.5)
            self.ready()
        self.assertEqual(self.total, 5)

    def test_partial_write(self):
        with self.running(self.echo):
            for i in range(12):
                with connect(self.port) as client:
                    extra = request(2, True) + b"ok"
                    client.sendall(request(len(BLOCK)) + BLOCK + extra)
                    self.assertEqual(client.recv(4, socket.MSG_PEEK), b"HTTP")
                    self.ready()
                    if i % 4:
                        continue
                    with client.makefile("rb") as reader:
                        for expected in [BLOCK, b"ok"]:
                            self.assertIn(b"200", reader.readline())
                            headers = http.client.parse_headers(reader)
                            self.assertEqual(int(headers["Content-Length"]), len(expected))
                            self.assertEqual(reader.read(len(expected)), expected)
                        self.assertEqual(reader.read(1), b"")
            self.ready()

    def test_drain_admitted(self):
        with self.running(self.echo), connect(self.port) as head, connect(self.port) as body:
            head.sendall(request(4)[:-2])
            body.sendall(request(len(BLOCK)) + BLOCK[:65536])
            self.ready()
            self.server.terminate()
            wait_for_cutoff(self.port, time.monotonic() + 2)
            for client, rest, expected in [(head, b"\r\ndone", b"done"), (body, BLOCK[65536:], BLOCK)]:
                client.settimeout(3)
                client.sendall(rest)
                with http.client.HTTPResponse(client) as response:
                    response.begin()
                    self.assertEqual(response.status, 200)
                    self.assertEqual(response.read(), expected)
                self.assertEqual(client.recv(1), b"")
            self.assertEqual(self.server.wait(timeout=2), 0)
        self.assertEqual(self.total, 3)

    def test_drain_committed(self):
        with self.running(self.echo), connect(self.port) as client, connect(self.port) as stalled:
            stalled.sendall(request(len(BLOCK)) + BLOCK)
            self.assertEqual(stalled.recv(4, socket.MSG_PEEK), b"HTTP")
            client.sendall(request(len(BLOCK)) + BLOCK)
            self.assertEqual(client.recv(4, socket.MSG_PEEK), b"HTTP")
            start = time.monotonic()
            self.server.terminate()
            with http.client.HTTPResponse(client) as response:
                response.begin()
                self.assertEqual(response.status, 200)
                self.assertEqual(response.read(), BLOCK)
            self.assertEqual(self.server.wait(timeout=6), 0)
            self.assertLess(time.monotonic() - start, 6.5)
        self.assertEqual(self.total, 2)

    def test_cancel_stream(self):
        with self.running(self.ingest):
            for _ in range(12):
                with connect(self.port) as client:
                    client.sendall(request(10_000_000) + PREFIX + b" " * 65536)
                    time.sleep(.02)
                    self.ready(JSON)
            data = PREFIX + b" " * 65536 + b"}"
            with connect(self.port) as client:
                client.sendall(request(len(data), True) + data[:24000])
                self.ready(JSON)
                client.sendall(data[24000:])
                with http.client.HTTPResponse(client) as response:
                    response.begin()
                    self.assertEqual(response.status, 200)
                    self.assertEqual(json.loads(response.read())["checksum"], 3)
        self.assertEqual(self.total, 14)


if __name__ == "__main__":
    Flow.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
