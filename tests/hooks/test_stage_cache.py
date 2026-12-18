"""Verify content-addressed incremental stage receipt cache."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import stage_cache  # noqa: E402


class StageCacheTests(unittest.TestCase):
    def test_miss_hit_invalidation_and_tamper_rejection(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
            work = Path(tmp) / "in"
            work.mkdir()
            out = Path(tmp) / "out"
            out.mkdir()
            f1 = work / "a.txt"
            f1.write_text("v1", encoding="utf-8")
            marker = out / "runs.txt"
            cmd = [
                sys.executable,
                "-c",
                f"from pathlib import Path; p=Path({str(marker)!r}); "
                "p.write_text((p.read_text() if p.exists() else '') + 'x')",
            ]
            stage = f"test-stage-{work.name}"
            # 1. Cold miss executes and seals receipt.
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], cmd), 0)
            self.assertEqual(marker.read_text(), "x")

            # 2. Untouched inputs hit cache without re-executing.
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], cmd), 0)
            self.assertEqual(marker.read_text(), "x")

            # 3. Modifying an input file invalidates cache and re-executes.
            f1.write_text("v2", encoding="utf-8")
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], cmd), 0)
            self.assertEqual(marker.read_text(), "xx")

            # 4. Adding a new file invalidates cache.
            f2 = work / "b.txt"
            f2.write_text("new", encoding="utf-8")
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], cmd), 0)
            self.assertEqual(marker.read_text(), "xxx")

            # 5. Removing f2 reverts to prior state (cache hit on v2 receipt).
            f2.unlink()
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], cmd), 0)
            self.assertEqual(marker.read_text(), "xxx")

            # 6. Removing f1 produces a new state (empty dir) and invalidates cache.
            f1.unlink()
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], cmd), 0)
            self.assertEqual(marker.read_text(), "xxxx")

            # 7. Tampered receipt is rejected and forces re-execution.
            key, _ = stage_cache.stage_key(stage, [str(work)], cmd)
            rp = stage_cache.receipt_path(stage, key)
            data = json.loads(rp.read_text())
            data["payload"]["seconds"] = 999.0
            rp.write_text(json.dumps(data))
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], cmd), 0)
            self.assertEqual(marker.read_text(), "xxxxx")


if __name__ == "__main__":
    unittest.main()
