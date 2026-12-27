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
