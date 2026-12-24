"""Replay beta's memory matrix through the candidate, including both profile modes."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

EXAMPLE = Path(__file__).resolve().parents[2] / "examples/06_memory_backends"
OPERATIONS = {
    "check": ["check"],
    "run --vm": ["run", "--vm"],
    "build": ["build", "-o", "application"],
    "run": ["run"],
    "profile --by-package": ["profile", "--by-package"],
    "profile --slots": ["profile", "--slots"],
    "profile --native": ["profile", "--native"],
    "test --vm": ["test", "--vm"],
}
REJECTIONS = {"unsupported": "E049", "disk": "E049", "typo": "E045", "missing": "E045"}


def configure(root, name):
    manifest = (EXAMPLE / "pkg.toml").read_text()
    cluster = (EXAMPLE / "cluster.toml").read_text()
    if name in ("tree", "slab", "auto", "fixed_slab"):
        manifest = manifest.replace('["tree", "slab"]', '["tree", "slab", "auto", "fixed_slab"]')
        manifest = manifest.replace('preferred = "tree"', f'preferred = "{name}"')
        cluster = cluster.replace('"slab"', f'"{name}"')
    else:
        source, target = {
            "unsupported": ('"slab"', '"fixed_slab"'),
            "disk": ('"none"', '"disk"'),
            "typo": ('"slab"', '"tre"'),
            "tiny": ("64MB", "1KB"),
            "missing": ('budget = "64MB"', ""),
        }[name]
        cluster = cluster.replace(source, target)
    (root / "pkg.toml").write_text(manifest)
    (root / "cluster.toml").write_text(cluster)
    (root / "main.prpl").write_text((EXAMPLE / "main.prpl").read_text())


class MemoryContract(unittest.TestCase):
    def test_explicit_engine(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            configure(root, "tiny")
            for name, code in (("bad", "E045"), ("fixed_slab", "E049")):
                for action in ("build", "run", "run --vm", "profile --native", "profile --slots"):
                    cmd = [self.cli, *OPERATIONS[action], "--mem-engine", name, "main.prpl"]
                    result = subprocess.run(cmd, cwd=work, text=True, capture_output=True, timeout=30)
                    self.assertEqual(result.returncode, 3, (cmd, result.stderr))
                    self.assertIn(code, result.stderr)
                    self.assertFalse((root / "application").exists())
            output = subprocess.check_output(
                [self.cli, "profile", "--mem-engine", "tree", "--json", "main.prpl"],
                cwd=work, timeout=10)
            self.assertEqual(json.loads(output)["memory_backend"], "tree")

    def test_budget_lesson(self):
        guide = EXAMPLE.parents[1] / "docs/guides/memory-and-cluster.md"
        program, package, cluster = re.findall(r"```(?:toml|prpl)\n(.*?)```", guide.read_text(), re.S)
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "pkg.toml").write_text(package)
            (root / "main.prpl").write_text(program)
            for backend in ("slab", "tree"):
                (root / "cluster.toml").write_text(cluster.replace('"slab"', f'"{backend}"'))
                report = self.profile(root)
                self.assertEqual(report["memory_backend"], backend)
                self.assertEqual(report["vm_peak_bytes"], 4016)
                self.assertEqual(report["package_bytes"], {"orders": 4016})
                self.assertEqual(report["slots"], dict(live=0, peak=251, acquired=251, released=251))
                for operation in ("run --vm", "run"):
                    result = self.invoke(root, operation)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(result.stdout.strip(), "-1 500")

    def test_returned_decimal(self):
        fixture = EXAMPLE.parent / "site_showcase/lazy_jsonl_data"
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            shutil.copytree(fixture, root, dirs_exist_ok=True)
            (root / "lazy_jsonl_data.prpl").rename(root / "main.prpl")
            for backend in ("tree", "slab"):
                (root / "cluster.toml").write_text(f'[memory]\nbackend = "{backend}"\n')
                self.assertEqual(self.profile(root)["memory_backend"], backend)
                for operation in ("run --vm", "run"):
                    result = self.invoke(root, operation)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(result.stdout.strip(), "Accepted 2, skipped 3, total 100.50")

    @unittest.skipUnless(sys.platform.startswith("linux"), "uses Linux mmap and GNU linker wrapping")
    def test_allocator_admission(self):
        source = EXAMPLE.parent / "gateway/server.prpl"
        harness = Path(__file__).with_name("arena_pressure.c").resolve()
        for backend in ("tree", "slab", "fixed_slab"):
            with self.subTest(backend=backend), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                configure(root, backend)
                (root / "pkg.toml").write_text((root / "pkg.toml").read_text() +
                                             "\n[capabilities]\nnet = true\nenv = true\n")
                shutil.copyfile(source, root / "main.prpl")
                emit = [self.cli, "build", "--emit-c", "main.prpl", "-o", "application.c"]
                denied = subprocess.run(emit, cwd=root, text=True, capture_output=True, timeout=90)
                self.assertEqual(denied.returncode, 3, denied.stderr)
                self.assertIn("E015: capability 'fs:read' is required for read", denied.stderr)
                self.assertFalse((root / "application.c").exists())
                with (root / "pkg.toml").open("a") as manifest:
                    manifest.write('fs = "read"\n')
                for command in (
                    emit,
                    ["gcc", "-O1", "-std=c11", "-I.", str(harness), "-pthread", "-lm",
                     "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-no-pie",
                     "-Wl,--wrap=malloc,--wrap=mmap", "-o", "pressure"],
                    ["./pressure"],
                ):
                    result = subprocess.run(command, cwd=root, text=True, capture_output=True, timeout=90)
                    self.assertEqual(result.returncode, 0, result.stderr)

    def profile(self, root):
        result = subprocess.run([self.cli, "profile", "--json", "main.prpl"], cwd=root,
                                text=True, capture_output=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        return json.loads(result.stdout)

    def test_native_slots(self):
        for backend in ("tree", "slab", "fixed_slab", "heap"):
            with self.subTest(backend=backend), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                configure(root, "tree" if backend == "heap" else backend)
                shutil.copyfile(EXAMPLE / "main.prpl", root / "main.prpl")
                cmd = [self.cli, "profile", "--native", "--slots", "--json",
                       "--mem-engine", backend, "main.prpl"]
                profile = subprocess.run(cmd, cwd=work, text=True, capture_output=True, timeout=60)
                self.assertEqual(profile.returncode, 0, profile.stderr)
                report = json.loads(profile.stdout)
                self.assertEqual(report["otel_spans"], 1)
                self.assertEqual(report["arena_resets"], 1)
                self.assertGreater(report["slots"]["peak"], 0)
                self.assertEqual(report["slots"]["live"], 0)
                self.assertEqual(report["slots"]["acquired"], report["slots"]["released"])
                self.assertNotIn("trace_id", profile.stderr)
                self.assertFalse((root / "spans.jsonl").exists())

    def test_scoped_reuse(self):
        for backend in ("tree", "slab", "fixed_slab", "auto"):
            with self.subTest(backend=backend), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                configure(root, backend)
                (root / "main.prpl").write_text("""
