"""Compare the native Taskfile runner's report with actual effects and OTLP export."""
from collections import Counter
import json
import os
import signal
import time
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_otlp_export import collector, free_port, received


class Report(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.path = self.home / "trace.jsonl"

    def run_report(self, body, success=True):
        self.path.unlink(missing_ok=True)
        (self.home / "Taskfile.yml").write_text("version: '3'\ntasks:\n" + body)
        result = subprocess.run([self.runner, "--report", self.path, "go"], cwd=self.home, timeout=15,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.assertEqual(result.returncode == 0, success, result)
        rows = [json.loads(row) for row in self.path.read_bytes().splitlines()]
        ids = {row["span_id"] for row in rows}
        self.assertEqual(len(ids), len(rows))
        self.assertEqual(len({r["trace_id"] for r in rows}), 1)
        root, = [r for r in rows if r["parent_span_id"] == "0" * 16]
        self.assertEqual(root["status"], "OK" if success else "ERROR")
        for r in rows:
            self.assertIn(r["parent_span_id"], ids | {"0" * 16})
            self.assertEqual(r["end_time_unix_nano"] - r["start_time_unix_nano"], r["duration_ns"])
        return rows

    def test_interruption_reports_open_steps_until_a_successful_retry(self):
        root = Path(__file__).resolve().parents[2]
        (self.home / "Taskfile.yml").write_text("version: '3'\ntasks:\n  go:\n    cmds: ['touch ready && sleep 60']\n")
        env = dict(os.environ, TMPDIR=str(self.home), PRPL_TASK_REPORT=str(self.path), PRPL_BIN=str(self.cli))
        with subprocess.Popen([self.runner, "--report", self.path, "go"], cwd=self.home, env=env,
                              start_new_session=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as task:
            try:
                deadline = time.monotonic() + 5
                ready = self.home / "ready"
                while not ready.exists() and task.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.02)
                self.assertTrue(ready.exists())
                marker = json.loads(self.path.read_text())
                self.assertEqual(marker["status"], "OPEN")
                spans = [json.loads(p.read_bytes()) for p in Path(marker["directory"]).glob("*.json")]
                self.assertEqual({row["name"] for row in spans}, {"prpl-task", "task.go", "command.1"})
                self.assertTrue(all(row["status"] == "OPEN" for row in spans))
            finally:
                if task.poll() is None:
                    os.killpg(task.pid, signal.SIGTERM)
                task.wait(timeout=5)
        self.assertNotEqual(task.returncode, 0)
        status = subprocess.check_output([self.runner, "release-status"], cwd=root, env=env, text=True, timeout=10)
        self.assertIn("OPEN    command.1", status)
        self.assertIn("OPEN    task.go", status)
        recovered = self.run_report("  go:\n    cmds: ['true']\n")
        self.assertTrue(all(row["trace_id"] != marker["trace_id"] and row["status"] == "OK" for row in recovered))

    def test_parallel_tasks_and_export(self):
        rows = self.run_report("""  left:
    cmds: ['touch left']
  right:
    cmds: ['touch right']
  go:
    deps: [left, right]
    cmds: ['test -f left && test -f right']
""")
        expected = Counter({"prpl-task": 3, "task.go": 1, "task.left": 1, "task.right": 1, "command.1": 3})
        self.assertEqual(Counter(row["name"] for row in rows), expected)
        port = free_port()
        with collector(self.home, port):
            result = subprocess.run([self.cli, "otlp", str(port)], input=self.path.read_bytes(),
                                    capture_output=True, check=True, timeout=12)
        self.assertEqual(json.loads(result.stdout)["sent"], len(rows))
        self.assertEqual({row["spanId"] for row in received(self.home)}, {r["span_id"] for r in rows})

    def test_failure_guard_and_cleanup(self):
        rows = self.run_report("""  go:
    preconditions: ['true']
    defer: ['touch cleaned']
    cmds:
      - cmd: echo private-token
        if: 'false'
      - exit 4
      - touch forbidden
""", False)
        self.assertTrue((self.home / "cleaned").is_file())
        self.assertFalse((self.home / "forbidden").exists())
        self.assertNotIn("private-token", self.path.read_text())
        states = {row["name"]: row["attributes"] for row in rows}
        self.assertEqual(states["command.1"]["outcome"], "SKIP")
        self.assertEqual(states["command.2"]["exit_code"], 4)
        self.assertEqual(states["cleanup.1"]["outcome"], "PASS")
        self.assertNotIn("command.3", states)
        self.run_report("  go:\n    cmds: ['true']\n")

    def test_changed_input_or_output_invalidates_only_that_task(self):
        body = """  go:
    deps: [a, b]
  a:
    sources: [left]
    generates: [output]
    cmds: ['cp left output && echo a >> ran']
  b:
    sources: [right]
    cmds: ['echo b >> ran']
"""
        source, product = self.home / "left", self.home / "output"
        source.write_text("start")
        (self.home / "right").write_text("stable")
        self.run_report(body)
        for action in (lambda: None, lambda: source.write_text("second"), lambda: product.write_text("bad"),
                       product.unlink, lambda: None):
            action()
            correct = product.exists() and product.read_text() == source.read_text()
            rows = self.run_report(body)
            hits = {row["name"] for row in rows if row["attributes"]["outcome"] == "UP-TO-DATE"}
            self.assertEqual(hits, {"task.a", "task.b"} if correct else {"task.b"})
            self.assertEqual(product.read_text(), source.read_text())
        self.assertEqual(Counter((self.home / "ran").read_text().splitlines()), {"a": 4, "b": 1})


if __name__ == "__main__":
    Report.runner = Path(sys.argv.pop(1)).resolve(strict=True)
    Report.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
