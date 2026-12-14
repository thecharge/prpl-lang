"""Negative controls for the same comparators used at push and release time."""
import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "benchmarks/http_ping"))
from verify_report import check_repeat_evidence, compare_baseline, compare_repeat
from check_core_coverage import CRATES, artifacts, enforce, instrumented_cli
from conformance_contracts import compare_engines, spans
from verify_compatibility import check_original, compare_samples, measure


class DeliveryTests(unittest.TestCase):
    def test_rust_mutations_rebuild_the_library_used_by_integration_tests(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "src").mkdir()
            (root / "tests").mkdir()
            (root / "Cargo.toml").write_text(
                '[package]\nname = "mutation_probe"\nversion = "0.1.0"\nedition = "2021"\n'
            )
            source = "pub fn flag() -> bool { true }\n"
            (root / "src/lib.rs").write_text(source)
            (root / "tests/flag.rs").write_text(
                '#[test] fn flag() { assert!(mutation_probe::flag()); '
                'assert!(std::env::var_os("PRPL_BIN").is_none()); }\n'
            )
            (root / "changes.diff").write_text(
                "--- /dev/null\n+++ b/src/lib.rs\n@@ -0,0 +1 @@\n+" + source
            )
            shared = root / "shared"
            shared.write_text("Shared Cargo artifacts must stay untouched.")
            env = dict(os.environ, PRPL_BIN="archive", CARGO_TARGET_DIR=str(shared))
            result = subprocess.run(
                ["bash", ROOT / "scripts/verify_rust_mutations.sh", root, root / "reports"],
                cwd=root, env=env, capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            caught = (root / "reports/mutants.out/caught.txt").read_text()
            self.assertIn("replace flag", caught)
            self.assertEqual((root / "src/lib.rs").read_text(), source)

    def test_original_examples_and_diagnostic_contract(self):
        broken = subprocess.CompletedProcess([], 3, "[]", "")
        with self.assertRaises(ValueError):
            check_original("examples/hello.prpl", "3", 0, broken)
        with self.assertRaises(ValueError):
            check_original("examples/prpl_jq/main.prpl", "3", 0, broken)
        check_original("examples/hello.prpl", "2", 0, subprocess.CompletedProcess([], 0))

    def test_coverage_needs_the_compiled_cli_and_test_harness(self):
        class BuildLog:
            lines = []

            def read_text(self):
                return "\n".join(self.lines)

            def add(self, path, test):
                self.lines.append(json.dumps({
                    "reason": "compiler-artifact", "executable": path,
                    "target": {"name": "prpl"}, "profile": {"test": test},
                }, separators=(",", ":")))

        log = BuildLog()
        log.add("/build/prpl", False)
        with self.assertRaises(ValueError):
            artifacts(log)
        log.add("/build/test-prpl", True)
        self.assertEqual(instrumented_cli(log), "/build/prpl")
        self.assertIn("/build/test-prpl", artifacts(log))
        log.add("/other/prpl", False)
        with self.assertRaises(ValueError):
            artifacts(log)

    def test_no_best_run_selection_or_missing_samples(self):
        before = [100] * 10
        self.assertTrue(compare_samples(before, [106] * 9 + [1])["regression"])
        self.assertFalse(compare_samples(before, [104] * 10)["regression"])
        self.assertFalse(compare_samples(before, [105] * 10)["regression"])
        for bad in ([100] * 9, [0] * 10, [100] * 11):
            with self.assertRaises(ValueError):
                compare_samples(before, bad)

    def test_host_noise_comes_only_from_baseline(self):
        before = [90, 110] * 5
        row = compare_samples(before, [150] * 10)
        self.assertAlmostEqual(row["threshold"], 0.2)
        self.assertTrue(row["regression"])

    def test_oracle_rejects_bad_exit_or_output(self):
        for code in ("print(0)", "print(1); raise SystemExit(2)",
                     "import sys; print(1); print('oops', file=sys.stderr)"):
            with self.assertRaises(ValueError):
                measure([sys.executable, "-c", code], b"1\n")

    def test_replay_rejects_differences_in_each_channel(self):
        vm = subprocess.CompletedProcess([], 0, "pong", "")
        for values in ((1, "pong", ""), (0, "", ""), (0, "pong", "unexpected")):
            with self.assertRaises(ValueError):
                compare_engines(Path("main.prpl"), vm, subprocess.CompletedProcess([], *values))
        with self.assertRaises(ValueError):
            spans([], ["program"], "local")

    def test_http_repeat_cannot_trade_latency_for_pipelining(self):
        def sample(one, pipelined):
            return {"metadata": {"binaries": {"prpl": "same"}}, "summary": {
                f"prpl-ping/{depth}": {"median_rps": rate, "noise_threshold_pct": 5}
                for depth, rate in [(1, one), (32, pipelined)]
            }}
        with contextlib.redirect_stdout(io.StringIO()):
            compare_repeat(sample(100, 100), sample(95, 105))
            with self.assertRaises(ValueError):
                compare_repeat(sample(100, 100), sample(94, 200))
            with self.assertRaises(ValueError):
                compare_repeat(sample(100, 100), sample(200, 94))

    def test_repeat_requires_new_trials_and_soak_from_same_checker(self):
        folder = ROOT / "benchmarks/http_ping"
        review = json.loads((folder / "report.json").read_text())
        recovery = json.loads((folder / "recovery.json").read_text())
        for name in ("baseline.json", "report.json", "failed-repeat.json"):
            previous = json.loads((folder / name).read_text())
            runs = [previous["runs"][0], *recovery["runs"][1:]]
            for part, value in (("runs", runs), ("soak", previous["soak"])):
                with self.subTest(name=name, part=part), self.assertRaisesRegex(ValueError, "reused measurements"):
                    check_repeat_evidence(review, {**recovery, part: value})
        duplicate = {**recovery["runs"][0], "pair": 2}
        with self.assertRaisesRegex(ValueError, "reused measurements"):
            check_repeat_evidence(review, {**recovery, "runs": [*recovery["runs"], duplicate]})
        recovery["metadata"]["checker_sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "different compiler source"):
            check_repeat_evidence(review, recovery)

    def test_coverage_blocks_each_crate_and_empty_branch_sets(self):
        for metric, bad in (("lines", [84, 100]), ("branches", [79, 100]), ("branches", [0, 0])):
            rows = {name: {"lines": [100, 100], "branches": [100, 100]} for name in CRATES}
            rows["prpl-check"][metric] = bad
            with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(ValueError):
                enforce(rows)

    def test_noisy_candidate_cannot_relax_original_http_baseline(self):
        reviewed = json.loads((ROOT / "benchmarks/http_ping/report.json").read_text())
        with contextlib.redirect_stdout(io.StringIO()):
            compare_baseline(reviewed)
            row = reviewed["summary"]["prpl-ping/32"]
            row.update(median_rps=3_000_000, noise_threshold_pct=99)
            with self.assertRaisesRegex(ValueError, "regression"):
                compare_baseline(reviewed)

    def test_same_host_recovery_without_a_second_machine(self):
        folder = ROOT / "benchmarks/http_ping"
        command = [sys.executable, "-B", folder / "verify_report.py", "--compiler-source", ROOT,
                   "--repeat"]
        result = subprocess.run([*command, folder / "recovery.json"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        for name, reason in [("failed-repeat.json", "regression"), ("report.json", "reused measurements")]:
            result = subprocess.run([*command, folder / name], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(reason, result.stderr)

    def test_recorded_failure_still_exceeds_the_reviewed_limit(self):
        folder = ROOT / "benchmarks/http_ping"
        reviewed = json.loads((folder / "report.json").read_text())
        failed = json.loads((folder / "failed-repeat.json").read_text())
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaisesRegex(ValueError, "regression"):
            compare_repeat(reviewed, failed)


if __name__ == "__main__":
    unittest.main()