fn measure(n: int): int {
    let xs = 0..n
    return len(xs)
}
for i in 0..10000 {
    let _ = measure(800)
}
""")
                report = self.profile(root)
                size = 16 + 800 * 8
                owner = "memory_backends_demo"
                selected = "tree" if backend == "auto" else backend
                self.assertEqual(report["memory_backend"], selected)
                self.assertEqual(report["package_backends"], {owner: selected})
                self.assertEqual(report["vm_peak_bytes"], size)
                self.assertEqual(report["vm_allocated_bytes"], size * 10000)
                self.assertEqual(report["package_bytes"], {owner: size * 10000})
                self.assertEqual(report["slots"], dict(live=0, peak=size // 16,
                                                       acquired=4010000, released=4010000))

    def test_mixed_owners(self):
        fixture = EXAMPLE.parents[1] / "tests/language/conformance/pkgs/settings_profile"
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            shutil.copytree(fixture, root, dirs_exist_ok=True)
            (root / "main.prpl").write_text("""
use `settings_profile/geo`
fn work(): int {
    let ids = 0..10
    return len(geo.squares(len(ids)))
}
print(work())
""")
            report = self.profile(root)
            self.assertEqual(report["package_backends"], {"settings_profile": "slab", "geo": "tree"})
            self.assertEqual(report["package_bytes"], {"settings_profile": 96, "geo": 96})
            self.assertEqual(report["vm_allocated_bytes"], sum(report["package_bytes"].values()))
            self.assertEqual(report["vm_peak_bytes"], 192)
            self.assertEqual(report["slots"], dict(live=0, peak=12, acquired=12, released=12))
            self.assertEqual({fn["name"] for fn in report["functions"]}, {"work", "geo.squares"})

    def test_native_packages(self):
        fixture = EXAMPLE.parents[1] / "tests/language/conformance/pkgs/settings_profile"
        harness = Path(__file__).with_name("package_arenas.c").resolve()
        engines = ("tree", "slab", "fixed_slab")
        for app, geo in ((1, 0), (0, 1), (0, 2), (2, 0)):
            with self.subTest(app=app, geo=geo), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                shutil.copytree(fixture, root, dirs_exist_ok=True)
                (root / "cluster.toml").write_text(f"""
