"""Deterministic local @stage / cluster fault-injection tests (Task 10.8)."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]


def resolve_cli():
    if len(sys.argv) > 1 and not sys.argv[1].startswith("-"):
        return Path(sys.argv.pop(1)).resolve()
    return (ROOT / "target" / "debug" / "prpl").resolve()


CLI = resolve_cli()


class ClusterStageFaultTests(unittest.TestCase):
    def test_resume_valid_stale_and_corrupted_checkpoints(self):
        with tempfile.TemporaryDirectory() as work:
            work_p = Path(work)
            good_ckpt = {
                "fn_id": 1,
                "state_id": 2,
                "epoch": 5,
                "parent_sha256": hashlib.sha256(b"stage-fault-test").hexdigest(),
                "region_pages": {"partial_sum": 14},
            }
            good_path = work_p / "good.json"
            good_path.write_text(json.dumps(good_ckpt), encoding="utf-8")

            # 1. Valid resume succeeds
            ok = subprocess.run(
                [str(CLI), "resume", str(good_path), "--min-epoch", "5"],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(ok.returncode, 0, ok.stderr)
            self.assertIn("Resumed checkpoint fn_id=1 state_id=2 epoch=5", ok.stdout)

            # 2. Duplicate delivery of same checkpoint idempotently produces identical output
            dup = subprocess.run(
                [str(CLI), "resume", str(good_path), "--min-epoch", "5"],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(dup.returncode, 0, dup.stderr)
            self.assertEqual(dup.stdout, ok.stdout)

            # 3. Stale checkpoint resume is fenced (exit 2)
            stale = subprocess.run(
                [str(CLI), "resume", str(good_path), "--min-epoch", "6"],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertEqual(stale.returncode, 2, stale.stdout + stale.stderr)

            # 4. Corrupted receipt / truncated JSON rejected fail-closed
            corrupt_path = work_p / "corrupt.json"
            corrupt_path.write_text("{truncated-receipt", encoding="utf-8")
            bad = subprocess.run(
                [str(CLI), "resume", str(corrupt_path), "--min-epoch", "1"],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertNotEqual(bad.returncode, 0, bad.stdout + bad.stderr)

            # 5. Missing checkpoint file (worker exited before writing receipt) rejected fail-closed
            missing = subprocess.run(
                [str(CLI), "resume", str(work_p / "missing.json"), "--min-epoch", "1"],
                capture_output=True,
                text=True,
                timeout=30,
            )
            self.assertNotEqual(missing.returncode, 0, missing.stdout + missing.stderr)


if __name__ == "__main__":
    unittest.main()
