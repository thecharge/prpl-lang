"""Drive the packaged Linux gateway through its local monitor and check OS counters."""
from contextlib import closing, contextmanager, ExitStack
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
from zipfile import ZipFile

from test_gateway_lifecycle import DAILY, ROOT, free_port, memory


def ports():
    for _ in range(50):
        base = free_port()
        if base > 65533:
            continue
        try:
            with ExitStack() as stack:
                for port in range(base, base+3):
                    stack.enter_context(socket.socket()).bind(("127.0.0.1", port))
                return base
        except OSError:
            pass
    raise RuntimeError("Need three local ports")


def sched_ns(pid):
    return sum(int(file.read_text().split()[0]) for file in Path(f"/proc/{pid}/task").glob("*/schedstat"))


class Monitor(unittest.TestCase):
    @contextmanager
    def launch(self, interactive=False):
        self.port = ports()
        self.pending = b""
        with tempfile.TemporaryDirectory() as work:
            with ZipFile(self.archive) as source:
                source.extractall(work)
            command = [sys.executable, "-B", "watch.py", "--cli", self.cli, "--port", str(self.port)]
            if not interactive:
                command.append("--json")
            with subprocess.Popen(command, cwd=work, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  bufsize=0) as proc:
                self.proc = proc
                try:
                    yield
                finally:
                    if proc.poll() is None:
                        self.key("q")
                    try:
                        proc.wait(timeout=12)
                    except subprocess.TimeoutExpired:
                        proc.terminate()
                        proc.wait(timeout=15)
                        raise
                    self.assertEqual(proc.returncode, 0)
        for port in range(self.port, self.port+3):
            with self.assertRaises(ConnectionRefusedError):
                socket.create_connection(("127.0.0.1", port), timeout=.5)

    def key(self, key):
        self.proc.stdin.write(key.encode()+b"\n")

    def line(self, deadline):
        while b"\n" not in self.pending:
            remaining = deadline-time.monotonic()
            if remaining <= 0 or not select.select([self.proc.stdout], [], [], remaining)[0]:
                self.fail("Monitor sample timeout")
            chunk = self.proc.stdout.read(16384)
            self.assertTrue(chunk, "monitor closed unexpectedly")
            self.pending += chunk
        line, self.pending = self.pending.split(b"\n", 1)
        return line

    def until(self, condition, timeout=6):
        deadline = time.monotonic()+timeout
        while True:
            sample = json.loads(self.line(deadline))
            if condition(sample):
                return sample

    def get(self, path, status=200):
        with closing(http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)) as client:
            client.request("GET", path)
            reply = client.getresponse()
            self.assertEqual(reply.status, status)
            return reply.headers, reply.read()

    def test_interactive(self):
        with self.launch(interactive=True):
            deadline = time.monotonic()+180
            screen = b"\n".join(self.line(deadline) for _ in range(14))
            for label in [b"PRPL", b"Clients", b"Worker queue", b"CPU", b"RSS", b"GET retries", b"Report v1"]:
                self.assertIn(label, screen)

    def test_repair(self):
        with self.launch():
            first = self.until(lambda m: m["primary"] and m["backup"], 180)
            self.assertEqual((first["workers"], first["queued"]), (2, 0))
            path = "/v1/priority/42"
            self.assertEqual(self.get(path)[0]["x-gateway-upstream"], "primary")
            self.key("p")
            self.until(lambda m: not m["primary"])
            headers, _ = self.get(path)
            self.assertEqual(headers["x-gateway-upstream"], "backup")
            self.assertEqual(headers["x-gateway-attempts"], "2")
            self.until(lambda m: m["retries"] == 1)
            self.key("p")
            self.until(lambda m: m["primary"])
            time.sleep(1.05)
            self.assertEqual(self.get(path)[0]["x-gateway-upstream"], "primary")
            self.switch("2", 2, b"backup", 0)
            self.switch("i", 2, b"backup", 1)
            self.switch("1", 3, b"primary", 0)
            self.check_active()
            self.check_host(first["pid"])

    def switch(self, key, revision, label, rejected):
        self.key(key)
        # Observe another full sampling interval before reading the replaced file.
        stamp = time.monotonic_ns()
        self.until(lambda m: m["time_ns"] > stamp+200000000)
        headers, body = self.get(DAILY)
        self.assertEqual(headers["X-Route-Revision"], str(revision))
        self.assertTrue(body == (label+b"\n") * 524288)
        self.until(lambda m: m["revision"] == revision and m["rejected"] == rejected)

    def check_active(self):
        with socket.socket() as sock:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1024)
            sock.settimeout(4)
            sock.connect(("127.0.0.1", self.port))
            sock.sendall(f"GET {DAILY} HTTP/1.1\r\nHost: localhost\r\n\r\n".encode())
            self.assertIn(b"200 OK", sock.recv(256))
            self.until(lambda m: m["clients"] == m["open"] == 1)
        self.until(lambda m: m["clients"] == m["open"] == m["queued"] == 0)

    def check_host(self, pid):
        start = self.until(lambda m: m["open"] == 0)
        initial = sched_ns(pid)
        deadline = time.monotonic()+1.25
        sent = 0
        with closing(http.client.HTTPConnection("127.0.0.1", self.port, timeout=6)) as client:
            while time.monotonic() < deadline:
                client.request("GET", "/health")
                reply = client.getresponse()
                self.assertEqual(reply.status, 200)
                reply.read()
                sent += 1
        finish = sched_ns(pid)
        now = time.monotonic_ns()
        measured_cpu = measured_count = 0.0
        end = start
        while end["time_ns"] <= now or end["clients"]:
            previous = end
            end = self.until(lambda m: True)
            measured_cpu += end["cpu"] * (end["observed_ns"]-previous["observed_ns"])/1e11
            measured_count += end["rate"] * (end["time_ns"]-previous["time_ns"])/1e9
            self.assertLess(end["time_ns"], now + 6000000000)
        self.assertEqual(end["handled"]-start["handled"], sent)
        self.assertAlmostEqual(measured_count, sent, delta=.5)
        elapsed = (end["observed_ns"]-start["observed_ns"])/1e9
        cpu = (end["ticks"]-start["ticks"])/os.sysconf("SC_CLK_TCK")
        observed = (finish-initial)/1e9
        self.assertGreater(cpu, 0)
        self.assertAlmostEqual(measured_cpu, cpu, delta=.001*elapsed)
        self.assertAlmostEqual(cpu, observed, delta=.04+observed*.08)
        rss = memory(pid)["VmRSS"]
        self.assertAlmostEqual(end["rss_kib"], rss, delta=128)
        print(f"{sent} calls, ticks {cpu/elapsed:.2%}, scheduler {observed/elapsed:.2%}, "
              f"RSS {end['rss_kib']} vs {rss} KiB")


if __name__ == "__main__":
    Monitor.cli = str(Path(sys.argv.pop(1)).resolve())
    Monitor.archive = ROOT/"site/benchmarks/gateway.zip"
    if "--installed" in sys.argv:
        sys.argv.remove("--installed")
        Monitor.archive = Path(Monitor.cli).parents[1]/"share/prpl/examples/gateway.zip"
    unittest.main()
