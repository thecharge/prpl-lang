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
        for work in ("w1_ingest", "w4_concurrent"):
            for trace in ["", pool, pool + good, good.replace("active=8", "active=1"), good + rows[0],
                          good.replace("allowance=8", "allowance=16"), good.replace("cap=8", "cap=4"),
                          good.replace(rows[0], rows[1]), good.replace(rows[1], "")]:
                with self.assertRaisesRegex(ValueError, work[:2].upper()):
                    runner.verify_prpl_workers(trace, work)
            self.assertEqual(runner.verify_prpl_workers(good, work)["worker_ids"], list(range(8)))
        with self.assertRaisesRegex(ValueError, "W4"):
            runner.verify_prpl_workers(good.replace("cap=8", "cap=16"), "w4_concurrent")

    @patch.object(runner, "checked")
    def test_ingest_records_capacity_and_active_workers_only_during_full_verification(self, command):
        cases = {"small": "tiny", "large": "full"}
        spec = {"lang": "prpl", "workload": "w1_ingest", "bin": "variant"}
        for cap in (8, 16):
            trace = f"workers cap={cap} allowance=8 active=8 queue=shared\n"
            trace += "".join(f"worker id={i} cpu={i}\n" for i in range(8))
            command.side_effect = [("tiny", "", 0), ("full", trace, 0)]
            self.assertEqual(runner.verify_variant(spec, cases), {
                "worker_cap": cap, "worker_allowance": 8, "active_workers": 8, "worker_ids": list(range(8)),
            })
            self.assertNotIn("PRPL_TRACE_WORKERS=1", command.call_args_list[-2].args[0])
            self.assertIn("PRPL_TRACE_WORKERS=1", command.call_args.args[0])
        command.side_effect = [("tiny", "", 0), ("full", "", 0)]
        with self.assertRaisesRegex(ValueError, "W1"):
            runner.verify_variant(spec, cases)
        command.side_effect = [("tiny", "", 0), ("full", "", 0)]
        self.assertEqual(runner.verify_variant({**spec, "lang": "c"}, cases), {})
        self.assertNotIn("PRPL_TRACE_WORKERS=1", command.call_args.args[0])

    def test_release_requires_all_worker_starts_in_each_phase(self):
        data = fixture()
        data["workloads"]["w1_ingest"]["prpl"]["optimized"]["worker_cap"] = 16
        bad = {"worker_ids": [list(range(7)), [False, *range(1, 8)], [0] * 8],
               "active_workers": [1, 8.0], "worker_allowance": [16, 8.0], "worker_cap": [4, 8.0]}
        for work in ("w1_ingest", "w4_concurrent"):
            for phase, row in data["workloads"][work]["prpl"].items():
                for field, invalid in bad.items():
                    with self.subTest(work=work, phase=phase, field=field):
                        original = row.pop(field)
                        with self.assertRaisesRegex(ValueError, "worker evidence"):
                            site.verify_release(ROOT, data, "a" * 64)
                        for value in invalid:
                            row[field] = value
                            with self.assertRaisesRegex(ValueError, "worker evidence"):
                                site.verify_release(ROOT, data, "a" * 64)
                        row[field] = original
                        site.verify_release(ROOT, data, "a" * 64)
        with patch.dict(data["workloads"]["w4_concurrent"]["prpl"]["optimized"], worker_cap=16):
            with self.assertRaisesRegex(ValueError, "worker evidence"):
                site.verify_release(ROOT, data, "a" * 64)

    def test_published_results_remain_readable_without_new_worker_receipts(self):
        data = fixture()
        for row in data["workloads"]["w1_ingest"]["prpl"].values():
            del row["worker_ids"]
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "results.json"
            path.write_text(json.dumps(data))
            with patch.dict(runner.os.environ), patch.object(site, "RESULTS_FILE", path):
                runner.os.environ.pop("PRPL_COMPILER_SHA256", None)
                self.assertEqual(site.load_results(ROOT), data)
                runner.os.environ["PRPL_COMPILER_SHA256"] = "a" * 64
                with self.assertRaisesRegex(ValueError, "worker evidence"):
                    site.load_results(ROOT)

    def test_digest_rejects_replaced_compiler(self):
        with tempfile.TemporaryDirectory() as tmp:
            candidate = Path(tmp) / "prpl"
            expected = sha256(b"candidate").hexdigest()
            candidate.write_bytes(b"other")
            with self.assertRaisesRegex(ValueError, "binary mismatch"):
                runner.verify_candidate(candidate, expected)
            candidate.write_bytes(b"candidate")
            self.assertEqual(expected, runner.verify_candidate(candidate, expected))

    @patch.object(runner, "save_cached_lang")
    @patch.dict(runner.os.environ, LANG_BENCH_NO_CACHE="1")
    def test_full_size_failure_prevents_all_timings(self, save):
        specs = [{"lang": "prpl", "workload": "w6_radix", "phase": "optimized", "bin": "variant"}]
        inputs = fixture()
        inputs["toolchains"] = {"prpl": inputs["toolchains"]["prpl"]}
        inputs["verification_vectors"] = {"w6_radix": {"1": "tiny", "1000000": "full"}}
        with patch.object(runner, "checked") as command, patch.object(runner, "compile_variant", return_value={}):
            with patch.object(runner, "measure", return_value={}) as time:
                command.side_effect = [("tiny", "", 0), ("wrong", "", 0)]
                with self.assertRaisesRegex(ValueError, "wrong"):
                    runner.run_matrix(specs, inputs)
                time.assert_not_called()
                save.assert_not_called()
                command.side_effect = [("tiny", "", 0), ("full", "", 0)]
                runner.run_matrix(specs, inputs)
                time.assert_called_once()
                save.assert_called_once()

    def test_cache_invalidates_changed_inputs_and_recovers(self):
        data = fixture()
        sources = data["source_sha256"]
        expected = runner.lang_cache_key("prpl", data)
        fields = [(data, "image_id"), (data, "roster_sha256"), (data["hardware"], "cpu_affinity"),
                  (data["dataset"], "w1_sha256"), (data["toolchains"]["prpl"], "sha256"),
                  (data["verification_vectors"]["w6_radix"], "1000000"),
                  (sources, "harness/bench_runner.py"), (sources, "workloads/pkg.toml"),
                  (sources, "workloads/w6_radix/prpl/optimized.prpl")]
        for owner, name in fields:
            with self.subTest(field=name), patch.dict(owner, {name: "changed"}):
                self.assertNotEqual(runner.lang_cache_key("prpl", data), expected)
            self.assertEqual(runner.lang_cache_key("prpl", data), expected)
        with patch.dict(sources, {"workloads/w6_radix/c/optimized.c": "changed"}):
            self.assertEqual(runner.lang_cache_key("prpl", data), expected)

    @patch.dict(runner.os.environ, LANG_BENCH_NO_CACHE="0")
    def test_seed_and_disk_cache_require_the_same_inputs(self):
        data = fixture()
        cases = data["verification_vectors"]
        expected = {work: data["workloads"][work]["prpl"] for work in cases}
        key = runner.lang_cache_key("prpl", data)
        data["cache_payload_sha256"] = {"prpl": runner.payload_digest(key, expected)}
        with tempfile.TemporaryDirectory() as tmp:
            seed = Path(tmp) / "results.json"
            seed.write_text(json.dumps(data))
            with patch.object(runner, "CACHE_DIR", Path(tmp)), patch.object(runner, "SEED_RESULTS", seed):
                with patch.dict(data, roster_sha256="changed"):
                    changed = runner.lang_cache_key("prpl", data)
                    self.assertIsNone(runner.load_cached_lang("prpl", changed, cases))
                self.assertEqual(runner.load_cached_lang("prpl", key, cases), expected)
                seed.unlink()
                self.assertIsNone(runner.load_cached_lang("prpl", changed, cases))
                self.assertEqual(runner.load_cached_lang("prpl", key, cases), expected)
                with patch.dict(runner.os.environ, LANG_BENCH_NO_CACHE="1"):
                    self.assertIsNone(runner.load_cached_lang("prpl", key, cases))

    @patch.dict(runner.os.environ, LANG_BENCH_NO_CACHE="0")
    def test_damaged_cache_and_seed_are_misses_then_recover(self):
        data = fixture()
        cases = data["verification_vectors"]
        rows = {work: data["workloads"][work]["prpl"] for work in cases}
        key = runner.lang_cache_key("prpl", data)
        data.pop("cache_payload_sha256", None)
        with tempfile.TemporaryDirectory() as tmp:
            seed = Path(tmp) / "results.json"
            disk = Path(tmp) / f"prpl-{key[:16]}.json"
            with patch.object(runner, "CACHE_DIR", Path(tmp)), patch.object(runner, "SEED_RESULTS", seed):
                for bad in ("{", "null", json.dumps(data)):
                    seed.write_text(bad)
                    self.assertIsNone(runner.load_cached_lang("prpl", key, cases))
                data["cache_payload_sha256"] = {"prpl": runner.payload_digest(key, rows)}
                row = rows["w1_ingest"]["optimized"]
                for field in ("peak_rss_kib", "cold_compile_ms", "incr_compile_ms", "stripped_bytes"):
                    with patch.dict(row, {field: row[field] + 1}):
                        seed.write_text(json.dumps(data))
                        self.assertIsNone(runner.load_cached_lang("prpl", key, cases))
                self.assertFalse(disk.exists())
                seed.write_text(json.dumps(data))
                self.assertEqual(runner.load_cached_lang("prpl", key, cases), rows)
                good = seed.read_text()
                seed.write_text("{")
                stored = json.loads(disk.read_text())
                stored["workloads"]["w5_edge"]["baseline"]["peak_rss_kib"] += 1
                disk.write_text(json.dumps(stored))
                self.assertIsNone(runner.load_cached_lang("prpl", key, cases))
                seed.write_text(good)
                self.assertEqual(runner.load_cached_lang("prpl", key, cases), rows)
                self.assertEqual(runner.read_cached_lang(disk, "prpl", key, cases), rows)

    def test_matching_digest_does_not_excuse_incomplete_verification(self):
        data = fixture()
        cases = data["verification_vectors"]
        rows = {work: data["workloads"][work]["prpl"] for work in cases}
        key = runner.lang_cache_key("prpl", data)
        with tempfile.TemporaryDirectory() as tmp:
            seed = Path(tmp) / "results.json"
            with patch.object(runner, "SEED_RESULTS", seed):
                for invalid in ({"verified": False}, {"samples_ms": [1]}, {"verified_arguments": []},
                                {"peak_rss_kib": -1}, {"cold_compile_ms": 0}, {"binary_sha256": ""},
                                {"p95_ms": -1}, {"warmup": 0}, {"worker_ids": [False, *range(1, 8)]},
                                {"active_workers": 1}, {"worker_allowance": 16}):
                    with self.subTest(invalid=invalid), patch.dict(rows["w1_ingest"]["baseline"], invalid):
                        data["cache_payload_sha256"] = {"prpl": runner.payload_digest(key, rows)}
                        seed.write_text(json.dumps(data))
                        self.assertIsNone(runner.read_cached_lang(seed, "prpl", key, cases))
                rows["w4_concurrent"].pop("optimized")
                data["cache_payload_sha256"] = {"prpl": runner.payload_digest(key, rows)}
                seed.write_text(json.dumps(data))
                self.assertIsNone(runner.read_cached_lang(seed, "prpl", key, cases))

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
    for work in ("w1_ingest", "w4_concurrent"):
        for item in data["workloads"][work]["prpl"].values():
            item.update(worker_cap=8, worker_allowance=8, active_workers=8, worker_ids=list(range(8)))
    data["verification_vectors"] = {}
    for work, languages in data["workloads"].items():
        arg = site.TIMED_ARGUMENTS[work]
        sizes = {"w1_ingest": 3, "w2_signal": 3, "w3_ledger": 3, "w4_concurrent": 1, "w5_edge": 2, "w6_radix": 6}
        args = [f"small-{i}" for i in range(sizes[work] - 1)] + [arg]
        data["verification_vectors"][work] = {key: "fixture" for key in args}
        for pair in languages.values():
            for item in pair.values():
                item.update(verified_arguments=args, timed_argument=arg)
                item.update(runner.sample_statistics([item["median_ms"]] * item["runs"]))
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
