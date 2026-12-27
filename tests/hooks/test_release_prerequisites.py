"""The native task runner must stop before compiling if a required tool is absent."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import release_prerequisites as doctor


class Prerequisites(unittest.TestCase):
    def setUp(self):
        # A nested runner must never overwrite its caller's report or join its spans.
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("PRPL_TASK_")}
        self.env.update(PRPL_BENCH_MODE="all", PRPL_EXCLUDE_TESTS="")

    def test_missing_mutator_prevents_compilation_and_recovery(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            trace = folder / "preflight.jsonl"
            # Restrict only this invocation's path. A compiler invocation would leave a marker.
            (folder / "python3").symlink_to(sys.executable)
            for name in ("bash", "sh", "git", "awk", "mktemp", "mkdir", "readlink", "rm"):
                (folder / name).symlink_to(shutil.which(name))
            for name in ("cargo", "rustc"):
                path = folder / name
                path.write_text(f"#!/bin/sh\n/usr/bin/touch '{folder}/started'\nexit 1\n")
                path.chmod(0o755)
            result = subprocess.run([runner, "--report", trace, "preflight"], cwd=ROOT, timeout=30,
                                    env=dict(self.env, PATH=work), text=True, capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("mutastic", result.stderr + result.stdout)
            self.assertFalse((folder / "started").exists())
            rows = list(map(json.loads, trace.read_text().splitlines()))
            self.assertTrue(any("release-doctor" in row["name"] and row["status"] == "ERROR" for row in rows))
            recovery = folder / "recovery.jsonl"
            result = subprocess.run([runner, "--report", recovery, "release-doctor"], cwd=ROOT, timeout=60,
                                    env=self.env, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
            recovered = list(map(json.loads, recovery.read_text().splitlines()))
            self.assertTrue(any(row["name"] == "task.release-doctor" for row in recovered))
            self.assertTrue(all(row["status"] == "OK" for row in recovered))
            self.assertTrue({row["trace_id"] for row in rows}.isdisjoint(row["trace_id"] for row in recovered))

    def test_worker_stops_before_build_on_missing_tools(self):
        # Run only the real preflight function. Never invoke release or publication.
        worker = (ROOT / "scripts/release_worker.sh").read_text()
        body = worker[worker.index("run_preflight() {"):worker.index("run_sources() {")]
        with tempfile.TemporaryDirectory() as work:
            for reuse in ("0", "1"):
                env = dict(self.env, evidence=work, CHROME_PATH=work, PAGES_ONLY="0",
                           EXCLUDE_TESTS="", BENCH_MODE="all", REUSE_REHEARSAL=reuse)
                result = subprocess.run(["bash", "-ec", body + "\nrun_preflight"], cwd=ROOT,
                                        env=env, timeout=15, capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("CHROME_PATH", result.stderr)

    def test_missing_host_tools_are_reported_before_any_probe(self):
        missing = {"podman", "go", "perl", "size", "objdump", "readelf", "openssl", "dpkg-deb"}
        find = shutil.which
        with patch.object(doctor.shutil, "which", lambda name, **kw: None if name in missing else find(name, **kw)), \
                patch.object(doctor, "output") as probe:
            with self.assertRaises(ValueError) as error:
                doctor.verify()
            probe.assert_not_called()
        for name in missing:
            self.assertIn(name, str(error.exception))

    def test_http_requires_separate_rootless_image_and_cpus(self):
        with patch.object(doctor, "output", return_value="false v2"):
            with self.assertRaisesRegex(ValueError, "rootless Podman"):
                doctor.check_http()
        with patch.object(doctor, "output", return_value="true v2") as probe, \
                patch.object(os, "sched_getaffinity", return_value={2, 4, 6, 8, 10}):
            with self.assertRaisesRegex(ValueError, "12"):
                doctor.check_http()
            probe.assert_called_with("podman", "image", "inspect", "--format", "{{.Id}}", "ubuntu:24.04")

    def test_sdk_and_coverage_paths_are_required(self):
        with tempfile.TemporaryDirectory() as work:
            with patch.dict(os.environ, PRPL_C61_SDK=str(Path(work) / "missing")):
                with self.assertRaises(FileNotFoundError):
                    doctor.check_sdk()
            with patch.object(doctor, "output", side_effect=["host: linux", work]):
                with self.assertRaisesRegex(ValueError, "llvm-cov"):
                    doctor.check_coverage()

    def test_editor_tool_version_requires_reinstallation(self):
        with tempfile.TemporaryDirectory() as work:
            web = Path(work)
            path = web / "node_modules/typescript/package.json"
            path.parent.mkdir(parents=True)
            packages = {"": {"devDependencies": {"typescript": "^6"}},
                        "node_modules/typescript": {"version": "6.0.2"}}
            (web / "package-lock.json").write_text(json.dumps({"packages": packages}))
            path.write_text(json.dumps({"name": "typescript", "version": "6.0.1"}))
            with self.assertRaisesRegex(ValueError, "typescript 6.0.2"):
                doctor.check_web(web)
            path.write_text(json.dumps({"name": "typescript", "version": "6.0.2"}))
            doctor.check_web(web)

    def test_exclusions_prevent_release(self):
        with patch.dict(os.environ, PRPL_EXCLUDE_TESTS="nextest"):
            self.assertIn("Full release requires every test and benchmark", list(doctor.host_errors()))


if __name__ == "__main__":
    runner = Path(sys.argv.pop(1)).absolute()
    unittest.main()
