"""Run one typed HTTP lesson against both actual listeners."""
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


MAIN = Path(__file__).resolve().parents[1] / "language/http_fields/main.prpl"
CASES = [
    ("GET", "/search?name=Eve+%2B+%D0%AF&limit=%32", None, 200, {"name": "Eve + Я", "limit": 2}),
    ("GET", "/search?limit=1&%6Cimit=3", None, 400, {"error": "invalid query"}),
    ("GET", "/search?name=a&name=b", None, 400, {"error": "invalid query"}),
    ("GET", "/search?limit=101", None, 400, {"error": "invalid query"}),
    ("GET", "/search?limit=no", None, 400, {"error": "invalid query"}),
    ("PUT", "/search", None, 405, {"error": "method not allowed"}),
    ("PUT", "/missing", None, 404, {"error": "not found"}),
    ("POST", "/search", {"id": 4, "note": None}, 201, {"id": 4, "note": "unset"}),
    ("POST", "/search", {"id": 5, "note": 9}, 400, {"error": "invalid request body"}),
    ("POST", "/search", {"id": 6, "note": "ok"}, 201, {"id": 6, "note": "ok"}),
    ("GET", "/search?name=a%26b%3Dc&tag=a&tag=b", None, 200, {"name": "a&b=c", "limit": 10}),
]


def exchange(port, method, path, body, proc):
    client = http.client.HTTPConnection("127.0.0.1", port, timeout=4)
    for _ in range(500):
        try:
            client.connect()
            break
        except ConnectionRefusedError:
            if proc.poll() is not None:
                raise RuntimeError(proc.stderr.read())
            time.sleep(.01)
    try:
        payload = None if body is None else json.dumps(body)
        headers = {"Content-Type": "application/json", "Connection": "close"}
        if path.startswith("/search?name=Eve"):
            headers["traceparent"] = "00-0123456789abcdef0123456789abcdef-1234567890abcdef-01"
        client.request(method, path, payload, headers)
        reply = client.getresponse()
        return reply.status, reply.getheader("allow"), reply.read()
    finally:
        client.close()


class Fields(unittest.TestCase):
    def test_guide_matches_source(self):
        guide = (MAIN.parents[3] / "docs/guides/http-services.md").read_text()
        self.assertEqual(guide.split("```prpl local\n")[1].split("\n```")[0], MAIN.read_text().strip())
        for _, path, _, _, _ in CASES:
            if path.startswith(("/search?name=Eve", "/search?limit=1&", "/search?name=a%26")):
                self.assertIn(path, guide)

    def check_logs(self, stderr):
        events = [json.loads(row) for row in stderr.splitlines()]
        logs = [row for row in events if row.get("msg") == "search.accepted"]
        self.assertEqual([row["limit"] for row in logs], [2, 10])
        self.assertEqual(logs[0]["trace_id"], "0123456789abcdef0123456789abcdef")
        self.assertNotEqual(logs[0]["trace_id"], logs[1]["trace_id"])
        for log in logs:
            span, = [event for event in events if event.get("name") == "http.GET /search"
                     and event["span_id"] == log["span_id"]]
            self.assertEqual(log["trace_id"], span["trace_id"])

    def exercise(self, command):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        native = "--vm" not in command
        env = dict(os.environ, PRPL_LOG_LEVEL="info", PRPL_OTEL_MODE="stream" if native else "off")
        with subprocess.Popen([*command, str(port), str(len(CASES))], text=True, env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            try:
                for bad in ["%", "%0", "%xx", "%00", "%ff"]:
                    status, _, _ = exchange(port, "GET", "/search?name=" + bad, None, proc)
                    self.assertEqual(status, 400, bad)
                for method, path, body, expected, data in CASES:
                    status, allow, payload = exchange(port, method, path, body, proc)
                    self.assertEqual(status, expected, (method, path, payload))
                    self.assertEqual(allow, "GET, POST" if expected == 405 else None)
                    self.assertEqual(json.loads(payload), data)
                stdout, stderr = proc.communicate(timeout=6)
                self.assertEqual(proc.returncode, 0, stderr)
                if native:
                    self.assertEqual(stdout.strip(), str(len(CASES)))
                    self.check_logs(stderr)
                else:
                    first, last, count = stdout.splitlines()
                    self.assertEqual(count, str(len(CASES)))
                    for row, limit in [(first, 2), (last, 10)]:
                        event = json.loads(row)
                        self.assertEqual((event["msg"], event["limit"]), ("search.accepted", limit))
            finally:
                if proc.poll() is None:
                    proc.kill()

    def test_listeners(self):
        with tempfile.TemporaryDirectory() as work:
            exe = Path(work) / "fields"
            subprocess.run([self.cli, "build", MAIN, "-o", exe], check=True, timeout=60)
            for args in [[self.cli, "run", "--vm", MAIN, "--"], [exe]]:
                with self.subTest(engine=args[0]):
                    self.exercise(args)


if __name__ == "__main__":
    Fields.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
