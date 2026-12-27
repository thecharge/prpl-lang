"""A failed release retains the stage, revision, elapsed time and build size."""

import json
import os
import shutil
import signal
import subprocess
import time
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from release_graph import FILES, snapshot, validate
from release_graph_fixture import rehearsal
from release_stages import record
from compare_release_stages import compare, DELIVERY_SECONDS


class StageReports(unittest.TestCase):
    def test_interrupted_distribution_cannot_record_a_pass(self):
        scripts = Path(__file__).resolve().parents[2] / "scripts"
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            checkout = root / "repo"
            tools = checkout / "scripts"
            tools.mkdir(parents=True)
            for name in ("verify_release.sh", "release_toolchain.sh", "release_stages.py", "release_graph.py", "release_plan.prpl", *FILES):
                shutil.copy2(scripts / name, tools / name)
            (checkout / "target/debug").mkdir(parents=True)
            (checkout / "target/debug/prpl").symlink_to(scripts.parent / "target/debug/prpl")
            (checkout / "Cargo.toml").write_text('version = "1.0.0-test"\n')
            (tools / "mutation_qualification.py").write_text("import sys\nassert sys.argv[1:] == ['verify']\n")
            (tools / "package_stage.sh").write_text('export PRPL_BIN="$ROOT/scripts/verify_deep.sh"\n')
            deep = tools / "verify_deep.sh"
            deep.write_text('#!/bin/bash\ntouch "$PRPL_RELEASE_EVIDENCE/ready"\nexec sleep 60\n')
            deep.chmod(0o700)
            for args in (["init", "-q"], ["add", "."],
                         ["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "test: fixture"]):
                subprocess.run(["git", *args], cwd=checkout, check=True)
            env = dict(os.environ, PRPL_RELEASE_EVIDENCE=work)
            for key in ("PRPL_COMPILER_SHA256", "PRPL_TASK_TRACE_DIR"):
                env.pop(key, None)
            with subprocess.Popen([tools / "verify_release.sh"], cwd=checkout, env=env, start_new_session=True) as proc:
                deadline = time.monotonic() + 10
                while not (root / "ready").exists() and proc.poll() is None and time.monotonic() < deadline:
                    time.sleep(0.05)
                if proc.poll() is None:
                    os.killpg(proc.pid, signal.SIGTERM)
                self.assertEqual(proc.wait(timeout=10), 143)
            receipt = json.loads((root / "distribution.json").read_text())
            self.assertEqual([row["exit"] for row in receipt["stages"]], [0, 143])

    def test_comparison_requires_two_complete_runs(self):
        with tempfile.TemporaryDirectory() as work:
            old, new = Path(work) / "old", Path(work) / "new"
            for root in (old, new):
                root.mkdir()
                cleanup = {"exit": 0, "errors": [], "elapsed_seconds": 10,
                           "limit_seconds": DELIVERY_SECONDS, "owner": root.name}
                (root / "cleanup.json").write_text(json.dumps(cleanup))
                rehearsal(root, root.name, root.name, reorder=root == new)
            receipt = new / "distribution.json"
            expected = {key for jobs in validate(snapshot()).values() for key in jobs}
            compared = compare(old, new)["comparison"]
            self.assertEqual({row["stage"] for row in compared}, expected)
            self.assertEqual(len(compared), len(expected))
            with self.assertRaises(ValueError):
                compare(old, old)
            for change in ({"owner": old.name}, {"elapsed_seconds": DELIVERY_SECONDS + 1},
                           {"elapsed_seconds": None}, {"limit_seconds": DELIVERY_SECONDS + 1},
                           {"elapsed_seconds": 1e-12}, {"elapsed_seconds": float("nan")}):
                (new / "cleanup.json").write_text(json.dumps({**cleanup, **change}))
                with self.assertRaises(ValueError):
                    compare(old, new)
            (new / "cleanup.json").write_text(json.dumps(cleanup))
            data = json.loads(receipt.read_text())
            data["stages"][-1]["exit"] = 17
            receipt.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                compare(old, new)
            data["stages"].pop()
            receipt.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                compare(old, new)

    def test_records_success_and_failure(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            builds = root / "build"
            builds.mkdir()
            receipt = root / "stages.json"
            record(receipt, "first", "compile", 0, [builds])
            (builds / "compiled").write_bytes(b"p" * 100000)
            record(receipt, "first", "verify", 0, [builds])
            with self.assertRaises(ValueError):
                record(receipt, "different", "verify", 0, [builds])
            record(receipt, "first", None, 17, [builds])
            rows = json.loads(receipt.read_text())["stages"]
            self.assertEqual([(r["stage"], r["exit"]) for r in rows], [("compile", 0), ("verify", 17)])
            self.assertGreater(rows[0]["end_bytes"], rows[0]["start_bytes"])
            self.assertTrue(all(r["elapsed_ns"] > 0 for r in rows))
            with self.assertRaises(ValueError):
                record(receipt, "first", None, 0, [builds])


if __name__ == "__main__":
    unittest.main()
