"""Loopback integration tests for the actual compiled example. No external targets."""

import concurrent.futures
import socket
import subprocess
import sys
import time
import unittest
from pathlib import Path

from run import OUT, REQUEST, RESPONSE

GET = REQUEST.encode()
PONG = RESPONSE.encode()
MISS = b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nContent-Type: text/plain\r\n\r\nnot found"
BAD = b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
SERVER = OUT / "prpl-ping"


def exact(sock, size):
    data = bytearray()
    while len(data) < size:
        chunk = sock.recv(size - len(data))
        if not chunk:
            raise EOFError("short reply")
        data.extend(chunk)
    return bytes(data)


class Wire(unittest.TestCase):
    @classmethod
    def connect(cls):
        return socket.create_connection(cls.addr, timeout=3)

    @classmethod
    def setUpClass(cls):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            cls.addr = sock.getsockname()
        cls.proc = subprocess.Popen([SERVER, str(cls.addr[1])])
        cls.addClassCleanup(cls.stop)
        for _ in range(100):
            try:
                with cls.connect():
                    return
            except ConnectionRefusedError:
                time.sleep(0.02)
        raise TimeoutError("no loopback service")

    @classmethod
    def stop(cls):
        cls.proc.terminate()
        cls.proc.wait(timeout=3)

    def test_fragment_pipeline(self):
        with self.connect() as s:
            s.sendall(GET[:12])
            s.sendall(GET[12:] + GET.replace(b"/ping", b"/pingx") + GET * 256)
            expected = PONG + MISS + PONG * 256
            self.assertEqual(exact(s, len(expected)), expected)
            s.sendall(GET[:-2] + b"Connection: close\r\n\r\n" + GET)
            self.assertEqual(exact(s, len(PONG)), PONG)
            self.assertFalse(s.recv(1))

    def test_header_boundary_and_ordered_close(self):
        headers = GET[:-2] + b"Connection: Keep-Alive\r\nAccept: */*\r\nUser-Agent: "
        full = headers + b"x" * (2048 - len(headers) - 4) + b"\r\n\r\n"
        with self.connect() as s:
            s.sendall(full)
            self.assertEqual(exact(s, len(PONG)), PONG)
            s.sendall(GET + GET.replace(b"Host", b"Host ") + GET)
            self.assertEqual(exact(s, len(PONG + BAD)), PONG + BAD)
            self.assertFalse(s.recv(1))

    def test_reject_then_recover(self):
        for invalid in [
            GET.replace(b"GET", b"POST"),
            GET.replace(b"1.1", b"1.0"),
            GET.replace(b"/ping", b"/p\x1fng"),
            GET.replace(b"/ping", b"/p\x7fng"),
            b"GET /ping HTTP/1.1\r\n\r\n",
            GET.replace(b"Host", b"Ho\0st"),
            GET.replace(b"localhost", b"localhost:not-a-port"),
            GET.replace(b"localhost", b"[1:23]"),
            GET.replace(b"localhost", b"local%xx"),
            GET.replace(b"localhost", b"local,remote"),
            GET.replace(b"localhost", b"local/remote"),
            b"x" * 2048,
            *[
                GET[:-2] + h + b"\r\n\r\n"
                for h in (
                    b"Content-Length: 0",
                    b"Host: other",
                    b"Transfer-Encoding: chunked",
                    b" folded",
                    b"Connection: close\r\nConnection: keep-alive",
                    b"User-Agent: bad\x01value",
                    b"Accept: bad\x00value",
                )
            ],
        ]:
            with self.connect() as s:
                s.sendall(invalid)
                self.assertEqual(exact(s, len(BAD)), BAD)
                self.assertFalse(s.recv(1))
        with self.connect() as s:
            s.sendall(GET)
            self.assertEqual(exact(s, len(PONG)), PONG)

    def test_concurrency(self):
        def client(_):
            with self.connect() as s:
                for _ in range(10):
                    s.sendall(GET * 32)
                    self.assertEqual(exact(s, len(PONG) * 32), PONG * 32)

        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            list(pool.map(client, range(4)))

    def test_idle_deadline(self):
        with self.connect() as slow, self.connect() as live:
            slow.settimeout(7)
            slow.sendall(GET[:3])
            live.sendall(GET)
            self.assertEqual(exact(live, len(PONG)), PONG)
            self.assertFalse(slow.recv(1))

    def test_only_loopback(self):
        net = Path(f"/proc/{self.proc.pid}/net")
        port = f"{self.addr[1]:04X}"
        listeners = [
            fields[1]
            for table in ("tcp", "tcp6")
            if (net / table).exists()
            for row in (net / table).read_text().splitlines()[1:]
            if (fields := row.split())[3] == "0A" and fields[1].endswith(":" + port)
        ]
        self.assertEqual(listeners, ["0100007F:" + port])

    def test_reject_invalid_configuration(self):
        for args in (["08080"], ["8080junk"], ["-1"], ["8080", "8000"], ["0"], [""]):
            with self.subTest(args=args):
                result = subprocess.run(
                    [SERVER, *args], timeout=2, capture_output=True, check=False
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(b"invalid port", result.stderr + result.stdout)

    def test_preview_and_port_conflict(self):
        self.assertEqual(subprocess.check_output([SERVER]), b"pong\nnot found\n")
        for port in ("1", "65536", str(self.addr[1])):
            result = subprocess.run(
                [SERVER, port], timeout=2, capture_output=True, check=False
            )
            self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    if len(sys.argv) > 1:
        SERVER = Path(sys.argv.pop(1)).resolve()
    unittest.main()
