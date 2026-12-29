"""Gate real HTTP requests at the generated application's POSIX state lock."""
from contextlib import contextmanager
import http.client
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
import time
import unittest


SOURCE = Path(__file__).resolve().parents[1] / "language/native_typed_routes/main.prpl"
WRAPPER = Path(__file__).with_name("http_locks.c").resolve()


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def wait_for_cutoff(port, deadline):
    refused = False
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=.2):
                if refused:
                    raise AssertionError("listener reopened during drain")
        except ConnectionRefusedError:
            if refused and time.monotonic() < deadline:
                return
            refused = True
        except ConnectionResetError:
            # An in-flight handshake can reset. It does not prove that the listener closed.
            refused = False
        time.sleep(.02)
    raise AssertionError("listener did not consistently refuse new connections")


def connect(port):
    for _ in range(300):
        try:
            return socket.create_connection(("127.0.0.1", port), timeout=5)
        except ConnectionRefusedError:
            time.sleep(.01)
    raise RuntimeError("local server failed to start")


def response(sock):
    reply = http.client.HTTPResponse(sock)
    reply.begin()
    data = reply.read()
    return reply.status, json.loads(data)


def compile_server(root, cli, threaded):
    source = root / "typed.c"
    binary = root / "typed"
    subprocess.run([cli, "build", "--emit-c", SOURCE, "-o", source], check=True, timeout=60)
    flags = ["-fsanitize=thread", "-fno-pie", "-no-pie"] if threaded else ["-O2"]
    subprocess.run(["gcc", "-std=c11", "-O1", "-g", *flags, source, WRAPPER,
                    "-Wl,--wrap=pthread_rwlock_rdlock,--wrap=pthread_rwlock_wrlock",
                    "-pthread", "-lm", "-o", binary], check=True, timeout=60)
    if threaded:
        symbols = subprocess.check_output(["nm", "-u", binary], text=True)
        if "__tsan_init" not in symbols:
            raise RuntimeError("ThreadSanitizer missing")
        return ["setarch", os.uname().machine, "-R", binary]
    return [binary]


