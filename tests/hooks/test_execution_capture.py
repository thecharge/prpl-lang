"""Detect corrupt, missing and stale recordings before publishing an example."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2]/"scripts"))
import execution_capture as capture
import distributed_results
import guide_figures
import request_capture
import stage_capture
import site_replay


class Replay(unittest.TestCase):
    def setUp(self):
        self.report = site_replay.load_report()

    def test_digest(self):
        self.report["inputs"]["scripts/execution_capture.py"] = "0"*64
        with self.assertRaisesRegex(ValueError, "stale capture"):
            capture.validate_report(self.report)
        capture.validate_report(site_replay.load_report())

    def test_missing(self):
        del self.report["cases"]["cap"]["fault"]
        with self.assertRaisesRegex(ValueError, "missing recording"):
            capture.validate_report(self.report)

    def test_readings(self):
        case = self.report["cases"]["slice"]["2"]
        case["out"] = case["out"].replace("[0, 1]", "[0, 2]")
        with self.assertRaisesRegex(ValueError, "slice positions"):
            capture.validate_report(self.report)

    def test_program(self):
        self.report["cases"]["cap"]["1"]["source"] = "f"*64
        with self.assertRaisesRegex(ValueError, "stale program"):
            capture.validate_report(self.report)

    def test_unfinished(self):
        case = self.report["cases"]["cap"]["0"]
        case["log"] = "\n".join(case["log"].splitlines()[:-1])
        with self.assertRaisesRegex(ValueError, "cleanup"):
            capture.validate_report(self.report)

    def test_stale_output(self):
        case = self.report["cases"]["cap"]["retry"]
        case["out"] = case["out"].replace("30883, 15362", "15362, 30883")
        with self.assertRaisesRegex(ValueError, "ordered"):
            capture.validate_report(self.report)

    def test_fault(self):
        case = self.report["cases"]["cap"]["fault"]
        case["out"] = "[2477]\n"
        with self.assertRaisesRegex(ValueError, "cancellation"):
            capture.validate_report(self.report)

    def test_storage(self):
        case = self.report["cases"]["memory"]["slab2"]
        case["log"] = case["log"].replace("pop 1", "pop 0")
        with self.assertRaisesRegex(ValueError, "storage owner"):
            capture.validate_report(self.report)

    def test_native_slots(self):
        case = self.report["cases"]["memory"]["tree3"]
        case["profile"]["released"] -= 1
        with self.assertRaisesRegex(ValueError, "profile differs"):
            capture.validate_report(self.report)

    def test_compiled_policy(self):
        case = self.report["cases"]["memory"]["fixed_slab3"]
        case["log"] = case["log"].replace("fixed_slab", "tree")
        with self.assertRaisesRegex(ValueError, "compiled storage"):
            capture.validate_report(self.report)

    def test_handler(self):
        requests = site_replay.load_report("http")
        requests["cases"]["http"]["invalid"]["native"]["status"] = 201
        with self.assertRaisesRegex(ValueError, "HTTP response"):
            request_capture.validate_report(requests)

    def test_vm(self):
        requests = site_replay.load_report("http")
        requests["cases"]["http"]["encoded"]["vm"]["payload"]["limit"] = 10
        with self.assertRaisesRegex(ValueError, "HTTP response"):
            request_capture.validate_report(requests)

    def test_trace_parents(self):
        import json
        requests = site_replay.load_report("trace")
        case = requests["cases"]["trace"]["5"]
        rows = [json.loads(row) for row in case["log"].splitlines()]
        rows[0]["parent_span_id"] = rows[3]["span_id"]
        case["log"] = "\n".join(map(json.dumps, rows))
        with self.assertRaisesRegex(ValueError, "span parent"):
            request_capture.validate_report(requests)

    def test_stage_pair(self):
        for field, value in (("trace_id", "1"*32), ("parent_span_id", "1"*16),
                             ("node_id", "coordinator"), ("transport", "shm"),
                             ("attributes", {"bytes_in": 27}), ("end_time_unix_nano", 0)):
            report = site_replay.load_report("stage")
            report["cases"]["stage"]["two"]["worker"][0][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                stage_capture.validate_report(report)

    def test_stage_resume(self):
        report = site_replay.load_report("stage")
        case = report["cases"]["stage"]["one"]
        case["checkpoint"]["state_json"] = 12
        with self.assertRaisesRegex(ValueError, "wrong checkpoint"):
            stage_capture.validate_report(report)
        case["checkpoint"]["state_json"] = 11
        case["resume"] = "12\n"
        with self.assertRaisesRegex(ValueError, "resume output"):
            stage_capture.validate_report(report)

    def test_historical_samples(self):
        import json
        path = distributed_results.ROOT/"benchmarks/jq_1gb/results/benchmark_report.json"
        for field in ("span_id", "trace_id", "parent_span_id", "chunk_index", "start_time_unix_nano"):
            report = json.loads(path.read_bytes())
            spans = report["otel_trace"]["sampled_waterfall"]
            spans[5][field] = spans[1]["span_id"] if field == "span_id" else 0
            with self.subTest(field=field), self.assertRaises(ValueError):
                distributed_results.validate("scan", report)

    def test_registered_diagrams(self):
        import json
        self.assertEqual(json.loads(guide_figures.INDEX.read_bytes()), guide_figures.inventory())
        from site_markdown import md_to_html
        path = guide_figures.ROOT/"docs/guides/cli-reference.md"
        body, _ = md_to_html(path.read_text(), "../ide/index.html", md_rel_dir="guides", source=str(path))
        rel = "guides/cli-reference.html"
        for invalid in [body.replace("Result[\"stage_checkpoint_total=12\"]", "Result[\"wrong\"]")
                        .replace("Result[&quot;stage_checkpoint_total=12", "Result[&quot;wrong"),
                        body + "<img src='sketch.svg'>", body + "<svg/>", body + "<!-- ANIM:invented -->",
                        "", body + body]:
            with self.assertRaises(ValueError):
                guide_figures.render(rel, invalid)
        self.assertIn("Check the source", guide_figures.render(rel, body))

    def test_current_trace_table(self):
        import json
        case = site_replay.load_report("trace")["cases"]["trace"]["100"]
        page = (guide_figures.ROOT/"docs/guides/observability-otel.md").read_text()
        for line in case["log"].splitlines():
            row = json.loads(line)
            self.assertIn(row["trace_id"], page)
            self.assertIn("| `{name}` | `{span_id}` | `{parent_span_id}` | {duration_ns} |".format(**row), page)

    def test_same_compiler_for_all_lessons(self):
        import json
        import math_evidence
        scalar = json.loads((guide_figures.ROOT/math_evidence.RESULT).read_bytes())
        for topic in site_replay.SCENARIOS:
            self.assertEqual(site_replay.load_report(topic)["compiler"], scalar["compiler"])

    def test_clock(self):
        case = self.report["cases"]["cap"]["2"]
        rows = case["log"].splitlines()
        rows[1] = rows[1].rsplit(" ", 1)[0]+" 0"
        case["log"] = "\n".join(rows)
        with self.assertRaisesRegex(ValueError, "backwards"):
            capture.validate_report(self.report)


if __name__ == "__main__":
    unittest.main()
