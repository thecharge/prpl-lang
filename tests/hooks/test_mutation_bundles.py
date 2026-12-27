"""Validate the bundled proof independently of the tool's threshold flag."""

import json
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import patch

from test_pipeline import plan
import mutation_bundles as bundles
import release_receipts as receipts


class Bundles(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(receipts, "TRUST", self.home / "trust"))
        self.enterContext(patch.object(bundles, "ROOT", self.home))
        self.enterContext(patch.object(bundles, "export_span"))
        self.name = "crates/prpl-demo/src/lib.rs"
        source = self.home / self.name
        source.parent.mkdir(parents=True)
        source.write_text("fn x() {}")
        self.change = dict(id="x", status="Killed", coveredBy=["proof"], killedBy=["proof"])
        self.file = dict(source=source.read_text(), mutants=[self.change])
        self.report = dict(files={self.name: self.file}, mutastic=dict(threshold=100, passed=True, score=100))

    def test_private_scratch_and_fresh_outputs(self):
        with patch.object(bundles, "json_metadata", return_value=self.home / "build"):
            env = bundles.build_settings(self.home, 2)
        for key in ("PRPL_CACHE_DIR", "XDG_CACHE_HOME", "ZIG_GLOBAL_CACHE_DIR", "CARGO_TARGET_DIR"):
            self.assertEqual(Path(env[key]).parent, self.home)
        self.assertEqual(env["PRPL_NO_CACHE"], "1")
        with patch.object(bundles.os, "sched_getaffinity", return_value=set(range(8))), \
                patch.dict(bundles.os.environ, NEXTEST_TEST_THREADS="16"), \
                patch.object(bundles, "json_metadata", return_value=self.home / "build"):
            self.assertEqual(bundles.build_settings(self.home, 2)["NEXTEST_TEST_THREADS"], "4")
        with patch.object(bundles, "json_metadata", return_value=self.home.parent):
            with self.assertRaisesRegex(ValueError, "escaped"):
                bundles.build_settings(self.home, 2)

    def test_incomplete_or_unwitnessed_results_block(self):
        def count():
            return bundles.inspect_report("prpl-demo", self.report)

        self.assertEqual(count(), 1)
        for mutations in ([], [self.change, self.change], [dict(self.change, killedBy=[])],
                          [dict(self.change, killedBy=["unrelated"])],
                          *([dict(self.change, status=s)] for s in ("Survived", "Ignored", "NoCoverage", "Timeout"))):
            self.file["mutants"] = mutations
            with self.assertRaises(ValueError):
                count()
        self.file["mutants"] = [self.change]
        self.file["source"] = "stale"
        with self.assertRaises(ValueError):
            count()
        self.file["source"] = "fn x() {}"
        self.assertEqual(count(), 1)

    def test_cached_package_recovery_and_verify_only(self):
        folder = self.home / "evidence"
        inputs = dict(commit="example", base="base")
        self.enterContext(patch.object(bundles, "identity", return_value="key"))
        self.enterContext(patch.object(plan, "git", side_effect=lambda *a: b"" if a[0] == "status" else b"example"))
        self.enterContext(patch.object(bundles, "build_settings", return_value={"id": "test"}))

        def run(*args):
            args[3].write_text(json.dumps(self.report))

        def check(execute):
            bundles.collect(inputs, ["prpl-demo"], folder, time.monotonic(), 1, execute)

        with patch.object(bundles, "run_package", side_effect=run) as worker:
            check(True)
            check(True)
            check(False)
            self.assertEqual(worker.call_count, 1)
            (folder / "prpl-demo.json").write_text("{}")
            with self.assertRaises(ValueError):
                check(False)
            check(True)
            check(False)
            self.assertEqual(worker.call_count, 2)
            (folder / "prpl-demo.receipt").unlink()
            with self.assertRaises(FileNotFoundError):
                check(False)


if __name__ == "__main__":
    unittest.main()
