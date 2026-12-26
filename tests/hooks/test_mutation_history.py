"""Verify that history changes scheduling only, including real misses and recovery."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from test_pipeline import plan, probe
from mutation_history import MARKER, learn, outliers, sources
from mutation_cargo import attempt, candidate_target, select, target_args


class History(unittest.TestCase):
    def test_local_unit_suite_precedes_fuzzy_match_but_respects_detector_record(self):
        with tempfile.TemporaryDirectory(dir=".") as root:
            folder = Path(root).resolve()
            source = folder / "src" / "fetch.rs"
            source.parent.mkdir()
            (folder / "tests").mkdir()
            (folder / "tests" / "pkg_fetch.rs").touch()
            source.with_name("lib.rs").touch()
            record = folder / "record"
            package = str(folder)
            source.write_text("#[test] fn check() {}")
            self.assertEqual(candidate_target(package, source, record), package)
            source.write_text("fn run() {}")
            self.assertEqual(candidate_target(package, source, record), package + "::pkg_fetch")
            source.with_name("tests.rs").write_text("#[test] fn check() {}")
            self.assertEqual(candidate_target(package, source, record), package)
            record.write_text(package + "::prior")
            self.assertEqual(candidate_target(package, source, record), package + "::prior")

    def test_related_suite_is_a_deterministic_hint_and_exact_sibling_wins(self):
        with tempfile.TemporaryDirectory(dir=".") as root:
            folder = Path(root).resolve()
            tests = folder / "tests"
            tests.mkdir()
            source = Path("checkpoint.rs")
            record = folder / "record"
            package = str(folder)
            (tests / "p7_checkpoint_resume.rs").touch()
            self.assertEqual(candidate_target(package, source, record), package + "::p7_checkpoint_resume")
            (tests / "other_checkpoint.rs").touch()
            self.assertEqual(candidate_target(package, source, record), package + "::other_checkpoint")
            (tests / "checkpoint.rs").touch()
            self.assertEqual(candidate_target(package, source, record), package + "::checkpoint")


    def test_baseline_marker_cannot_select_a_target(self):
        source = "crates/probe/src/lib.rs"
        diff = "+++ b/" + source
        with patch.object(Path, "is_file", return_value=True), patch.object(Path, "read_bytes", return_value=MARKER):
            self.assertEqual(sources({source: {}}, diff), {})

    def test_learn_after_inconclusive_sibling(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "probe"
            diff = probe(root)
            (root / "crates/probe/tests/lib.rs").write_text("#[test] fn unrelated() {}\n")
            output = Path(work) / "campaign"
            env = {"PROBE_RESULTS": work, "CARGO_MUTANTS_JOBS": "1"}
            with patch.object(plan, "ROOT", root), patch.dict(os.environ, env):
                plan.run_scope(diff, output)
            report = output / "mutants.out"
            plan.checked_report(report)
            logs = [file.read_text() for file in (report / "log").glob("*.log")]
            self.assertEqual(sum("Prediction inconclusive" in log for log in logs), 1)
            self.assertEqual(sum("Confirmed mutation detector probe::flags linked" in log for log in logs), 11)
            self.assertEqual(len(list(Path(work).glob("[0-9]*"))), 12)

    def test_detector_intersects_the_existing_nextest_filter(self):
        args = ["nextest", "run", "-E", "not test(/slow/)"]
        predicted = ("probe::cases", "scope::check", ["--test=cases"])
        result = subprocess.CompletedProcess(args, 100, b"FAIL [0.01s] (1/1) probe::cases scope::check")
        with patch.object(subprocess, "run", return_value=result) as run:
            self.assertEqual(attempt("cargo", args, predicted), 100)
            self.assertEqual(run.call_args.args[0], ["cargo", *args, "--test=cases", "--", "--exact", "scope::check"])
        self.assertEqual(args, ["nextest", "run", "-E", "not test(/slow/)"])

    def test_local_units_precede_stale_slow_detectors_only(self):
        args = ["nextest", "run", "--package=probe"]
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            source = folder / "helpers.rs"
            source.write_text("#[test] fn rejects() {}")
            for name in ("all_conformance_cases", "fast_check"):
                detector = ("probe::cases", name)
                with patch("mutation_cargo.location", return_value=(source, {"true": detector}, b"true")):
                    predicted, _ = select(args, {}, folder)
                expected = ("probe", None, ["--lib"]) if "conformance" in name else (*detector, ["--test=cases"])
                self.assertEqual(predicted, expected)

    def test_inconclusive_predictions_require_full_fallback(self):
        predicted = ("probe::cases", "check", ["--test=cases"])
        for args, code, output in [
            (["--no-run"], 101, b"cannot compile target"),
            ([], 4, b"missing target"),
            ([], 0, b"passing test"),
            ([], 100, b"FAIL [0.01s] (1/1) probe::cases other"),
        ]:
            with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess(args, code, output)):
                self.assertIsNone(attempt("cargo", args, predicted))

    def test_driver_errors_cannot_be_credited_as_detection(self):
        phases = [{"phase": "Build", "process_status": "Success"},
                  {"phase": "Test", "process_status": {"Failure": 1}}]
        with self.assertRaises(ValueError):
            plan.check_phases({"summary": "CaughtMutant", "phase_results": phases})
        phases[-1]["process_status"] = {"Failure": 100}
        plan.check_phases({"summary": "CaughtMutant", "phase_results": phases})

    def test_hints_cannot_supply_arguments(self):
        for binary in ("other::lib", "probe::../evil", "probe::--workspace", "probe::bin/--test"):
            self.assertFalse(target_args("probe", binary))
        self.assertIsNone(select(["metadata"], {}, Path("."))[0])
        self.assertIsNone(select(["nextest", "run", "--package=probe"], {"../file": {}}, Path("."))[0])

    def test_actual_detection_fallback_and_survival(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "probe"
            diff = probe(root)
            tests = root / "crates/probe/tests"
            (tests / "flags.rs").write_text("#[test] fn prior() { assert!(probe::flag0()); }\n")
            (tests / "late.rs").write_text("#[test] fn late() { assert!(probe::flag1()); }\n")
            history = root / "target/qualification/rust-mutations"
            history.mkdir(parents=True)
            first = history / "sample/campaign-first"
            first.parent.mkdir()
            with patch.object(plan, "ROOT", root), patch.dict(os.environ, {"CARGO_MUTANTS_JOBS": "2"}):
                with self.assertRaises(subprocess.CalledProcessError):
                    plan.run_scope(diff, first)
                self.assertEqual(len(learn(history)["crates/probe/src/lib.rs"]), 2)
                (tests / "flags.rs").write_text("#[test] fn prior() { assert!(probe::flag1()); }\n")
                (tests / "late.rs").write_text("#[test] fn late() { assert!(probe::flag0()); }\n")
                second = first.with_name("campaign-second")
                with self.assertRaises(subprocess.CalledProcessError):
                    plan.run_scope(diff, second)
                self.check_campaign(second, 10, "Prediction inconclusive")
                third = first.with_name("campaign-third")
                with self.assertRaises(subprocess.CalledProcessError):
                    plan.run_scope(diff, third)
                self.check_campaign(third, 10, "Confirmed mutation detector")

    def check_campaign(self, folder, missed, message):
        report = folder / "mutants.out"
        result = json.loads((report / "outcomes.json").read_bytes())
        self.assertEqual(result["missed"], missed)
        self.assertEqual(result["caught"], 2)
        with patch("mutation_history.SLOW_SECONDS", 0):
            self.assertEqual(len(outliers(report)), 12)
        self.assertNotIn(message, (report / "log/baseline.log").read_text())
        logs = [log.read_text() for log in (report / "log").glob("*.log")]
        self.assertTrue(any(message in log for log in logs))
        self.assertFalse(any("failed to connect to jobserver" in log for log in logs))
        with self.assertRaises(ValueError):
            plan.checked_report(report)


if __name__ == "__main__":
    unittest.main()
