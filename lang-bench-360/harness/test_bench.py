"""Regression and recovery tests for release benchmark evidence."""

from hashlib import sha256
import json
from pathlib import Path
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch
from xml.etree import ElementTree

import bench_runner as runner
import gen_charts as charts
import reference
import results_table

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import lang_bench_results as site


class BenchmarkTests(unittest.TestCase):
    def test_worker_trace_rejects_serial_fallback_missing_and_duplicate_lanes(self):
        pool = "workers cap=8 allowance=8 active=8 queue=shared\n"
        rows = [f"worker id={i} cpu={i}\n" for i in reversed(range(8))]
        good = pool + "".join(rows)
        for trace in ["", pool, good.replace("active=8", "active=1"), good + rows[0],
                      good.replace(rows[0], rows[1]), good.replace(rows[1], "")]:
            with self.assertRaisesRegex(ValueError, "W4"):
                runner.verify_prpl_workers(trace)
        self.assertEqual(runner.verify_prpl_workers(good), list(range(8)))

    def test_release_requires_all_worker_starts_in_each_phase(self):
        data = fixture()
        for row in data["workloads"]["w4_concurrent"]["prpl"].values():
            original = row.pop("worker_ids")
            with self.assertRaisesRegex(ValueError, "worker evidence"):
                site.verify_release(ROOT, data, "a" * 64)
            for invalid in [original[:-1], [False, *original[1:]], [0] * 8]:
                row["worker_ids"] = invalid
                with self.assertRaisesRegex(ValueError, "worker evidence"):
                    site.verify_release(ROOT, data, "a" * 64)
            row["worker_ids"] = original
            site.verify_release(ROOT, data, "a" * 64)

    def test_digest_rejects_replaced_compiler(self):
        with tempfile.TemporaryDirectory() as tmp:
            candidate = Path(tmp) / "prpl"
            expected = sha256(b"candidate").hexdigest()
            candidate.write_bytes(b"other")
            with self.assertRaisesRegex(ValueError, "binary mismatch"):
                runner.verify_candidate(candidate, expected)
            candidate.write_bytes(b"candidate")
            self.assertEqual(expected, runner.verify_candidate(candidate, expected))

    def test_full_size_failure_prevents_all_timings(self):
        specs = [{"lang": "prpl", "workload": "w6_radix", "phase": "optimized", "bin": "variant"}]
        cases = {"w6_radix": {"1": "tiny", "1000000": "full"}}
        with patch.object(runner, "checked") as command, patch.object(runner, "compile_variant", return_value={}):
            with patch.object(runner, "measure", return_value={}) as time:
                command.side_effect = [("tiny", "", 0), ("wrong", "", 0)]
                with self.assertRaisesRegex(ValueError, "wrong"):
                    runner.run_matrix(specs, cases)
                time.assert_not_called()
                command.side_effect = [("tiny", "", 0), ("full", "", 0)]
                runner.run_matrix(specs, cases)
                time.assert_called_once()

    def test_exit_codes_and_sample_count(self):
        samples = [{"exit_code": 0, "time_wall_clock": {"unit": "second", "value": t / 1000}} for t in range(1, 11)]
        with self.assertRaises(ValueError):
            runner.summarize(samples[:-1], 10)
        samples[-1]["exit_code"] = 1
        with self.assertRaises(ValueError):
            runner.summarize(samples, 10)
        samples[-1]["exit_code"] = 0
        result = runner.summarize(samples, 10)
        self.assertEqual(result["median_ms"], 5.5)
        self.assertEqual(result["p95_ms"], 10)

    def test_reference_vectors(self):
        self.assertEqual(reference.edge("a"), '{"workload":"W5","len":1,"fnv1a":"af63dc4c8601ec8c"}')
        self.assertEqual(reference.radix("65537").split("checksum=")[1], "571478a230db712c")
        self.assertEqual(reference.signal("100000").split("checksum=")[1], "cc1d7a35e2fe2a1e")
        self.assertEqual(reference.ledger("100000").split("chain=")[1], "5c3ab1299ec693c6")

    def test_missing_phase(self):
        data = fixture()
        cases = data["verification_vectors"]
        tools = data["toolchains"]
        specs = [{"lang": lang, "workload": work, "phase": phase} for lang in tools
                 for work in cases for phase in ("baseline", "optimized")]
        self.assertEqual(len(specs), 84)
        for invalid in [specs[:-1], specs + specs]:
            with self.assertRaises(ValueError):
                runner.validate_specs(invalid, tools, cases)
        runner.validate_specs(specs, tools, cases)

    def test_roster_and_unavailable_tool(self):
        roster = tomllib.loads((ROOT / site.ROSTER).read_text())["language"]
        tools = fixture()["toolchains"]
        self.assertEqual(set(tools), {"c", "blood", "c3", "prpl", "rust", "odin", "zig"})
        for invalid in (roster[:-1], roster + roster):
            with self.assertRaises(ValueError):
                runner.verify_roster(tools, invalid)
        compiler = tools["rust"]["compiler"]
        tools["rust"]["compiler"] = "unavailable"
        with self.assertRaises(ValueError):
            runner.verify_roster(tools, roster)
        tools["rust"]["compiler"] = compiler
        runner.verify_roster(tools, roster)

    def test_concurrent_counts(self):
        expected = "W4 threads=8 ops=4000000 reads=3198642 writes=801358 hits=3198642"
        with self.assertRaisesRegex(ValueError, "hits=1"):
            runner.check_output("w4_concurrent", expected.replace("hits=3198642", "hits=1"), expected, [])
        runner.check_output("w4_concurrent", expected + " p99_ns=100", expected, [])


