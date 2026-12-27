"""Verify concurrency limits, test ordering and measurement integrity."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from test_pipeline import plan, probe
from measure_mutations import baseline, benchmark_scope
from mutation_cargo import baseline_build


class Scheduling(unittest.TestCase):
    def test_measurement_scopes_use_the_reviewed_release_base(self):
        for runtime in (False, True):
            with patch.object(plan, "git", return_value=b"changed") as git:
                diff, _ = benchmark_scope("candidate", None, runtime, "pinned")
                self.assertEqual(diff, b"changed")
                self.assertEqual(git.call_args.args[3:6], ("pinned", "candidate", "--"))

    def test_interrupted_worker_scratch_belongs_to_the_supervisor(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / "source"
            source.mkdir()
            keep = root / "unrelated"
            keep.touch()
            # Simulate a process that records its scratch and fails before testing.
            cargo = root / "cargo"
            cargo.write_text('#!/bin/sh\nprintf "%s" "$TMPDIR" > "$CAPTURE"\nexit 9\n')
            cargo.chmod(0o700)
            capture = root / "scratch-path"
            env = dict(os.environ, PATH=f"{root}:{os.environ['PATH']}", CAPTURE=str(capture))
            with tempfile.TemporaryDirectory(dir=root) as work:
                command = ["bash", plan.DRIVER, work, root / "report"]
                result = subprocess.run(command, cwd=source, env=env, capture_output=True)
                self.assertEqual(result.returncode, 9, result.stderr)
                scratch = Path(capture.read_text())
                self.assertEqual(scratch.parent, Path(work).resolve())
                self.assertFalse(scratch.exists())
                scratch.mkdir()
                (scratch / "unfinished").touch()
            self.assertFalse(scratch.exists())
            self.assertTrue(keep.exists())

    def test_scratch_does_not_inherit_checkout_ignore_rules(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / "probe"
            diff = probe(root)
            (root / ".gitignore").write_text("/target/\n/dist/\n")
            (root / "dist").mkdir()
            (root / "dist/old-release").touch()
            output = root / "target"
            output.mkdir()
            scratch = output / "sample"
            scratch.mkdir()
            check = ["git", "check-ignore", "--no-index", "-q", "--", "lib.prpl"]
            subprocess.run(check, cwd=scratch, check=True)
            fixture = root / "crates/probe/tests/flags.rs"
            with fixture.open("a") as stream:
                stream.write(r'''
#[test]
fn isolated_git() {
    let copied = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    assert!(!copied.join("dist/old-release").exists());
    assert!(copied.join("Cargo.lock").exists());
    let base = std::env::temp_dir();
    let dir = base.join(format!("package-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| std::process::Command::new("git")
        .current_dir(&dir).args(args).output().unwrap().status;
    assert!(!git(&["rev-parse", "--show-toplevel"]).success());
    assert!(git(&["init", "-q"]).success());
    let check = ["check-ignore", "--no-index", "-q", "--", "lib.prpl"];
    assert_eq!(git(&check).code(), Some(1));
    std::fs::write(dir.join(".gitignore"), "lib.prpl\n").unwrap();
    assert!(git(&check).success());
    std::fs::remove_dir_all(dir).unwrap();
}
''')
            with patch.object(plan, "ROOT", root), patch.dict(
                os.environ, {"PROBE_RESULTS": temp, "CARGO_MUTANTS_JOBS": "1"}
            ):
                plan.run_scope(diff, output / "report")
            plan.checked_report(output / "report/mutants.out")

    def test_only_the_single_baseline_can_use_all_cpus(self):
        packages = ["--package=alpha", "--package=beta"]
        build = ["nextest", "run", "--no-run"]
        cpus = subprocess.check_output(["nproc"], text=True).strip()
        self.assertEqual(baseline_build(build + packages), build + packages + ["--build-jobs", cpus])
        self.assertEqual(baseline_build(build[:2] + packages), build[:2] + packages + ["--test-threads", cpus])
        for args in (build + packages[:1], build[:2] + packages[:1], ["metadata"]):
            self.assertEqual(baseline_build(args), args)

    def test_multi_package_baseline_builds_both_targets(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            probe(root)
            (root / "Cargo.toml").write_text('[workspace]\nmembers=["crates/*"]\nresolver="2"\n')
            extra = root / "crates/extra/src"
            extra.mkdir(parents=True)
            (extra.parent / "Cargo.toml").write_text('[package]\nname="extra"\nversion="0.1.0"\nedition="2021"\n')
            (extra / "lib.rs").write_text("#[test] fn sibling() {}")
            args = ["nextest", "run", "--no-run", "--offline", "--package=probe", "--package=extra"]
            env = dict(os.environ, CARGO_TARGET_DIR="target", CARGO_BUILD_JOBS="1")
            result = subprocess.run(["cargo", *baseline_build(args)], cwd=root, env=env,
                                    check=True, capture_output=True, text=True)
            for package in ("probe", "extra"):
                self.assertIn("Compiling " + package, result.stderr)

    def test_baseline_starts_slow_suites_first_and_keeps_all_tests(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            probe(root)
            tests = root / "crates/probe/tests"
            (tests / "flags.rs").write_text("#[test] fn quick() {}")
            (tests / "runtime.rs").write_text("#[test] fn both_books_compile() {}")
            command = ["nextest", "run", "--package=probe", f"--tool-config-file=prpl:{plan.TEST_POLICY}"]
            env = dict(os.environ, CARGO_TARGET_DIR="target", CARGO_TERM_COLOR="never")
            with patch.dict(os.environ, PRPL_MUTATION_CPUS="1"):
                full = baseline_build(command, unmutated=True)
                self.assertEqual(full[-2:], ["--test-threads", "1"])
                self.assertEqual(baseline_build(command), command)
                self.assertEqual(baseline_build(command + ["--no-run"], unmutated=True)[-2:],
                                 ["--build-jobs", "1"])
            result = subprocess.run(["cargo", *full], cwd=root, env=env, text=True, capture_output=True)
            log = result.stdout + result.stderr
            self.assertEqual(result.returncode, 0, log)
            self.assertEqual(baseline(log).total(), 2)
            self.assertLess(log.index("::runtime both_books_compile"), log.index("::flags quick"))

    def test_worker_reuses_only_its_own_incremental_build(self):
        script = """
        set -eu
        source "$1"
        options=()
        configure_mutation_builds "$(dirname "$1")"
        cargo test --offline --no-run -vv 2>&1
        """
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            for name in ("left", "right"):
                worker = root / name
                probe(worker)
                command = ["bash", "-c", script, "cache", plan.WORKER_POLICY]
                env = dict(os.environ, CARGO_TARGET_DIR=str(root / "shared"), CARGO_INCREMENTAL="0")
                cold, warm = [subprocess.check_output(command, cwd=worker, env=env, text=True) for _ in range(2)]
                self.assertIn("Compiling probe", cold)
                self.assertIn("incremental=", cold)
                self.assertIn("Fresh probe", warm)
                self.assertNotIn("Compiling probe", warm)
                self.assertFalse((root / "shared").exists())

    def test_worker_budget(self):
        script = """
        source "$1"
        options=()
        schedule_mutations "$2" "$3" || exit 2
        echo "$jobs $CARGO_BUILD_JOBS $NEXTEST_TEST_THREADS $RAYON_NUM_THREADS ${options[*]}"
        """
        for requested, available, workers, slots in [(4, 16, 4, 4), (8, 1, 1, 1), (3, 8, 3, 2), (0, 4, 0, 0)]:
            result = subprocess.run(["bash", "-c", script, "budget", plan.WORKER_POLICY,
                                     str(requested), str(available)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0 if workers else 2)
            if workers:
                self.assertEqual(result.stdout.strip(),
                                 f"{workers} {slots} {slots} {slots} --jobserver=true --jobserver-tasks={available}")

    def test_order_and_late_failure(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            probe(root)
            tests = root / "crates/probe/tests"
            (tests / "flags.rs").write_text("#[test] fn quick() {}")
            (tests / "builtin_reference.rs").write_text(
                'mod embedded_catalog { #[test] fn package_permissions() {} }\n'
                '#[test] fn executable_builtin_catalog() { assert!(std::env::var_os("FAIL_LATE").is_none()); }')
            command = ["cargo", "nextest", "run", "--test-threads=1", "--max-fail=1:immediate",
                       "--tool-config-file", f"prpl:{plan.TEST_POLICY}"]
            env = dict(os.environ, CARGO_TARGET_DIR="target", CARGO_TERM_COLOR="never")
            for fail in (True, False):
                result = subprocess.run(command, cwd=root, text=True, capture_output=True,
                                        env=dict(env, FAIL_LATE="1") if fail else env)
                log = result.stdout + result.stderr
                self.assertEqual(result.returncode != 0, fail, log)
                quick = log.index("::flags quick")
                self.assertLess(log.index("embedded_catalog::package_permissions"), quick)
                self.assertLess(quick, log.index("::builtin_reference executable_builtin_catalog"))
                if not fail:
                    self.assertEqual(baseline(log).total(), 3)
                    for bad in ("1 skipped", "10 skipped"):
                        with self.assertRaises(ValueError):
                            baseline(log.replace("0 skipped", bad))


if __name__ == "__main__":
    unittest.main()
