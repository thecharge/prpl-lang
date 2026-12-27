"""Verify exact signed build restarts without sharing tests, outcomes or writable files."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "tests/hooks"))
import mutation_build_restart as restart
from test_mutation_build import control_workspace


class BuildRestartTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.work = self.root / "build"
        self.folder = self.root / "cache" / restart.PURPOSE
        self.rows = control_workspace(self.root)
        self.revision = b"head\ntree\n"
        self.builds = 0
        self.enterContext(patch.object(restart.receipts, "TRUST", self.root / "trust"))
        self.enterContext(patch.object(restart.receipts, "CACHE", self.root / "cache"))
        self.enterContext(patch.object(restart.build, "git",
                                       lambda cmd, *_: b"" if cmd == "status" else self.revision))
        self.enterContext(patch.object(restart.build, "copy_sources",
                                       lambda dest: shutil.copytree(self.root / "source", dest)))

    def run_build(self, key="release"):
        if self.work.exists():
            self.work.rename(self.root / f"prior-{time.monotonic_ns()}")
        self.work.mkdir()
        return restart.build_or_restore(self.work, self.rows, jobs=1,
                                        deadline=time.monotonic() + 60, cache_key=key)

    def synthetic(self, work, rows, *, jobs, deadline):
        self.assertFalse(any(work.iterdir()))
        self.builds += 1
        restart.build.copy_sources(work / "source")
        (work / "inventory.json").write_text(json.dumps(rows))
        report = dict(active=[1, 2], errors={}, rejections=[])
        for field, stage, target in [("baseline", "baseline", "target/baseline"),
                                     ("binaries", "bundled-tests", "target")]:
            records = []
            directory = work / target / "debug"
            (directory / "deps").mkdir(parents=True)
            for name, kind in [("deps/probe-test", "test"), ("probe", "bin")]:
                path = directory / name
                path.write_text(f"{stage} {kind}")
                path.chmod(0o700)
                records.append(dict(reason="compiler-artifact", target=dict(kind=[kind], name="probe"),
                                    manifest_path=str(work / "source/crates/probe/Cargo.toml"),
                                    executable=str(path), profile=dict(test=kind == "test")))
            records.append(dict(reason="build-finished", success=True))
            (work / f"{stage}.jsonl").write_text("".join(json.dumps(r) + "\n" for r in records))
            report[field] = [dict(package="probe", kind="test", name="probe", tests=["check"],
                                  path=records[0]["executable"])]
        (work / "binaries.json").write_text(json.dumps(report))
        (work / "target/verdict.json").write_text("do not reuse")
        (work / "observation").write_text("do not reuse")
        return report

    def test_exact_environment_candidate_root_rows_policy_and_path(self):
        self.enterContext(patch.object(restart.build, "build", self.synthetic))
        env = restart.build.build_env
        overrides = {}
        self.enterContext(patch.object(restart.build, "build_env",
                                       lambda *a, **k: dict(env(*a, **k), **overrides)))
        self.run_build(None)
        self.assertFalse(self.folder.exists())
        self.run_build()
        overrides.update(PRPL_TASK_TRACE_ID="new", PRPL_TASK_TRACE_DIR="different", PRPL_TASK_PARENT="id", _="py")
        self.run_build()
        self.assertEqual(self.builds, 2)
        overrides.update(RUSTFLAGS="-Copt-level=1")
        self.run_build()
        self.revision = b"head\nother-tree\n"
        self.run_build()
        self.rows.reverse()
        self.run_build()
        self.run_build("different policy")
        self.work = self.root / "elsewhere"
        self.run_build("different policy")
        with patch.object(restart.build, "ROOT", self.root):
            self.run_build("different policy")
        self.assertEqual(self.builds, 8)
        self.assertEqual(len(list(self.folder.iterdir())), 9)

    def test_isolated_restore_excludes_outputs_and_rejects_tampering(self):
        self.enterContext(patch.object(restart.build, "build", self.synthetic))
        expected = self.run_build()
        (self.work / "source" / self.rows[0]["file"]).write_text("test changed this")
        self.assertEqual(self.run_build(), expected)
        self.assertEqual(self.builds, 1)
        self.assertFalse((self.work / "target/verdict.json").exists())
        self.assertFalse((self.work / "observation").exists())
        self.assertIn("answer", (self.work / "source" / self.rows[0]["file"]).read_text())
        files = restart.receipts.load(self.folder / "receipt.json", restart.PURPOSE)["order"]
        for i, name in enumerate(files):
            blob = self.folder / f"{i}.blob"
            self.assertFalse(blob.samefile(self.work / name))
            self.assertFalse(blob.stat().st_mode & 0o333)
            self.assertFalse((self.work / name).stat().st_mode & 0o222)
            blob.unlink()
            blob.write_text("changed bytes")
            self.run_build()
            self.assertEqual(self.builds, i + 2)
            self.assertEqual(self.run_build(), expected)
            self.assertEqual(self.builds, i + 2)
        receipt = self.folder / "receipt.json"
        receipt.write_bytes(receipt.read_bytes().replace(b'"mac":"', b'"mac":"invalid'))
        self.run_build()
        self.assertEqual(self.builds, 10)
        (self.folder / "0.blob").unlink()
        self.run_build()
        self.assertEqual(self.builds, 11)

    def test_real_cargo_restore_has_both_harnesses_and_companions(self):
        package = self.root / "source/crates/probe"
        (package / "src/main.rs").write_text('fn main(){println!("{}",probe::answer())}')
        (package / "tests").mkdir()
        (package / "tests/launch.rs").write_text(
            '#[test] fn cli(){let out=std::process::Command::new(env!("CARGO_BIN_EXE_probe"))'
            '.output().unwrap();assert_eq!(out.stdout,b"true\\n");}')
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.root / "source", check=True)
        with patch.object(restart.build.native_dependency, "identity", return_value="probe"), \
                patch.object(restart.build.native_dependency, "verify", return_value=self.root):
            original = self.run_build()
        with patch.object(restart.build, "build", side_effect=AssertionError("unexpected rebuild")):
            restored = self.run_build()
        self.assertEqual(original, restored)
        for label in ("baseline", "binaries"):
            path, = [item["path"] for item in restored[label] if item["kind"] == "test"]
            subprocess.run([path], check=True, capture_output=True)
        self.assertEqual(restart.build.schema.exercise(path, 1), (["cli"], ["cli"]))
        self.assertEqual(restart.build.schema.exercise(path, None), (["cli"], []))


if __name__ == "__main__":
    unittest.main()
