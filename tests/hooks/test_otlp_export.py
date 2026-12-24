"""Run the documented compiler and executable against an actual loopback trace receiver."""
from contextlib import contextmanager, nullcontext
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import threading
import time
import unittest

from test_http_admission import connect, free_port

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "benchmarks/gateway"))
import body_cost
COLLECTOR = ROOT / "target/collector-0.123.0/otelcol"
DIGEST = "ba50585787e6283558e869ab4422e877e6cd478334193e0eef6569aebb7389f6"
LESSON = ROOT / "examples/15_otel_observability.prpl"


@contextmanager
def collector(root, port):
    config = root / "collector.yaml"
    guide = (ROOT / "docs/guides/observability-otel.md").read_text()
    example, = re.findall(r"```yaml\n(.*?)\n```", guide, re.S)
    if "endpoint: 127.0.0.1:4318" not in example or "cat build.jsonl runtime.jsonl | prpl otlp 4318" not in guide:
        raise ValueError("Missing or changed collector lesson")
    config.write_text(example.replace("127.0.0.1:4318", f"127.0.0.1:{port}"))
    with COLLECTOR.open("rb") as binary:
        if hashlib.file_digest(binary, "sha256").hexdigest() != DIGEST:
            raise ValueError("Unexpected local OpenTelemetry Collector binary")
    with subprocess.Popen([COLLECTOR, "--config", config], cwd=root,
                          stderr=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
        try:
            with connect(port):
                pass
            yield
        finally:
            proc.terminate()
            output, error = proc.communicate(timeout=10)
            if proc.returncode:
                raise RuntimeError(output, error)


def received(root):
    for line in (root / "received.jsonl").read_text().splitlines():
        for resource in json.loads(line)["resourceSpans"]:
            for scope in resource["scopeSpans"]:
                yield from scope["spans"]


class Partial(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        size = int(self.headers["Content-Length"])
        self.server.arrivals.append(json.loads(self.rfile.read(size)))
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"partialSuccess":{"rejectedSpans":"1"}}')


class Export(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.root = Path(temp.name)
        (cls.root / "lesson.prpl").write_bytes(LESSON.read_bytes())
        subprocess.run([cls.cli, "build", "--otel", "file", "--otel-out", "build.jsonl",
                        "lesson.prpl", "-o", "lesson"], check=True, cwd=cls.root, timeout=90)
        cls.build = (cls.root / "build.jsonl").read_bytes()
        result = subprocess.run(["./lesson"], cwd=cls.root, env=dict(os.environ, PRPL_OTEL_MODE="stream"),
                                check=True, capture_output=True, timeout=20)
        cls.lines = result.stderr
        cls.row = cls.lines.splitlines(keepends=True)[0]

    def test_collector_recovery(self):
        port = free_port()
        with subprocess.Popen([self.cli, "otlp", str(port)], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            proc.stdin.write(self.build)
            proc.stdin.flush()
            time.sleep(.25)
            with collector(self.root, port):
                output, err = proc.communicate(self.lines, timeout=10)
                self.assertEqual(proc.returncode, 0, (output, err))
        stats = json.loads(output)
        self.assertGreater(stats["retries"], 0)
        self.assertEqual(stats["sent"], 7)
        actual = list(received(self.root))
        self.assertEqual(len(actual), 7)
        for raw, span in zip((self.build + self.lines).splitlines(), actual, strict=True):
            original = json.loads(raw)
            self.assertEqual(span["name"], original["name"])
            self.assertEqual(span["traceId"], original["trace_id"])
            self.assertEqual(span["spanId"], original["span_id"])
            self.assertEqual(span.get("parentSpanId") or "0" * 16, original["parent_span_id"])
            self.assertEqual(int(span["startTimeUnixNano"]), original["start_time_unix_nano"])
            self.assertEqual(int(span["endTimeUnixNano"]), original["end_time_unix_nano"])
        print("Collector recovery", stats, [s["name"] for s in actual])

    def test_saturated(self):
        result = subprocess.run([self.cli, "otlp", str(free_port())], input=self.row * 10000,
                                capture_output=True, timeout=6)
        self.assertEqual(result.returncode, 1)
        stats = json.loads(result.stdout)
        self.assertEqual(stats["sent"], 0)
        self.assertGreater(stats["dropped"], 0)
        self.assertLessEqual(stats["failed"], 288)
        self.assertEqual(stats["failed"] + stats["dropped"], 10000)
        print("Unreachable collector", stats)

    def test_partial_and_malformed(self):
        with HTTPServer(("127.0.0.1", 0), Partial) as server:
            server.arrivals = []
            thread = threading.Thread(target=server.serve_forever, args=(.02,))
            thread.start()
            try:
                data = b"bad\n" + b"x" * 100000 + b'\n{"name":"fn run","kind":"span"}\n'
                result = subprocess.run([self.cli, "otlp", str(server.server_port)], input=data + self.row,
                                        capture_output=True, timeout=6)
            finally:
                server.shutdown()
                thread.join()
            self.assertEqual(result.returncode, 1)
            stats = json.loads(result.stdout)
            self.assertEqual((stats["events"], stats["invalid"], stats["failed"]), (1, 2, 1))
            self.assertEqual((stats["sent"], stats["retries"], len(server.arrivals)), (0, 0, 1))

    def test_port(self):
        for port in ["0", "65536", "127.0.0.1:4318"]:
            self.assertEqual(subprocess.run([self.cli, "otlp", port], capture_output=True).returncode, 3)

    def test_gateway_allocations(self):
        work = self.root / "gateway-test"
        work.mkdir()
        binary = body_cost.build(self.cli, ROOT / "examples/gateway/server.prpl", work, "gateway")
        observed = {}
        for mode in ["off", "live", "unreachable"]:
            port = free_port()
            with collector(work, port) if mode == "live" else nullcontext():
                observed[mode] = self.measure(binary, mode, port)
        self.assertEqual(observed["live"], observed["unreachable"])
        self.assertEqual(len([s for s in received(work) if s["name"] == "http.GET /health"]), 10)
        print("Gateway request charges and bytes", observed)

    def measure(self, binary, mode, port):
        env = {k: v for k, v in os.environ.items() if not k.startswith("GATEWAY_")}
        env.update(PRPL_THREADS="1", PRPL_OTEL_MODE="off" if mode == "off" else "stream")
        gateway = free_port()
        command = [binary, f"127.0.0.1:{gateway}", "127.0.0.1:1", "127.0.0.1:2", "10"]
        rows = []
        with subprocess.Popen(command, env=env, stderr=subprocess.PIPE, stdout=subprocess.PIPE) as app:
            with subprocess.Popen([self.cli, "otlp", str(port)], stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE) as adapter:
                try:
                    def relay():
                        for line in app.stderr:
                            if line.startswith(b"body "):
                                rows.append(tuple(map(int, line.split()[3:5])))
                            else:
                                adapter.stdin.write(line)
                                adapter.stdin.flush()
                    thread = threading.Thread(target=relay)
                    thread.start()
                    for _ in range(10):
                        data = body_cost.exchange(gateway, "/health")
                        self.assertEqual(json.loads(data)["status"], "ok")
                    self.assertEqual(app.wait(timeout=5), 0)
                finally:
                    if app.poll() is None:
                        app.terminate()
                    thread.join(timeout=8)
                output, _ = adapter.communicate(timeout=6)
                stats = json.loads(output)
                self.assertEqual(adapter.returncode, 0 if mode == "live" else 1, stats)
                self.assertEqual(stats["invalid"] + stats["dropped"], 0)
                if mode == "off":
                    self.assertEqual(stats["sent"] + stats["failed"], 0)
                elif mode == "unreachable":
                    self.assertGreaterEqual(stats["failed"], 10)
                    self.assertGreater(stats["retries"], 0)
                else:
                    self.assertGreaterEqual(stats["sent"], 10)
        self.assertEqual(len(rows), 10)
        self.assertEqual(rows, [rows[0]] * 10)
        return rows[0]


if __name__ == "__main__":
    Export.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
