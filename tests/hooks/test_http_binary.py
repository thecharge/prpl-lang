"""Check binary fetch and reply with VM, native and instrumented native HTTP listeners."""
import http.client
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text
from test_gateway_lifecycle import ASSET, address, backend, connect, free_port

CLI = Path(sys.argv.pop(1)).resolve()
PROGRAM = asset_text("hooks/test_http_binary/server.prpl")
CASES = (
    ("/assets/bytes", 200, ASSET),
    ("/assets/chunked", 200, ASSET),
    ("/bad", 500, b""),
    ("/short", 200, b"\x00\xff"),
    ("/assets/empty", 200, b""),
    ("/assets/again", 200, ASSET),
)


def commands(root):
    yield [CLI, "run", "--vm", "main.prpl", "--"]
    subprocess.run([CLI, "build", "main.prpl", "-o", "native"], check=True, cwd=root, timeout=90)
    yield [root/"native"]
    subprocess.run([CLI, "build", "--emit-c", "main.prpl", "-o", "main.c"], check=True, cwd=root, timeout=60)
    subprocess.run(["gcc", "-std=c11", "-O1", "-g", "-fsanitize=address,undefined",
                    "-fno-sanitize-recover=all", "-no-pie", "main.c", "-pthread", "-lm",
                    "-o", "instrumented"], check=True, cwd=root, timeout=180)
    yield [root/"instrumented"]


class Binary(unittest.TestCase):
    def exercise(self, root, command):
        port = free_port()
        with subprocess.Popen([*command, address(port)], cwd=root, stdout=subprocess.PIPE) as proc:
            try:
                for path, status, expected in CASES:
                    with connect(port) as sock:
                        sock.sendall(f"GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n".encode())
                        response = http.client.HTTPResponse(sock)
                        response.begin()
                        self.assertEqual(response.status, status, path)
                        self.assertEqual(response.getheader("Content-Length"), str(len(expected)), path)
                        self.assertEqual(response.read(), expected, path)
                stdout, _ = proc.communicate(timeout=10)
                self.assertEqual(proc.returncode, 0)
                self.assertEqual(stdout.strip(), b"6")
            finally:
                if proc.poll() is None:
                    proc.kill()

    def test_roundtrip(self):
        with backend("primary") as server, tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root/"pkg.toml").write_text('[package]\nname="binary"\nversion="1.0.0"\nlevel=2\n[capabilities]\nnet=true\n')
            (root/"main.prpl").write_text(PROGRAM.replace("BACKEND", address(server.server_port)))
            for command in commands(root):
                with self.subTest(command=command):
                    self.exercise(root, command)


if __name__ == "__main__":
    unittest.main()
