"""Workspace decisions checked through ordinary and frozen commands."""
import os
from pathlib import Path
import subprocess
import sys
import unittest

from prpl_assets import asset_text
import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Workspace(engines.Engines):
    def setUp(self):
        super().setUp()
        self.root = self.work / "workspace"
        self.member = self.package(self.root / "shared")
        self.external = self.package(self.work / "external")
        self.app = self.package(self.root / "app", """[dependencies]
shared = { path = "../shared" }
external = { path = "../../external" }
""")
        (self.root / "pkg.toml").write_text('[workspace]\nmembers = ["shared", "app"]\n')
        (self.app / "main.prpl").write_text(asset_text("hooks/test_project_rules/app_main.prpl"))
        (self.app / "main_test.prpl").write_text("test `member` { assert(true) }\n")
        self.command(self.root, "lock")
        self.lock = (self.root / "prpl.lock").read_bytes()
        self.assertIn(b"external@1", self.lock)

    def package(self, path, deps=""):
        path.mkdir(parents=True)
        (path / "pkg.toml").write_text(
            f'[package]\nname = "{path.name}"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n' + deps)
        if not deps:
            self.value(path, 1)
        return path

    @staticmethod
    def value(path, value):
        (path / "lib.prpl").write_text(f"export fn value(): int {{ return {value} }}\n")

    def command(self, cwd, *args, error=False):
        result = subprocess.run([engines.CLI, *args], cwd=cwd, env=self.env, capture_output=True,
                                text=True, timeout=90)
        self.assertEqual(result.returncode, 3 if error else 0,
                         (cwd, args, result.stdout, result.stderr))
        if error:
            self.assertIn("E033", result.stderr)
            self.assertEqual(result.stdout, "")
        return result.stdout

    def snapshot(self):
        self.assertEqual((self.root / "prpl.lock").read_bytes(), self.lock)
        self.assertFalse((self.app / "prpl.lock").exists())

    def test_member_lock(self):
        self.command(self.app, "lock")
        self.snapshot()

    def test_edits(self):
        for cwd in [self.root, self.app]:
            entry = os.path.relpath(self.app / "main.prpl", cwd)
            for path in [self.member, self.external, self.app]:
                with self.subTest(cwd=cwd, path=path):
                    self.command(cwd, "lock", "--frozen")
                    target = path / ("main.prpl" if path == self.app else "lib.prpl")
                    original = target.read_bytes()
                    target.write_bytes(original + b"// edited\n")
                    try:
                        test = os.path.relpath(self.app / "main_test.prpl", cwd)
                        out = self.work / f"edited-{cwd.name}-{path.name}"
                        for cmd in [("lock", "--frozen"), ("check", entry), ("test", "--vm", test),
                                    ("test", test), ("run", "--vm", entry), ("run", entry),
                                    ("build", entry, "-o", out)]:
                            with self.subTest(cmd=cmd):
                                self.command(cwd, *cmd, error=True)
                                self.assertFalse(out.exists())
                                self.snapshot()
                    finally:
                        target.write_bytes(original)
                    self.command(cwd, "lock", "--frozen")
                    self.assertEqual(self.command(cwd, "run", "--vm", entry), "1 1\n")
                    self.snapshot()

    def test_private_app_edit_and_refresh(self):
        target = self.app / "main.prpl"
        target.write_text(target.read_text().replace("shared.value()", "shared.value() + 2"))
        self.command(self.app, "lock", "--frozen", error=True)
        self.command(self.app, "run", "--vm", "main.prpl", error=True)
        self.snapshot()
        self.command(self.app, "lock")
        refreshed = (self.root / "prpl.lock").read_bytes()
        self.assertNotEqual(refreshed, self.lock)
        self.assertEqual(refreshed.count(b"source_sha256 ="), 2)
        (self.app / "build.jsonl").write_text("output")
        self.command(self.root, "lock", "--frozen")
        self.assertEqual(self.command(self.app, "run", "--vm", "main.prpl"), "3 1\n")

    def test_refresh(self):
        self.value(self.member, 2)
        self.command(self.app, "lock")
        self.assertNotEqual((self.root / "prpl.lock").read_bytes(), self.lock)
        self.assertFalse((self.app / "prpl.lock").exists())
        self.command(self.root, "lock", "--frozen")
        for flags in [("--vm",), ()]:
            self.assertEqual(self.command(self.root, "run", *flags, "app/main.prpl"), "2 1\n")


if __name__ == "__main__":
    unittest.main()
