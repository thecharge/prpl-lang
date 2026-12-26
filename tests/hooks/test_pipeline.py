"""Measure real parallel mutation work and reject stale verification evidence."""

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
import mutation_plan as plan
import release_scope as scope


def probe(root):
    package = root / "crates/probe"
    (package / "src").mkdir(parents=True)
    (package / "tests").mkdir()
    (root / ".cargo").mkdir()
    config = (ROOT / ".cargo/mutants.toml").read_bytes()
    (root / ".cargo/mutants.toml").write_bytes(config)
    (root / "Cargo.toml").write_text('[workspace]\nmembers=["crates/probe"]\nresolver="2"\n')
    (package / "Cargo.toml").write_text('[package]\nname="probe"\nversion="0.1.0"\nedition="2021"\n')
    source = "".join(f"pub fn flag{i}() -> bool {{ true }}\n" for i in range(12))
    (package / "src/lib.rs").write_text(source)
    (package / "tests/flags.rs").write_text(
        '#[test] fn linked() {\n'
        'let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();\n'
        'assert!(std::env::current_exe().unwrap().starts_with(root.join("target")));\n'
        'assert!(cfg!(debug_assertions));\n'
        'let cached = root.join("target/debug/incremental");\n'
        'assert!(cached.read_dir().unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with("probe-")));\n'
        'let path = std::path::PathBuf::from(std::env::var_os("PROBE_RESULTS").unwrap());\n'
        'let flags = [' + ",".join(f"probe::flag{i}()" for i in range(12)) + '];\n'
        'if let Some(index) = flags.iter().position(|v| !v) {\n'
        'let now = || std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();\n'
        'let start = now();\n'
        'let worker = root.file_name().unwrap().to_string_lossy();\n'
        # A fixed sleep can miss the second worker under build load. Require both
        # executables to reach the mutated branch before the first one exits.
        'if let Some(dir) = std::env::var_os("PROBE_SYNC") {\n'
        'let barrier = std::path::PathBuf::from(dir);\n'
        'std::fs::create_dir_all(barrier.join(worker.as_ref())).unwrap();\n'
        'let wait = std::time::Instant::now();\n'
        'while barrier.read_dir().unwrap().count() < 2 {\n'
        'assert!(wait.elapsed().as_secs() < 4, "missing second worker");\n'
        'std::thread::sleep(std::time::Duration::from_millis(5)); } }\n'
        'std::fs::write(path.join(index.to_string()), format!("{start} {} {worker}", now())).unwrap(); }\n'
        + "".join(f"assert!(probe::flag{i}());\n" for i in range(12)) + "}\n"
    )
    def run(*args):
        return subprocess.check_output(args, cwd=root)
    run("git", "init", "-q")
    run("cargo", "generate-lockfile", "--offline")
    run("git", "add", ".")
    run("git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "test: probe")
    return run("git", "show", "--format=", "HEAD", "--", "crates/probe/src")


class Pipeline(unittest.TestCase):
    def test_isolated_workers_and_identical_scopes(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "probe"
            diff = probe(root)
            output = Path(work) / "results"
            output.mkdir()
            workers = Path(work) / "workers"
            workers.mkdir()
            barrier = Path(work) / "arrivals"
            barrier.mkdir()
            with patch.object(plan, "ROOT", root), patch.dict(os.environ, {
                "PROBE_RESULTS": str(workers), "CARGO_MUTANTS_JOBS": "2",
                "PROBE_SYNC": str(barrier),
            }):
                results = plan.verify([("release", diff), ("push", diff)], root / "Cargo.lock", output)
                self.assertEqual([r["action"] for r in results], ["executed", "reused"])
                intervals = [p.read_text().split() for p in workers.iterdir()]
                self.assertEqual(len(intervals), 12)
                self.assertEqual({name for _, _, name in intervals}, {p.name for p in barrier.iterdir()})
                self.assertEqual(len({name for _, _, name in intervals}), 2)
                self.assertTrue(any(
                    a != b and int(start) < int(other_end) and int(other_start) < int(end)
                    for start, end, a in intervals for other_start, other_end, b in intervals
                ), "Two isolated workers must execute changed code concurrently")
                self.assertFalse((output / "push").exists())
                print(json.dumps(results), flush=True)
                folder = output / "release/mutants.out"
                path = folder / "outcomes.json"
                valid = path.read_bytes()
                report = json.loads(valid)
                self.assertEqual(report["caught"], 12)
                for row in report["outcomes"]:
                    argv = row["phase_results"][-1]["argv"]
                    self.assertIn("nextest", argv)
                    self.assertIn("--max-fail=1:immediate", argv)
                for change in ({"end_time": None}, {"timeout": 1}, {"missed": 1},
                               {"outcomes": report["outcomes"][:-1]}):
                    path.write_text(json.dumps({**report, **change}))
                    with self.assertRaises(ValueError):
                        plan.checked_report(folder)
                path.write_bytes(valid)
                self.assertEqual(plan.checked_report(folder), results[0]["reports"])

    def test_changed_scope_and_missing_report_force_execution(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work) / "probe"
            diff = probe(root)
            output = Path(work) / "results"
            output.mkdir()
            workers = Path(work) / "workers"
            workers.mkdir()

            def scopes():
                yield "release", diff
                (output / "release/mutants.out/outcomes.json").unlink()
                yield "missing", diff
                yield "changed", b"".join(diff.splitlines(True)[:-11]).replace(b"+1,12 @@", b"+1,1 @@")

            with patch.object(plan, "ROOT", root), patch.dict(os.environ, {
                "PROBE_RESULTS": str(workers), "CARGO_MUTANTS_JOBS": "2",
            }):
                results = plan.verify(scopes(), root / "Cargo.lock", output)
                self.assertEqual([r["action"] for r in results], ["executed"] * 3)
                self.assertNotEqual(results[1]["identity"], results[2]["identity"])
                report = json.loads((output / "changed/mutants.out/outcomes.json").read_bytes())
                self.assertEqual(report["caught"], 1)

    def test_input_changes_invalidate_identity(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            candidate = root / "candidate"
            candidate.write_text("first")
            with patch.object(plan, "git", return_value=b""):
                initial = plan.identity(b"diff", candidate)
                self.assertNotEqual(initial, plan.identity(b"edit", candidate))
                with patch.dict(os.environ, {"CARGO_MUTANTS_JOBS": "123"}):
                    self.assertNotEqual(initial, plan.identity(b"diff", candidate))
                for setting in ("DRIVER", "WORKER_POLICY", "TEST_POLICY"):
                    with patch.object(plan, setting, candidate):
                        self.assertNotEqual(initial, plan.identity(b"diff", candidate))
                with patch.object(plan, "TOOLS", ("cargo",)):
                    self.assertNotEqual(initial, plan.identity(b"diff", candidate))
                candidate.write_text("second")
                self.assertNotEqual(initial, plan.identity(b"diff", candidate))
                candidate.write_text("first")
                self.assertEqual(initial, plan.identity(b"diff", candidate))

    def test_deadline_prevents_later_actions_and_cleans_up(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            marker = root / "later"
            with patch.object(scope, "DELIVERY_SECONDS", 0.3), patch.object(scope, "CLEANUP_RESERVE", 0.1):
                result = scope.run(["bash", "-c", 'sleep 10 && touch "$1"', "test", str(marker)], root)
            self.assertEqual(result, 124)
            self.assertFalse(marker.exists())
            evidence = json.loads((root / "cleanup.json").read_text())
            self.assertEqual(evidence["exit"], 124)
            self.assertFalse(Path(evidence["temporary"]).exists())

    def test_cleanup_cannot_restart_the_budget(self):
        with patch.object(scope.subprocess, "check_output") as call:
            errors = scope.clean_engine("docker", ["owned"], 0)
            self.assertIn("deadline", errors[0])
            call.assert_not_called()
        with patch.object(scope.time, "monotonic", return_value=100):
            self.assertEqual(scope.remaining(103, 30), 3)
            self.assertEqual(scope.remaining(200, 30), 30)

    def test_permission_and_job_count_preflight(self):
        for command in (["scripts/publish_pages.sh"], ["scripts/release_worker.sh"]):
            result = subprocess.run(["bash", *command], cwd=ROOT, capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn("permission", result.stderr)
        result = subprocess.run(["bash", "scripts/release_worker.sh", "--allow-pages-worktree"],
                                cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)
        self.assertIn("requires --reuse-rehearsal", result.stderr)
        for count in ("0", "-1", "two", "auto"):
            result = subprocess.run(["bash", "scripts/release_worker.sh", "--dry-run", "--jobs", count],
                                    cwd=ROOT, capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn("Invalid worker count", result.stderr)


if __name__ == "__main__":
    unittest.main()
