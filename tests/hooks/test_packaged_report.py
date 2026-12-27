"""Cross-check the packaged task, jq and grep binaries against every expected stage."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from distribution_reuse import CHECKS
import release_benchmarks as benchmarks


class Report(unittest.TestCase):
    def jq(self, *args, data=b"", status=0):
        result = subprocess.run([candidate.with_name("prpl-jq"), *args], input=data,
                                capture_output=True, timeout=30)
        self.assertEqual(result.returncode, status, result.stderr[:300])
        return result.stdout

    def test_jq_pretty_json_spans_chunks_then_resumes_ndjson(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        path = folder / "reports.json"
        value = dict(rows=[dict(message='} ] " \\ [ {', note="x" * 512)] * 132, builds=1)
        payload = json.dumps(value, indent=2).replace("\n", "\r\n").encode()
        self.assertGreater(len(payload), 65536)
        path.write_bytes(payload)
        self.assertEqual(self.jq("-r", ".builds", path), b"1\n")
        mixed = b'{"builds":0}\n\n' + payload + b'\n{"builds":2}'
        path.write_bytes(mixed)
        self.assertEqual(self.jq("-r", ".builds", path), b"0\n1\n2\n")
        self.assertEqual(self.jq("-s", "map(.builds)", path), b"[0,1,2]\n")
        self.assertEqual(self.jq("--argjson", "n", "1", "select(.builds == $n) | .builds", path), b"1\n")
        self.assertEqual(self.jq(".builds", data=mixed), b"0\n1\n2\n")
        self.assertEqual(self.jq("add", data=b"[\n  1,\n  2\n]\n[3,4]\n"), b"3\n7\n")

    def test_jq_truncation_cannot_emit_nested_objects(self):
        incomplete = b'{\n  "nested": [\n    {"builds":9}\n  ]\n'
        result = subprocess.run([candidate.with_name("prpl-jq"), ".builds"], input=incomplete,
                                capture_output=True, timeout=10)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn(b"9\n", result.stdout)
        self.assertEqual(self.jq(".builds", data=incomplete + b', "builds":1}'), b"1\n")

    def test_jq_streams_beyond_its_14_mib_budget(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        path = folder / "events.ndjson"
        row = b'{"builds":1,"payload":"' + b"x" * 1024 + b'"}\n'
        with path.open("wb") as stream:
            for _ in range(16):
                stream.write(row * 1024)
        limit = 14 * 1024**2
        self.assertGreater(path.stat().st_size, limit)
        result = self.jq("--stats", ".builds", path)
        self.assertTrue(result.startswith(b"1\n" * 16384))
        stats = re.fullmatch(rb"STATS emitted=16384 rss_bytes=(\d+)\n", result[32768:])
        self.assertIsNotNone(stats)
        self.assertGreater(int(stats[1]), 0)
        self.assertLessEqual(int(stats[1]), limit)

    def test_jq_validates_each_complete_document_and_recovers(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        path = folder / "reports.json"
        path.write_bytes(b'{"builds":1}\n{\n  "builds":\n}\n')
        self.assertEqual(self.jq(".builds", path, status=1), b"1\n")
        self.assertEqual(self.jq(".", data=b"null\n[1,2]\nfalse\n"), b"null\n[1,2]\nfalse\n")
        rows = [dict(id=i, text="] \\ \" {") for i in range(250)]
        path.write_text(json.dumps(dict(rows=rows, builds=1), indent=2))
        self.assertEqual(self.jq("-r", ".builds", path), b"1\n")
        self.assertEqual(self.jq(".builds", data=path.read_bytes()), b"1\n")

    def test_jq_dense_streams_and_filtered_chunks(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        path = folder / "events.ndjson"
        data = b'{"id":42,"kind":"event"}\n{"id":23,"kind":"other"}\n'
        path.write_bytes(data * 1311)
        self.assertEqual(self.jq("select(.id == 42) | .id", path), b"42\n" * 1311)
        self.assertEqual(self.jq(".id", data=data * 8192), b"42\n23\n" * 8192)

    def test_jq_bound_arguments_stream_without_retaining_prior_rows(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        path = folder / "bound.ndjson"
        data = b'{"id":42,"kind":"event"}\n{"id":23,"kind":"other"}\n' * 4096
        path.write_bytes(data)
        numbers = self.jq("--argjson", "n", "42", "select(.id == $n) | .id", path)
        self.assertEqual(numbers, b"42\n" * 4096)
        names = self.jq("--arg", "k", "other", "select(.kind == $k) | .id", data=data)
        self.assertEqual(names, b"23\n" * 4096)
        self.assertEqual(self.jq("-s", "--arg", "k", "event", "map(select(.kind == $k)) | length",
                                 data=data[:100]), b"2\n")

    def test_prpl_counts_every_rust_mutation_and_requires_its_witness(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        row = dict(id=1, name="invert", activated=True, target="core", failures=["named"])
        control = dict(activated=False, failures=[])
        group = dict(target="core", sha256="a"*64, baseline=control, recovery=control, tests=["named"])
        report = dict(diagnostic_only=True, groups=[group], detected=[row], missed=[], invalid=[], rejected=[])
        (folder / "inventory.json").write_text(json.dumps([dict(name="invert")]))

        def verify(data, passed=False):
            (folder / "replay.json").write_text(json.dumps(data))
            result = subprocess.run([candidate.with_name("prpl-task"), "rust-bundle-report"],
                                    cwd=ROOT, timeout=15, capture_output=True, text=True,
                                    env=dict(os.environ, PRPL_BIN=str(candidate), PRPL_RUST_BUNDLE=str(folder)))
            self.assertEqual(result.returncode == 0, passed, result.stderr + result.stdout)
            self.assertIn("1 selected", result.stdout)

        verify(report, True)
        for change in (dict(id=2), dict(activated=False), dict(name="stale"),
                       dict(failures=[]), dict(failures=["foreign"])):
            verify(dict(report, detected=[dict(row, **change)]))
        verify(dict(report, detected=[]))
        verify(dict(report, detected=[row, row]))
        verify(dict(report, detected=[], rejected=[row]))
        verify(dict(report, groups=[dict(group, recovery=dict(control, activated=True))]))
        verify(report, True)

    def test_scanner_stream_handles_ndjson_and_retains_all_matching_values(self):
        source = (ROOT / "benchmarks/jq_1gb/run_benchmark.sh").read_text()
        expression, = re.findall(r"jq -n --stream '([^']+)'", source)
        events = [dict(level="error", service="checkout", latency_ms=value) for value in (250, 251, 810)]
        events.extend([dict(events[-1], service="search"), dict(events[-1], level="info")])
        result = subprocess.run(["jq", "-n", "--stream", expression], check=True, capture_output=True,
                                text=True, input="".join(json.dumps(row) + "\n" for row in events))
        self.assertEqual(result.stdout, "251\n810\n")

    def test_candidate_campaign_rejects_changed_compiler_input_and_output(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        scan = json.loads((ROOT / "benchmarks/jq_1gb/results/benchmark_report.json").read_bytes())
        grep = json.loads((ROOT / "benchmarks/grep_rg/grep_report.json").read_bytes())
        scan["dataset"]["sha256"] = "a" * 64
        dom, = [row for row in scan["runs"] if row["id"] == "jq_dom_14m"]
        dom["cgroup"] = dict(memory_max=14680064, swap_max=0, oom_kill_before=0, oom_kill_after=1, exit=137)
        grep.update(prpl_grep_sha256="b" * 64, corpus_sha256="c" * 64)
        for name, row in ((benchmarks.SCAN, scan), (benchmarks.GREP, grep)):
            path = folder / name
            path.parent.mkdir(parents=True)
            path.write_text(json.dumps(row))
        identity = dict(commit="revision", owner="owner", outputs=benchmarks.outputs(folder),
                        tools={tool: "b" * 64 for tool in benchmarks.TOOLS})
        (folder / benchmarks.IDENTITY).write_text(json.dumps(identity))

        def verify():
            benchmarks.verify(folder, "revision", "b" * 64, "owner")

        verify()
        with self.assertRaisesRegex(ValueError, "identity"):
            benchmarks.verify(folder, "revision", "other", "owner")
        for target, key, value in ((scan["dataset"], "lines", 1), (scan["runs"][-1], "latency_sum", -1),
                                   (dom["cgroup"], "oom_kill_after", 0),
                                   (grep, "prpl_grep_sha256", "d" * 64), (grep["workloads"][1], "id", "W1"),
                                   (grep["distributed"]["otel_spans"][1], "parent_span_id", "missing")):
            previous = target[key]
            target[key] = value
            with self.assertRaises(ValueError):
                benchmarks.check_scan(scan)
                benchmarks.check_grep(grep, "b" * 64)
            target[key] = previous
        path = folder / benchmarks.GREP
        original = path.read_bytes()
        path.write_bytes(b"{}")
        with self.assertRaisesRegex(ValueError, "Changed"):
            verify()
        path.write_bytes(original)
        verify()

    def test_exact_exit_counts_and_recovery(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        report = folder / "trace.jsonl"
        checks = folder / "checks.jsonl"
        env = dict(os.environ, PRPL_RELEASE_EVIDENCE=str(folder), PRPL_BIN=str(candidate))
        expected = [dict(stage=name, reused=i % 2 == 0, elapsed_ns=123456789012 + i)
                    for i, name in enumerate(CHECKS)]
        for status in (0, 1, 0):
            rows = [dict(row, exit=0) for row in expected]
            rows[-1]["exit"] = status
            checks.write_text("".join(json.dumps(row) + "\n" for row in rows))
            result = subprocess.run([candidate.with_name("prpl-task"), "--report", report, "gate-check-report"],
                                    cwd=ROOT, env=env, capture_output=True, timeout=15)
            self.assertEqual(result.returncode == 0, status == 0, result)
            spans = [json.loads(row) for row in report.read_bytes().splitlines()]
            self.assertEqual(any(row["status"] == "ERROR" for row in spans), bool(status))
            if not status:
                summary = (folder / "check-summary.jsonl").read_bytes()
                self.assertEqual([json.loads(row) for row in summary.splitlines()], expected)
                self.assertEqual((folder / "exit-codes").read_text().splitlines(), ["0"] * len(CHECKS))

    def task(self, name, folder):
        env = dict(os.environ, PRPL_RELEASE_EVIDENCE=str(folder), PRPL_BIN=str(candidate))
        return subprocess.run([candidate.with_name("prpl-task"), name], cwd=ROOT, env=env,
                              capture_output=True, timeout=15, text=True)

    def test_status_separates_interruption_reuse_and_failure(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        report = dict(commit="stale", stages=[dict(stage="incomplete")])
        (folder / "stages.json").write_text(json.dumps(report))
        (folder / "cleanup.json").write_text(json.dumps(dict(exit=143, elapsed_seconds=30, limit_seconds=3600,
                resources=dict(cpu_ms=110, block_inputs=40, block_outputs=7))))
        checks = folder / "checks.jsonl"
        checks.write_text("".join(json.dumps(dict(stage=name, reused=reused, elapsed_ns=12000000, exit=code)) + "\n"
                                  for name, reused, code in [("one", False, 0), ("two", True, 0), ("three", False, 1)]))
        result = self.task("release-status", folder)
        self.assertEqual(result.returncode, 0, result)
        for label in ("Previous revision    stale", "exit 143", "OPEN    incomplete", "RAN    12 ms    one",
                      "CPU 110 ms    block inputs 40    block outputs 7",
                      "REUSED    12 ms    two", "FAIL    12 ms    three"):
            self.assertIn(label, result.stdout)
        checks.write_text("{")
        self.assertNotEqual(self.task("release-status", folder).returncode, 0)
        checks.write_text("")
        self.assertEqual(self.task("release-status", folder).returncode, 0)

    def test_real_task_trace_is_reported_separately(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        report = folder / "tasks.jsonl"
        runner = candidate.with_name("prpl-task")
        env = dict(os.environ, PRPL_RELEASE_EVIDENCE=str(folder), PRPL_BIN=str(candidate),
                   PRPL_TASK_REPORT=str(report))
        subprocess.run([runner, "--report", report, "gate-release-benchmarks"], cwd=ROOT, env=env,
                       capture_output=True, timeout=15, check=True)

        def status():
            return subprocess.run([runner, "release-status"], cwd=ROOT, env=env, text=True,
                                  capture_output=True, timeout=15)

        raw = report.read_text()
        result = status()
        self.assertEqual(result.returncode, 0, result)
        self.assertIn("Separate task trace", result.stdout)
        for row in map(json.loads, raw.splitlines()):
            self.assertIn(row["name"], result.stdout)
            self.assertIn(row["span_id"], result.stdout)
        report.write_text("{")
        self.assertNotEqual(status().returncode, 0)
        report.write_text(raw)
        self.assertEqual(status().returncode, 0)

    def test_check_order_and_missing_evidence(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        checks = folder / "checks.jsonl"
        rows = [dict(stage=name, reused=False, elapsed_ns=123, exit=0) for name in CHECKS]
        self.assertEqual(len(rows), len(set(CHECKS)))
        for wrong in (rows[1:], rows + rows[:1], rows[::-1], [dict(rows[0], elapsed_ns=-1), *rows[1:]],
                      [dict(rows[0], reused=None), *rows[1:]]):
            checks.write_text("".join(json.dumps(row) + "\n" for row in wrong))
            self.assertNotEqual(self.task("gate-check-report", folder).returncode, 0, wrong[0])
        rows[0], rows[1] = rows[1], rows[0]
        checks.write_text("".join(json.dumps(row) + "\n" for row in rows))
        self.assertEqual(self.task("gate-check-report", folder).returncode, 0)

    def test_real_benchmark_reports_and_recovery(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        result = self.task("gate-release-benchmarks", folder)
        self.assertEqual(result.returncode, 0, result)
        for label in ("prpl_local_14m", "prpl_distributed_2c_14m", "Verified streaming trace", "Verified prpl-grep"):
            self.assertIn(label, result.stdout)
        scan = Path("jq_1gb/results/benchmark_report.json")
        grep = Path("grep_rg/grep_report.json")
        for path in [scan, grep]:
            (folder / path).parent.mkdir(parents=True)
            (folder / path).write_bytes((ROOT / "benchmarks" / path).read_bytes())
        env = dict(os.environ, PRPL_BENCHMARK_ROOT=str(folder))

        def run():
            return subprocess.run([candidate, "run", "--vm", "--level", "3", "scripts/verify_release_benchmarks.prpl"],
                                  cwd=ROOT, env=env, capture_output=True, timeout=10).returncode

        for path, keys, replacement in [
            (scan, ["dataset", "bytes"], 1073741823), (scan, ["dataset", "parity_verified"], False),
            (scan, ["runs", 0, "oom_killed"], False), (scan, ["runs", -1, "id"], "prpl_local_14m"),
            (scan, ["runs", -2, "peak_rss_mb"], 14.01), (scan, ["runs", -1, "peak_rss_mb"], 14.01),
            (scan, ["otel_trace", "unified_trace_id"], "z" * 32), (scan, ["otel_trace", "sampled_waterfall"], []),
            (grep, ["binary_size_bytes", "prpl_vs_rg_ratio"], 9.99), (grep, ["workloads", 0, "parity_ok"], False),
            (grep, ["distributed", "parity_ok"], False), (grep, ["distributed", "spans_count"], 19),
            (grep, ["otel_spans"], []),
        ]:
            target = folder / path
            original = target.read_bytes()
            data = row = json.loads(original)
            for key in keys[:-1]:
                row = row[key]
            row[keys[-1]] = replacement
            target.write_text(json.dumps(data))
            self.assertNotEqual(run(), 0, keys)
            target.write_bytes(original)
        self.assertEqual(run(), 0)


if __name__ == "__main__":
    candidate = Path(sys.argv.pop(1)).absolute()
    unittest.main()