[memory]
backend = "{engines[app]}"
budget = "1MB"
[memory.packages]
geo = "{engines[geo]}"
""")
                with (root / "geo/area.prpl").open("a") as source:
                    source.write("""
export fn rows(): yield int[] {
    for i in 1..4 {
        yield squares(i)
    }
}
""")
                (root / "main.prpl").write_text("""
use `settings_profile/geo`
use `std/mem`
let fail = mem.limit(256, () => len(geo.squares(800))) or -1
let root_values = 0..10
let kept = geo.squares(len(root_values))
@allow_mutation(`Accumulate row lengths without retaining the stream`)
let mut total = 0
for row in geo.rows() {
    total += len(row)
}
print(fail, kept[9], total)
""")
                if app == 2:
                    check = self.invoke(root, "profile --native")
                    self.assertEqual(check.returncode, 3)
                    self.assertIn("E049", check.stderr)
                    with (root / "pkg.toml").open("a") as manifest:
                        manifest.write('\n[memory]\nsupported = ["tree", "slab", "fixed_slab"]\n')
                self.check_native_packages(root, harness, app, geo, engines)

    def check_native_packages(self, root, harness, app, geo, engines):
        def run(*cmd):
            process = subprocess.run(cmd, cwd=root, text=True, capture_output=True, timeout=90)
            self.assertEqual(process.returncode, 0, (cmd, process.stderr))
            return process.stdout.strip()

        for args in (["--vm"], [], ["--optimize"], ["--backend", "llvm"]):
            self.assertEqual(run(self.cli, "run", *args, "main.prpl"), "-1 81 6")
        report = json.loads(run(self.cli, "profile", "--native", "--slots", "--json", "main.prpl"))
        self.assertEqual(report["package_backends"],
                         {"geo": engines[geo], "settings_profile": engines[app]})
        self.assertEqual(sum(report["package_arena_bytes"].values()), 16 * report["slots"]["acquired"])
        self.assertEqual(report["slots"]["live"], 0)
        run(self.cli, "build", "--emit-c", "main.prpl", "-o", "application.c")
        run("gcc", "-O1", "-std=c11", "-I.", str(harness), "-pthread", "-lm",
            "-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-no-pie", "-o", "test")
        self.assertEqual(run("./test", str(app), str(geo)), "-1 81 6")

    def test_refusal(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            configure(root, "tiny")
            (root / "main.prpl").write_text("""
let xs = for i in 0..5000 {
    yield i
}
print(len(xs))
""")
            for operation in ("run --vm", "run", "profile --slots", "profile --native", "build"):
                with self.subTest(operation=operation):
                    result = self.invoke(root, operation)
                    if operation == "build":
                        self.assertEqual(result.returncode, 0, result.stderr)
                        result = subprocess.run(["./application"], cwd=root, text=True, timeout=10,
                                                capture_output=True,
                                                env=dict(os.environ, PRPL_MEM_BUDGET="9000000"))
                    self.assertNotEqual(result.returncode, 0, result.stdout)
                    self.assertIn("F008", result.stderr)
                    self.assertNotIn("5000", result.stdout)

    def invoke(self, root, command):
        return subprocess.run([self.cli, *OPERATIONS[command], "main.prpl"], cwd=root,
                              capture_output=True, text=True, timeout=90,
                              env=dict(os.environ, PRPL_NO_CACHE="1"))

    def test_conflicts(self):
        for name, diagnostic in REJECTIONS.items():
            for operation in OPERATIONS:
                with self.subTest(case=name, operation=operation), tempfile.TemporaryDirectory() as work:
                    root = Path(work)
                    configure(root, name)
                    result = self.invoke(root, operation)
                    self.assertFalse((root / "application").exists())
                    self.assertEqual(result.returncode, 3, result.stderr)
                    self.assertIn(diagnostic, result.stderr)
                    self.assertNotIn("memory_backends_ok", result.stdout)

    def test_valid(self):
        for name in ["tree", "slab", "auto", "fixed_slab", "tiny"]:
            with tempfile.TemporaryDirectory() as work:
                root = Path(work)
                configure(root, name)
                for operation in OPERATIONS:
                    with self.subTest(case=name, operation=operation):
                        result = self.invoke(root, operation)
                        self.assertEqual(result.returncode, 0, result.stderr)
                        if operation == "build":
                            result = subprocess.run(["./application"], cwd=root, capture_output=True,
                                                    text=True, check=True, timeout=10)
                        if operation not in {"check", "test --vm"}:
                            self.assertIn("memory_backends_ok=2870", result.stdout)


if __name__ == "__main__":
    MemoryContract.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