@unittest.skipUnless(sys.platform.startswith("linux"), "uses GNU linker wrapping")
class Admission(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.command = compile_server(Path(temp.name), cls.cli, os.getenv("PRPL_CHECK_TSAN") == "1")

    @unittest.skipUnless(os.uname().machine in ("x86_64", "aarch64"), "requires a fiber scheduler")
    @unittest.skipIf(os.getenv("PRPL_CHECK_TSAN") == "1", "TSan disables the scheduler")
    def test_fiber_storage(self):
        source = SOURCE.parents[3] / "examples/gateway/server.prpl"
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            subprocess.run([self.cli, "build", "--emit-c", source, "-o", root / "application.c"],
                           check=True, timeout=60)
            binary = root / "fibers"
            for flags in [["-O2"], ["-O1", "-g", "-fsanitize=address,undefined",
                                   "-fno-sanitize-recover=all", "-no-pie"]]:
                with self.subTest(flags=flags):
                    subprocess.run(["gcc", "-std=c11", *flags, "-I", root,
                                    WRAPPER.with_name("http_fibers.c"), "-lm", "-pthread", "-o",
                                    binary], check=True, timeout=180)
                    result = subprocess.check_output([binary], text=True, timeout=20)
                    self.assertEqual(result.strip(), "3000 isolated requests")

    @contextmanager
    def running(self, maximum=0, workers=4):
        self.port = free_port()
        env = dict(os.environ, PRPL_THREADS=str(workers), TSAN_OPTIONS="halt_on_error=1")
        args = [*self.command, str(self.port), str(maximum)]
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, bufsize=0, env=env) as proc:
            self.server = proc
            try:
                yield
            finally:
                if proc.poll() is None:
                    proc.stdin.write(b"!" * 16)
                    if not maximum:
                        proc.terminate()
                try:
                    output, err = proc.communicate(timeout=6)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    raise
                self.assertEqual(proc.returncode, 0, err.decode())
                self.assertNotIn(b"ThreadSanitizer", err)
                self.total = int(output)

    def send(self, path, method="GET"):
        sock = connect(self.port)
        self.addCleanup(sock.close)
        sock.sendall(f"{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n".encode())
        return sock

    def event(self, name):
        stream = self.server.stderr
        self.assertTrue(select.select([stream], [], [], 4)[0], f"missing {name}")
        line = stream.readline().decode().strip()
        self.assertTrue(line.startswith(name + " "), line)
        return line.split()[1:]

    def test_overlap(self):
        with self.running():
            first = self.send("/items/17")
            mode, = self.event("attempt")
            self.assertEqual(self.event("acquired")[0], mode)
            second = self.send("/items/18")
            self.assertEqual(self.event("attempt"), [mode])
            if mode != "R":
                time.sleep(.05)
                self.server.stdin.write(b"!")
                print("unexpected second acquisition", self.event("acquired"), "ns")
                self.fail("integer path took the writer lock")
            self.assertEqual(self.event("acquired")[0], "R")
            writer = self.send("/items/42")
            self.assertEqual(self.event("attempt"), ["W"])
            self.assertFalse(select.select([self.server.stderr], [], [], .05)[0])
            self.server.stdin.write(b"!!")
            for sock in (first, second):
                self.assertEqual(response(sock), (200, {"kind": "integer", "version": 0}))
            mode, wait = self.event("acquired")
            self.assertEqual(mode, "W")
            print("writer admission wait", wait, "ns")
            self.server.stdin.write(b"!")
            self.assertEqual(response(writer), (200, {"kind": "literal", "version": 1}))
            self.check_one("/items/17", "R", {"kind": "integer", "version": 1})
        self.assertEqual(self.total, 4)

    def check_one(self, path, mode, body):
        sock = self.send(path)
        self.assertEqual(self.event("attempt"), [mode], path)
        self.assertEqual(self.event("acquired")[0], mode)
        self.server.stdin.write(b"!")
        self.assertEqual(response(sock), (200, body))

    def test_literal_priority(self):
        with self.running():
            self.check_one("/assets/logo", "R", {"kind": "asset"})
            self.check_one("/assets/write", "W", {"kind": "literal", "version": 1})
            self.check_one("/items/text", "W", {"kind": "wildcard"})
            self.check_one("/items/0003?q=1", "R", {"kind": "integer", "version": 1})
        self.assertEqual(self.total, 4)

    def test_last_valid_request(self):
        with self.running(2):
            self.check_one("/items/17", "W", {"kind": "integer", "version": 0})
            self.invalid("Content-Length: 1\r\nContent-Length: 1\r\n")
            self.check_one("/items/42", "W", {"kind": "literal", "version": 1})
        self.assertEqual(self.total, 2)

    def test_suspended_reader(self):
        with self.running(workers=1):
            held = self.send("/hold")
            self.assertEqual(self.event("attempt"), ["R"])
            self.assertEqual(self.event("acquired")[0], "R")
            self.server.stdin.write(b"!")
            writer = self.send("/items/42")
            self.assertEqual(self.event("attempt"), ["W"])
            self.assertEqual(self.event("acquired")[0], "W")
            self.server.stdin.write(b"!")
            self.assertEqual(response(held), (200, {"before": 0, "after": 0}))
            self.assertEqual(response(writer), (200, {"kind": "literal", "version": 1}))
        self.assertEqual(self.total, 2)

    def invalid(self, fields):
        sock = connect(self.port)
        with sock:
            sock.sendall(f"POST /items/42 HTTP/1.1\r\nHost: local\r\n{fields}\r\n".encode() + b"x")
            reply = http.client.HTTPResponse(sock)
            reply.begin()
            self.assertEqual(reply.status, 400)
            reply.read()

    def test_lengths(self):
        with self.running():
            self.invalid("Content-Length: 1\r\nContent-Length: 2\r\n")
            self.invalid("Transfer-Encoding: chunked\r\nContent-Length: 1\r\n")
            self.invalid("Content-Length: 1\r\nTransfer-Encoding: chunked\r\n")
            self.check_one("/items/7", "R", {"kind": "integer", "version": 0})
        self.assertEqual(self.total, 1)

    def test_pipeline(self):
        with self.running():
            with connect(self.port) as sock:
                # Only one consumer reads replies. HTTPResponse by itself may buffer its successor.
                reader = sock.makefile("rb")
                self.addCleanup(reader.close)
                requests = [b"GET /items/42 HTTP/1.1\r\nHost: localhost\r\n\r\n",
                            b"GET /items/4 HTTP/1.1\r\nHost: localhost\r\n\r\n"]
                sock.sendall(b"".join(requests) * 100)
                for version in range(1, 101):
                    for mode, kind in [("W", "literal"), ("R", "integer")]:
                        self.assertEqual(self.event("attempt"), [mode])
                        self.assertEqual(self.event("acquired")[0], mode)
                        self.server.stdin.write(b"!")
                        self.assertIn(b"200", reader.readline())
                        headers = http.client.parse_headers(reader)
                        data = reader.read(int(headers["Content-Length"]))
                        self.assertEqual(json.loads(data), {"kind": kind, "version": version})
        self.assertEqual(self.total, 200)

    def test_fragmented(self):
        with self.running(workers=1):
            with connect(self.port) as stalled:
                stalled.sendall(b"GET /items/17 HTTP/1.1\r\nHost: local\r\n\r")
                self.check_one("/items/18", "R", {"kind": "integer", "version": 0})
                stalled.sendall(b"\n")
                self.assertEqual(self.event("attempt"), ["R"])
                self.assertEqual(self.event("acquired")[0], "R")
                self.server.stdin.write(b"!")
                self.assertEqual(response(stalled), (200, {"kind": "integer", "version": 0}))
        self.assertEqual(self.total, 2)

    def test_partial_body(self):
        with self.running(workers=1):
            with connect(self.port) as waiting:
                waiting.sendall(b"GET /items/17 HTTP/1.1\r\nHost: local\r\nContent-Length: 4\r\n\r\na")
                self.check_one("/items/42", "W", {"kind": "literal", "version": 1})
                waiting.sendall(b"bcdGET /items/42 HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n")
                for mode in ["R", "W"]:
                    self.assertEqual(self.event("attempt"), [mode])
                    self.assertEqual(self.event("acquired")[0], mode)
                    self.server.stdin.write(b"!")
                with waiting.makefile("rb") as reader:
                    for version in [1, 2]:
                        self.assertIn(b"200", reader.readline())
                        headers = http.client.parse_headers(reader)
                        data = reader.read(int(headers["Content-Length"]))
                        self.assertEqual(json.loads(data)["version"], version)
        self.assertEqual(self.total, 3)


if __name__ == "__main__":
    Admission.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
