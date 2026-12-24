"""Check handler failures and HTTP framing against real local listeners."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_http_admission import connect, free_port, response

CLI = Path(sys.argv.pop(1)).resolve() if __name__ == "__main__" else None
SOURCE = """use `std/http`

@get(`/boom`)
fn boom(req: record): record {
    let values = [1]
    let i = 3
    return http.json(200, { value: values[i] })
}

@get(`/ready`)
fn ready(req: record): record { return http.json(200, { ok: true }) }

fn main(args: text[]) {
    let port = args.get(0) or exit `missing port`
    let count = int(args.get(1) or `0`)
    let served = http.serve(`127.0.0.1:{port}`, http.app(), count, { max_body_bytes: 16 }) or exit `server`
    print(served)
}
"""
LOCAL = "Host: localhost\r\n"
CASES = [
    (400, "", "1.1"),
    (400, "Host: \t \r\n", "1.1"),
    (400, LOCAL + "HOST: localhost\r\n", "1.1"),
    (400, LOCAL + "Host: second\r\n", "1.0"),
    (400, "Host: [:::1]\r\n", "1.1"),
    (400, "Host: example test\r\n", "1.1"),
    (400, "Host: invalid%zz\r\n", "1.1"),
    (400, "Host: localhost:bad\r\n", "1.1"),
    (400, "Host: example:20:30\r\n", "1.1"),
    (400, "Host: example.org/path\r\n", "1.1"),
    (400, "Host: user@host\r\n", "1.1"),
    (400, "Host: :80\r\n", "1.1"),
    (200, "", "1.0"),
    (200, "hOsT:\tlocalhost:8080 \t\r\n", "1.1"),
    (200, "Host: [::1]:8000\r\n", "1.1"),
    (200, "Host: 127.0.0.1\r\n", "1.1"),
    (200, "Host: ex%41mple.org\r\n", "1.1"),
    (200, "Host: [v1.local:app]\r\n", "1.1"),
    (200, LOCAL, "1.1"),
]


class HTTP(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.env = dict(os.environ, PRPL_NO_CACHE="1", PRPL_OTEL_MODE="off")
        self.source = self.root / "main.prpl"
        self.source.write_text(SOURCE)

    def serve(self, mode, count, run):
        port = free_port()
        if mode == "vm":
            command = [CLI, "run", "--vm", "--level", "2", self.source, "--"]
        else:
            flags = ["--optimize"] if mode == "opt" else []
            command = [self.root / "server"]
            subprocess.run([CLI, "build", "--level", "2", *flags, self.source, "-o", *command],
                           cwd=self.root, env=self.env, check=True, timeout=60)
        with subprocess.Popen([*command, str(port), str(count)], cwd=self.root, text=True, env=self.env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            try:
                run(port)
                stdout, stderr = proc.communicate(timeout=6)
                self.assertEqual((proc.returncode, stdout, stderr), (0, f"{count}\n", ""))
            finally:
                if proc.poll() is None:
                    proc.kill()

    def send(self, port, path, host=LOCAL, version="1.1", body=""):
        frame = f"GET /{path} HTTP/{version}\r\nConnection: close\r\n{host}Content-Length: {len(body)}\r\n\r\n{body}"
        with connect(port) as sock:
            sock.sendall(frame.encode())
            return response(sock)

    def errors(self, port):
        self.assertEqual(self.send(port, "ready"), (200, {"ok": True}))
        for _ in range(3):
            self.assertEqual(self.send(port, "boom"),
                             (500, {"status": {"error": "internal server error"}, "time": 0}))
            self.assertEqual(self.send(port, "ready", body="x" * 17)[0], 413)
            self.assertEqual(self.send(port, "ready", body="x" * 16), (200, {"ok": True}))

    def hosts(self, port):
        for status, host, version in CASES:
            result = self.send(port, "ready", host, version)
            self.assertEqual(result[0], status, (version, host, result))
            if status == 200:
                self.assertEqual(result[1], {"ok": True})

    def test_handler(self):
        for mode in ("native", "vm", "opt"):
            with self.subTest(mode=mode):
                self.serve(mode, 4, self.errors)

    def test_host(self):
        for mode in ("native", "vm", "opt"):
            with self.subTest(mode=mode):
                self.serve(mode, sum(status == 200 for status, _, _ in CASES), self.hosts)


if __name__ == "__main__":
    unittest.main()
