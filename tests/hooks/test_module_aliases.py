"""Replay local bindings through package loading, frozen builds and execution."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unittest


def manifest(name):
    return f'[package]\nname = "{name}"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n'


class Imports(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.app = self.root / "app"
        self.app.mkdir()
        self.main = self.app / "main.prpl"
        self.package = self.app / "pkg.toml"
        self.env = dict(os.environ, PRPL_CACHE_DIR=str(self.root / "cache"))
        self.env.pop("PRPL_NO_CACHE", None)

    def invoke(self, *args, cwd=None, status=0):
        result = subprocess.run([self.cli, *args], cwd=cwd or self.app, env=self.env,
                                text=True, capture_output=True, timeout=90)
        self.assertEqual(result.returncode, status, (args, result.stderr, result.stdout))
        return result.stdout + result.stderr

    def test_module_name_is_also_a_local_value(self):
        self.package.write_text(manifest("module_value"))
        self.main.write_text("use `std/frame` as df\nlet frame = {width: 800}\nprint(df.width)\n")
        self.assertIn("E002",self.invoke("check","main.prpl", status=3))
        self.main.write_text("""use `std/frame` as df
let frame = {width: 800}
let samples = df.read_csv([`x\\n3\\nNA`], [`i32`], `NA`)
print(frame.width, samples.rows, df.isna(samples, `x`))
""")
        for args in (["--vm"], [], ["--optimize"], ["--backend","llvm"]):
            self.assertEqual(self.invoke("run", *args, "main.prpl").strip(), "800 2 [false, true]")

    def test_unknown_standard_import_before_emission(self):
        self.package.write_text(manifest("unknown_import"))
        for alias, name in (("", "statss"), (" as s", "s")):
            self.main.write_text(f"use `std/statss`{alias}\nprint({name}.median([1.0, 3.0]))\n")
            for args in (["check"], ["run", "--vm"], ["run"], ["build", "-o", "out"]):
                result = self.invoke(*args, "main.prpl", status=3)
                self.assertIn("E002", result)
                self.assertIn("std/statss", result)
                self.assertIn("line 1", result)
                self.assertFalse((self.app / "out").exists())
        self.main.write_text("use `std/stats` as s\nprint(s.median([1.0, 3.0]))\n")
        for args in (["--vm"], []):
            self.assertEqual(self.invoke("run", *args, "main.prpl").strip(), "2.0")

    def test_independent_entry_points_and_shared_helpers(self):
        self.package.write_text(manifest("two_apps"))
        helper = self.app / "lib.prpl"
        helper.write_text("fn prefix(): text { return `shared` }")
        for file in ("server.prpl", "main.prpl"):
            (self.app / file).write_text(
                f"fn label(): text {{ return `{file}` }}\n"
                "export fn main() { print(prefix(), label()) }\n")
        for file in ("server.prpl", "main.prpl"):
            for mode in ([], ["--vm"]):
                result = self.invoke("run", *mode, file)
                self.assertEqual(result.strip(), f"shared {file}")
        helper.write_text("fn label(): text { return `conflict` }")
        self.assertIn("E054", self.invoke("check", "main.prpl", status=3))

    def test_denial_and_recovery_before_execution(self):
        self.main.write_text("""use `std/http` as client
fn fetch() {
    let page = client.get(`ftp://example.org`)
    assert(page is UnimplementedError)
}
fetch()
@integration
test `unsupported scheme` { fetch() }
""")
        plain = manifest("app")
        actions = ["check", "sec", "run --vm", "run", "build -o compiled", "test --vm", "test"]
        for granted in [False, True, False]:
            self.package.write_text(plain + ("[capabilities]\nnet = true\n" if granted else ""))
            for action in actions:
                with self.subTest(action=action, granted=granted):
                    status = 0 if granted else (1 if action == "sec" else 3)
                    result = self.invoke(*action.split(), "main.prpl", status=status)
                    self.assertEqual("E015" in result, not granted, result)
                    if not granted:
                        self.assertIn("std/http", result)

    def test_taint_follows_a_public_wrapper(self):
        dep = self.root / "source"
        dep.mkdir()
        (dep / "pkg.toml").write_text(manifest("source") + '[capabilities]\nnet = true\n')
        (dep / "lib.prpl").write_text("""use `std/http` as client
export fn read_input(): text { return client.get(`https://example.test`) or `` }
""")
        self.package.write_text(manifest("app") + '[dependencies]\nsource = { path = "../source" }\n'
                                '[capabilities]\nnet = true\nfs = "write"\n')
        self.main.write_text("""use `source` as incoming
use `std/db` as reports
let data = incoming.read_input()
reports.query(`offline`, data)
""")
        result = self.invoke("check", "main.prpl", status=3)
        self.assertIn("E016", result)
        self.main.write_text(self.main.read_text().replace("incoming.read_input()", "`fixed`"))
        self.invoke("check", "main.prpl")

    def test_workspace_lock_is_independent_of_local_names(self):
        (self.root / "pkg.toml").write_text('[workspace]\nmembers = ["app", "rates"]\n')
        lib = self.root / "rates"
        lib.mkdir()
        (lib / "pkg.toml").write_text(manifest("rates"))
        (lib / "lib.prpl").write_text("""use `std/bits` as mask
export type Row = { n: int }
export fn value(row: Row): int { return mask.xor(row.n, 2) }
""")
        self.package.write_text(manifest("app") + '[dependencies]\nrates = { path = "../rates" }\n')
        source = """use `rates` as first
use `rates` as second
let row: first.Row = { n: 5 }
print(first.value(row), second.value(row))
"""
        self.main.write_text(source)
        self.invoke("lock", "--offline", cwd=self.root)
        lock = self.root / "prpl.lock"
        original = lock.read_bytes()
        entries = tomllib.loads(original.decode())["package"]
        self.assertEqual([p["identity"] for p in entries], ["rates@1"])
        nested = self.app / "inner"
        nested.mkdir()
        for name in ("first", "primary"):
            self.main.write_text(source.replace("first", name))
            for action in ["run", "run --vm", "build -o program"]:
                result = self.invoke(*action.split(), "--offline", "--frozen", "../main.prpl", cwd=nested)
                if action.startswith("build"):
                    result = subprocess.check_output([nested / "program"], cwd=nested, text=True)
                self.assertIn("7 7\n", result)
            self.assertEqual(lock.read_bytes(), original)

    def test_local_registry_keeps_same_named_functions_distinct(self):
        registry = self.root / "registry"
        config = manifest("app") + f'[registries]\nlocal = "{registry}"\n[dependencies]\n'
        for name, value in [("red", 5), ("blue", 7)]:
            folder = registry / name / "1.0.0"
            folder.mkdir(parents=True)
            (folder / "pkg.toml").write_text(manifest(name))
            (folder / "lib.prpl").write_text(f"export fn count(): int {{ return {value} }}\n")
            config += f'{name} = {{ version = "1.0.0", registry = "local" }}\n'
        self.package.write_text(config)
        self.main.write_text("use `red` as east\nuse `blue` as west\nprint(east.count(), west.count())\n")
        self.invoke("lock", "--offline")
        for action in ["run", "run --vm"]:
            self.assertIn("5 7\n", self.invoke(*action.split(), "--frozen", "--offline", "main.prpl"))


if __name__ == "__main__":
    Imports.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
