"""Verify content-addressed incremental stage receipt cache."""

import json
import os
from unittest.mock import patch
import shlex
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import stage_cache  # noqa: E402
import release_receipts


class StageCacheTests(unittest.TestCase):
    def setUp(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(stage_cache, "CACHE", folder / "cache"))
        self.enterContext(patch.object(release_receipts, "TRUST", folder / "trust"))
        self.enterContext(patch.dict(os.environ))
        os.environ.pop("PRPL_RELEASE_ID", None)
        os.environ.pop("PRPL_RELEASE_EVIDENCE", None)
        os.environ.pop("PRPL_TASK_TRACE_DIR", None)

    def test_cache_hit_reports_current_work_separately(self):
        with tempfile.TemporaryDirectory() as work, patch.dict(os.environ, PRPL_RELEASE_EVIDENCE=work):
            payload = dict(stage="sample", exit=0, seconds=17)
            for hit, blocks in [(False, 50), (True, 1)]:
                with patch.object(stage_cache, "process_counters", return_value={"block_outputs": blocks}):
                    stage_cache.log_result(payload, hit, stage_cache.time.monotonic_ns())
            records = [json.loads(row) for row in (Path(work) / "checks.jsonl").read_text().splitlines()]
            self.assertEqual([row["resources"]["block_outputs"] for row in records], [50, 1])
            self.assertEqual([row["seconds"] for row in records], [17, 17])
            self.assertNotIn("resources", payload)

    def test_cross_phase_checks_share_a_command_and_inputs(self):
        def read(name, stage):
            shell = (ROOT / "scripts" / name).read_text().replace(chr(92) + "\n", "")
            line, = [line for line in shell.splitlines() if f"--stage {stage} " in line]
            flags = line.split(f"--stage {stage} ", 1)[1]
            return shlex.split(flags.replace("$candidate", "$PRPL_BIN"))

        for stage, name in (("deep-wasm", "verify_release.sh"), ("deep-fuzz-smoke", "verify_delivery.sh")):
            self.assertEqual(read("verify_deep.sh", stage), read(name, stage))

    def test_selective_inputs_and_uncommitted_work(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        module = stage_cache.stage_inputs
        self.enterContext(patch.object(module, "ROOT", root))

        def git(*args):
            subprocess.run(["git", *args], cwd=root, check=True)

        def commit(file, data):
            file.parent.mkdir(exist_ok=True)
            file.write_text(data)
            git("add", ".")
            git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "test: fixture")
            return module.tracked("deep-formal"), module.tracked("coverage")

        git("init", "-q")
        src = root / "crates/a.rs"
        first, full = commit(src, "one")
        second, updated = commit(root / "site/index.html", "page")
        self.assertEqual(first, second)
        self.assertNotEqual(full, updated)
        self.assertNotEqual(second, commit(src, "two")[0])
        (root / "extra").touch()
        with self.assertRaisesRegex(ValueError, "clean"):
            module.tracked("deep-formal")


    def test_missing_or_damaged_product_and_changed_environment(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        marker, artifact = root / "runs", root / "result"
        command = [sys.executable, "-c", "import pathlib,sys; p=pathlib.Path; "
                   "p(sys.argv[1]).open('a').write('x'); p(sys.argv[2]).write_text('valid')",
                   str(marker), str(artifact)]

        def run(count):
            self.assertEqual(stage_cache.run_cached("probe", [], command, outputs=[artifact]), 0)
            self.assertEqual(artifact.read_text(), "valid")
            self.assertEqual(marker.read_text(), "x" * count)

        run(1)
        run(1)
        artifact.write_text("changed")
        run(2)
        artifact.unlink()
        run(3)
        os.environ["PRPL_TEST_SETTING"] = "changed"
        run(4)
        run(4)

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

    def test_input_change_during_execution_fails_and_requires_a_clean_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            source = work / "input"
            source.write_text("before")
            command = [sys.executable, "-c",
                       "import pathlib,sys; pathlib.Path(sys.argv[1]).write_text('after')", str(source)]
            stage = "test-drift"
            original = stage_cache.CACHE
            self.addCleanup(setattr, stage_cache, "CACHE", original)
            stage_cache.CACHE = work / "cache"
            inputs = [str(source)]
            before, _ = stage_cache.stage_key(stage, inputs, command)
            self.assertNotEqual(stage_cache.run_cached(stage, inputs, command), 0)
            after, _ = stage_cache.stage_key(stage, inputs, command)
            self.assertNotEqual(before, after)
            for key in (before, after):
                self.assertIsNone(stage_cache.try_reuse(stage, key))
            self.assertEqual(stage_cache.run_cached(stage, inputs, command), 0)
            self.assertIsNotNone(stage_cache.try_reuse(stage, after))

    def test_compiler_path_normalization_hits_cache_across_temp_dirs(self):
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
            work = Path(tmp) / "in"
            work.mkdir()
            (work / "case.txt").write_text("case", encoding="utf-8")
            dir_a = Path(tmp) / "tmp_a"
            dir_b = Path(tmp) / "tmp_b"
            dir_a.mkdir()
            dir_b.mkdir()
            bin_a = dir_a / "prpl"
            bin_b = dir_b / "prpl"
            bin_a.write_bytes(b"fake-compiler-v1")
            bin_b.write_bytes(b"fake-compiler-v1")
            marker = Path(tmp) / "runs.txt"
            stage = f"test-compiler-norm-{work.name}"

            def make_cmd(compiler_path):
                return [
                    sys.executable,
                    "-c",
                    f"from pathlib import Path; p=Path({str(marker)!r}); "
                    "p.write_text((p.read_text() if p.exists() else '') + 'x')",
                    str(compiler_path),
                ]

            self.assertEqual(stage_cache.run_cached(stage, [str(work)], make_cmd(bin_a), str(bin_a)), 0)
            self.assertEqual(marker.read_text(), "x")
            # Identical binary in a different temp directory must HIT cache.
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], make_cmd(bin_b), str(bin_b)), 0)
            self.assertEqual(marker.read_text(), "x")
            # Changing compiler binary bytes must invalidate cache.
            bin_b.write_bytes(b"fake-compiler-v2")
            self.assertEqual(stage_cache.run_cached(stage, [str(work)], make_cmd(bin_b), str(bin_b)), 0)
            self.assertEqual(marker.read_text(), "xx")


if __name__ == "__main__":
    unittest.main()
