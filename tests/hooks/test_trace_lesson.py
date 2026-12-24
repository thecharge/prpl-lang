"""Replay the published trace lesson with the candidate CLI and a standalone process."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]
SAMPLE = "examples/15_otel_observability.prpl"
BUILD = ["build.parse_check_lower", "build.emit_c11", "build.compile_native"]
TIMED = ["compute_step", "compute_step", "pipeline_root", "program"]


class TraceLesson(unittest.TestCase):
    def invoke(self, command, stream=None):
        self.commands.append(command + (f" 2>{stream}" if stream else ""))
        args = command.split()
        env = self.env.copy()
        while "=" in args[0]:
            key, value = args.pop(0).split("=", 1)
            env[key] = value
        if args[0] == "prpl":
            args[0] = self.cli
        result = subprocess.run(args, cwd=self.work, env=env, text=True,
                                capture_output=True, timeout=90)
        self.assertEqual(result.returncode, 0, result.stderr)
        if stream:
            (self.work / stream).write_text(result.stderr)
        return result.stdout + result.stderr

    def records(self, name):
        return [json.loads(row) for row in (self.work / name).read_text().splitlines()]

    def verify_trace(self, name):
        records = self.records(name)
        events = [r for r in records if "duration_ns" not in r]
        expected = ["fn run_traced", "fn compute_step", "fn compute_step"] if name == "vm.jsonl" else []
        self.assertEqual(events, [{"name": event, "kind": "span"} for event in expected])
        spans = [r for r in records if "duration_ns" in r]
        self.assertEqual([r["name"] for r in spans], TIMED)
        self.assertEqual(len({r["trace_id"] for r in spans}), 1)
        self.assertEqual(len({r["span_id"] for r in spans}), 4)
        for span in spans:
            self.assertRegex(span["trace_id"], "^[0-9a-f]{32}$")
            self.assertRegex(span["span_id"], "^[0-9a-f]{16}$")
            self.assertGreaterEqual(span["duration_ns"], 0)
        parents = [spans[i]["span_id"] for i in [2, 2, 3]] + ["0" * 16]
        self.assertEqual([r["parent_span_id"] for r in spans], parents)

    def test_commands(self):
        guide = (ROOT / "docs/guides/observability-otel.md").read_text()
        commands = re.findall(r"```sh\n(.*?)\n```", guide, re.S)
        self.commands = ["mkdir trace-demo", f"cp {SAMPLE} trace-demo/lesson.prpl", "cd trace-demo"]
        self.env = {k: v for k, v in os.environ.items()
                    if not k.startswith("PRPL_OTEL_") and k not in ("TRACEPARENT", "PRPL_TRACEPARENT")}
        with tempfile.TemporaryDirectory() as work:
            self.work = Path(work) / "trace-demo"
            self.work.mkdir()
            shutil.copyfile(ROOT / SAMPLE, self.work / "lesson.prpl")
            self.invoke("prpl build --otel file --otel-out build.jsonl lesson.prpl -o lesson")
            phases = self.records("build.jsonl")
            self.assertEqual([r["name"] for r in phases], BUILD)
            self.assertTrue(all(r["duration_ns"] >= 0 for r in phases))
            for command, stream in [
                ("PRPL_OTEL_MODE=file PRPL_OTEL_OUT=runtime.jsonl ./lesson", None),
                ("PRPL_OTEL_MODE=stream ./lesson", "standalone.jsonl"),
                ("prpl run --otel stream lesson.prpl", "native.jsonl"),
                ("prpl run --vm --otel stream lesson.prpl", "vm.jsonl"),
                ("prpl profile --otel file --otel-out profile.jsonl lesson.prpl", None),
                ("PRPL_OTEL_MODE=off ./lesson", "disabled.jsonl"),
                ("PRPL_OTEL_MODE=stream ./lesson", "restored.jsonl"),
            ]:
                self.assertIn("otel_traced_sum=6325", self.invoke(command, stream).splitlines())
            self.assertEqual(self.commands, "\n".join(commands).splitlines())
            self.assertEqual(self.records("disabled.jsonl"), [])
            for name in ["runtime", "standalone", "native", "vm", "profile", "restored"]:
                self.verify_trace(name + ".jsonl")


if __name__ == "__main__":
    TraceLesson.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