def fixture():
    """Adapt old and new snapshots in memory. Never write these synthetic rows to disk."""
    data = json.loads((ROOT / site.RESULTS_FILE).read_text())
    data["toolchains"] = {key: data["toolchains"][key] for key in charts.LANGUAGES}
    data["hardware"]["cpu_affinity"] = "0-7"
    data["historical_estimates"] = json.loads(Path(__file__).with_name("historical_estimates.json").read_text())
    data["toolchains"]["prpl"]["sha256"] = "a" * 64
    data["source_sha256"] = runner.input_digests(ROOT / site.BENCH_DIR)
    data["roster_sha256"] = sha256((ROOT / site.ROSTER).read_bytes()).hexdigest()
    for item in data["workloads"]["w4_concurrent"]["prpl"].values():
        item["worker_ids"] = list(range(8))
    data["verification_vectors"] = {}
    for work, languages in data["workloads"].items():
        arg = site.TIMED_ARGUMENTS[work]
        sizes = {"w1_ingest": 3, "w2_signal": 3, "w3_ledger": 3, "w4_concurrent": 1, "w5_edge": 2, "w6_radix": 6}
        args = [f"small-{i}" for i in range(sizes[work] - 1)] + [arg]
        data["verification_vectors"][work] = {key: "fixture" for key in args}
        for pair in languages.values():
            for item in pair.values():
                item.update(verified_arguments=args, timed_argument=arg, samples_ms=[item["median_ms"]] * item["runs"])
    return data


class PublicationTests(unittest.TestCase):
    def test_reject_stale_or_partial_comparison(self):
        data = fixture()
        with self.assertRaisesRegex(ValueError, "compiler"):
            site.verify_release(ROOT, data, "b" * 64)
        pair = data["workloads"]["w6_radix"]["prpl"]
        row = pair.pop("optimized")
        with self.assertRaisesRegex(ValueError, "phase"):
            site.verify_release(ROOT, data, "a" * 64)
        pair["optimized"] = row
        row["verified_arguments"] = ["100000"]
        with self.assertRaisesRegex(ValueError, "timing size"):
            site.verify_release(ROOT, data, "a" * 64)
        row["verified_arguments"] = list(data["verification_vectors"]["w6_radix"])
        site.verify_release(ROOT, data, "a" * 64)

    def test_missing_toolchain_blocks_release(self):
        data = fixture()
        compiler = data["toolchains"].pop("zig")
        with self.assertRaises(ValueError):
            site.verify_release(ROOT, data, "a" * 64)
        data["toolchains"]["zig"] = compiler
        site.verify_release(ROOT, data, "a" * 64)

    def test_changed_workload_requires_new_comparison(self):
        data = fixture()
        name = "workloads/w6_radix/prpl/optimized.prpl"
        original = data["source_sha256"][name]
        data["source_sha256"][name] = "b" * 64
        with self.assertRaisesRegex(ValueError, "workloads or harness changed"):
            site.verify_release(ROOT, data, "a" * 64)
        data["source_sha256"][name] = original
        site.verify_release(ROOT, data, "a" * 64)

    def test_missing_timing_rejected(self):
        data = fixture()
        samples = data["workloads"]["w5_edge"]["c3"]["baseline"]["samples_ms"]
        sample = samples.pop()
        with self.assertRaisesRegex(ValueError, "timing series"):
            results_table.table(data)
        samples.append(sample)
        results_table.check_matrix(data)

    def test_renderer_uses_data(self):
        data = fixture()
        item = data["workloads"]["w1_ingest"]["prpl"]["optimized"]
        item.update(median_ms=987.65, samples_ms=[987.65] * item["runs"])
        with patch.object(site, "load_results", return_value=data):
            self.assertIn("987.65 ms", site.kpi_strip(ROOT))
            self.assertNotIn("#1", site.kpi_strip(ROOT) + site.section(ROOT))
        self.assertIn("987.65", results_table.table(data))
        scores = charts.compute_radar_scores(data)
        charts_svg = (charts.make_perf_svg(data), charts.make_memory_svg(data), charts.make_radar_svg(scores),
                      charts.make_pareto_svg(data, scores), charts.make_wins_matrix_svg(data, scores))
        for svg in charts_svg:
            ElementTree.fromstring(svg)
        html = charts.make_report_html(data, *charts_svg)
        self.assertIn("7-Language", html)
        self.assertEqual(html.count("<td><strong>"), 7)


if __name__ == "__main__":
    unittest.main()
