"""Use real libtest binaries to exercise all pristine bundle controls."""

from copy import deepcopy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import mutation_build as build
import mutation_bundle_controls as controls
import release_receipts as receipts


def workspace(work):
    source = work / "source"
    package = source / "crates/probe"
    (package / "src").mkdir(parents=True)
    (package / "tests").mkdir()
    (source / "Cargo.toml").write_text('[workspace]\nresolver="2"\nmembers=["crates/probe"]\n')
    (package / "Cargo.toml").write_text('[package]\nname="probe"\nversion="0.1.0"\nedition="2024"\n')
    (package / "src/lib.rs").write_text("""
#[test] fn unit() {}
#[test] #[ignore] fn still_observed() { std::fs::write("observed", "yes").unwrap(); }
""")
    (package / "src/main.rs").write_text('fn main() { print!("pristine"); }')
    (package / "tests/launch.rs").write_text("""
#[test]
fn launch() {
    let path = std::path::Path::new(env!("CARGO_BIN_EXE_probe"));
    let target = std::env::var("CARGO_TARGET_DIR").unwrap();
    assert_eq!(path, std::path::Path::new(&target).join("debug/probe"));
    assert!(std::env::var_os("PRPL_BIN").is_none());
    assert!(std::env::var_os("PRPL_RUST_CASE").is_none());
    assert_eq!(std::process::Command::new(path).output().unwrap().stdout, b"pristine");
    assert!(!std::path::Path::new("fail").exists());
}
""")
    (work / "inventory.json").write_text(json.dumps([dict(package="probe")]))
    target = work / "target/baseline"
    env = dict(build.build_env(work, 1), CARGO_TARGET_DIR=str(target))
    subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=source, env=env, check=True)
    result = build.compile_group(work, build.command(["probe"], work, 1), env, "baseline")
    result.check_returncode()
    binaries = build.binaries(result.stdout, source, target, {"probe"})
    tests = build.test_inventory(binaries, source, env)
    return [dict(package=p, kind=k, name=n, path=str(path), tests=tests[p, k, n])
            for (p, k, n), path in binaries.items()]


class BaselineTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.work = Path(cls.enterClassContext(tempfile.TemporaryDirectory())).resolve()
        cls.records = workspace(cls.work)
        cls.targets = controls.targets_from_records(cls.records)
        cls.expected = controls.manifest(cls.targets)

    def run_baseline(self):
        return controls.baseline(self.work, self.targets, jobs=2, timeout=30)

    def private_cache(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(receipts, "TRUST", root / "trust"))
        self.enterContext(patch.object(receipts, "CACHE", root / "cache"))
        return receipts.CACHE / controls.PURPOSE

    def resumed(self, key="fixture"):
        return controls.baseline(self.work, self.targets, jobs=1, timeout=30, cache_key=key)

    def test_interrupted_pass_reuses_only_completed_harnesses(self):
        cache = self.private_cache()
        marker = self.work / "source/crates/probe/fail"
        marker.touch()
        try:
            with self.assertRaisesRegex(ValueError, "launch"):
                self.resumed()
        finally:
            marker.unlink()
        saved = [receipts.load(path, controls.PURPOSE)["control"] for path in cache.glob("*.json")]
        self.assertIn(self.expected[1] | {"passed": 2}, saved)
        self.assertNotIn("probe/test/launch", {row["target"] for row in saved})
        with patch.object(controls, "run_target", wraps=controls.run_target) as ran:
            report = self.resumed({"probe": "fixture"})
            self.assertIn("test", {call.args[1].key[1] for call in ran.call_args_list})
            self.assertNotIn("lib", {call.args[1].key[1] for call in ran.call_args_list})
            ran.reset_mock()
            self.assertEqual(self.resumed(), report)
            ran.assert_not_called()
            self.assertEqual(self.resumed(None), report)
            self.assertEqual(ran.call_count, 3)

    def test_missing_tampered_swapped_and_stale_controls_are_reexecuted(self):
        cache = self.private_cache()
        report = self.resumed()
        first, second, third = sorted(cache.glob("*.json"))
        first.write_bytes(second.read_bytes())
        second.write_bytes(b"{}")
        third.unlink()
        with patch.object(controls, "run_target", wraps=controls.run_target) as ran:
            self.assertEqual(self.resumed(), report)
            self.assertEqual(ran.call_count, 3)
            ran.reset_mock()
            invalid = json.loads(second.read_bytes())
            invalid["mac"] = "0" * 64
            second.write_bytes(receipts.encode(invalid))
            self.assertEqual(self.resumed(), report)
            self.assertEqual(ran.call_count, 1)
            self.assertEqual(self.resumed({"probe": "changed"}), report)
            self.assertEqual(ran.call_count, 4)
        with self.assertRaisesRegex(ValueError, "identity"):
            self.resumed({})

    def test_cache_checks_companion_and_harness_bytes(self):
        self.private_cache()
        report = self.resumed()
        companion = self.work / "target/baseline/debug/probe"
        original = companion.read_bytes()
        try:
            companion.write_bytes(original.replace(b"pristine", b"modified"))
            with self.assertRaisesRegex(ValueError, "launch"):
                self.resumed()
        finally:
            companion.write_bytes(original)
        harness = self.targets[1].path
        original = harness.read_bytes()
        try:
            harness.write_bytes(original + b"extra")
            with patch.object(controls, "run_target", wraps=controls.run_target) as ran:
                self.assertNotEqual(self.resumed(), report)
                self.assertEqual(ran.call_count, 1)
                self.assertEqual(ran.call_args.args[1].path, harness)
        finally:
            harness.write_bytes(original)
        self.assertEqual(self.resumed(), report)

    def test_change_during_execution_cannot_create_a_receipt(self):
        cache = self.private_cache()
        companion = self.work / "target/baseline/debug/probe"
        original = companion.read_bytes()
        execute = controls.run_target

        def altered(*args):
            passed = execute(*args)
            companion.write_bytes(original + b"changed")
            return passed

        try:
            with patch.object(controls, "run_target", altered), self.assertRaisesRegex(ValueError, "companion"):
                self.resumed()
            self.assertEqual(list(cache.glob("*.json")), [])
        finally:
            companion.write_bytes(original)
        self.assertEqual(controls.verify(self.resumed(), self.expected), 3)

    def test_integration_failure_recovery_and_full_inventory(self):
        package = self.work / "source/crates/probe"
        marker = package / "fail"
        marker.touch()
        with self.assertRaisesRegex(ValueError, "launch"):
            self.run_baseline()
        marker.unlink()
        with patch.dict(os.environ, PRPL_BIN="stale", PRPL_RUST_CASE="42", RUST_TEST_NOCAPTURE="1"):
            report = self.run_baseline()
        self.assertEqual(controls.verify(report, self.expected), 3)
        self.assertEqual((package / "observed").read_text(), "yes")
        self.assertEqual([(r["target"], r["passed"]) for r in report], [
            ("probe/bin/probe", 0), ("probe/lib/probe", 2), ("probe/test/launch", 1)])

    def test_omitted_target_or_named_test_and_changed_binary(self):
        for targets in (self.targets[1:], self.targets[:-1], self.targets * 2):
            with self.assertRaises(ValueError):
                controls.baseline(self.work, targets, jobs=1, timeout=30)
        records = deepcopy(self.records)
        next(r for r in records if r["kind"] == "lib")["tests"].pop()
        with self.assertRaisesRegex(ValueError, "inventory"):
            controls.baseline(self.work, controls.targets_from_records(records), jobs=1, timeout=30)
        with self.assertRaises(ValueError):
            controls.targets_from_records(self.records * 2)
        with self.assertRaises(ValueError):
            controls.targets_from_records([dict(self.records[0], path=sys.executable)])
        self.assertEqual(controls.verify(self.run_baseline(), self.expected), 3)

    def test_receipt_rejects_missing_extra_reordered_or_partial_controls(self):
        report = self.run_baseline()
        bad = [[], report[1:], report * 2, list(reversed(report))]
        for value in (dict(passed=True), dict(sha256="0" * 64), dict(tests=[]), dict(target="probe/test/other")):
            bad.append([*report[:-1], {**report[-1], **value}])
        for changed in bad:
            with self.assertRaises(ValueError):
                controls.verify(changed, self.expected)
        with self.assertRaises(ValueError):
            controls.verify([], [])
        self.assertEqual(controls.verify(json.loads(json.dumps(report)), self.expected), 3)

    def test_empty_harness_cannot_hide_ignored_or_failed_tests(self):
        prefix = b"running 0 tests\n\ntest result: ok. 0 passed; 0 failed; "
        summary = prefix + b"0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
        for status, output in [(7, summary), (0, b""), (0, summary.replace(b"0 filtered", b"1 filtered"))]:
            with self.assertRaises(ValueError):
                controls.check_empty(subprocess.CompletedProcess([], status, stdout=output))
        controls.check_empty(subprocess.CompletedProcess([], 0, stdout=summary))


if __name__ == "__main__":
    unittest.main()
