"""Integration controls for the Rust bundle compiler and inventory."""

import json
import os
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
import mutation_build as build


def control_rows(text):
    """Use one behavior change and one real type failure on the same span."""
    def span(first, end):
        return dict(start=dict(line=1, column=first + 1), end=dict(line=1, column=end + 1))

    start = text.index("true")
    row = dict(file="crates/probe/src/lib.rs", package="probe", span=span(start, start + 4),
               function=dict(span=span(0, text.index("}") + 1)))
    return [dict(row, name="opposite", replacement="false"), dict(row, name="mistyped", replacement="23")]


def control_workspace(work):
    source = work / "source"
    package = source / "crates/probe"
    (package / "src").mkdir(parents=True)
    (source / "Cargo.toml").write_text('[workspace]\nresolver="2"\nmembers=["crates/probe"]\n')
    (package / "Cargo.toml").write_text('[package]\nname="probe"\nversion="0.1.0"\nedition="2024"\n')
    text = "pub fn answer() -> bool { true }\n#[test] fn check() { assert!(answer()); }\n"
    (package / "src/lib.rs").write_text(text)
    shutil.copytree(source, work / "pristine")
    return control_rows(text)


class CargoBundleTests(unittest.TestCase):
    def test_scratch_does_not_inherit_checkout_but_discovers_nested_fixture(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            work = root / "work"
            fixture = work / "package"
            fixture.mkdir(parents=True)
            env = build.build_env(work, 1)
            subprocess.run(["git", "init", "-q", root], check=True, env=env)
            command = ["git", "rev-parse", "--show-toplevel"]
            outside = subprocess.run(command, cwd=fixture, env=env, capture_output=True)
            self.assertNotEqual(outside.returncode, 0)
            subprocess.run(["git", "init", "-q", fixture], env=env, check=True)
            actual = subprocess.check_output(command, cwd=fixture, env=env, text=True)
            self.assertEqual(actual.strip(), str(fixture))

    def test_release_build_keeps_pristine_cli_and_records_each_rejection(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            work = root / "build"
            work.mkdir()
            rows = control_workspace(root)
            source = root / "source"
            package = source / "crates/probe"
            (package / "src/main.rs").write_text('fn main() { println!("{}", probe::answer()); }\n')
            (package / "tests").mkdir()
            (package / "tests/launch.rs").write_text(
                '#[test] fn cli() { let out = std::process::Command::new(env!("CARGO_BIN_EXE_probe"))'
                '.output().unwrap(); assert_eq!(out.stdout, b"true\\n"); }\n')
            subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=source, check=True)
            with patch.object(build, "copy_sources", lambda dest: shutil.copytree(source, dest)), \
                    patch.object(build.native_dependency, "verify", return_value=root):
                result = build.build(work, rows, jobs=1, deadline=time.monotonic() + 90)
            self.assertEqual(json.loads((work / "inventory.json").read_bytes()), rows)
            self.assertEqual((work / "source" / rows[0]["file"]).read_bytes(), (source / rows[0]["file"]).read_bytes())
            loaded = json.loads((work / "binaries.json").read_bytes())
            self.assertEqual(loaded, json.loads(json.dumps(result)))
            self.assertEqual(result["errors"], {2: "E0308"})
            self.assertEqual(result["active"], [1])
            self.check_diagnostics(loaded, rows, source)
            targets = {kind: {t["kind"]: t for t in result[kind]} for kind in ("baseline", "binaries")}
            for kind in targets.values():
                self.assertEqual(kind["bin"]["tests"], [])
                self.assertEqual(kind["test"]["tests"], ["cli"])
            baseline = targets["baseline"]["test"]["path"]
            bundle = targets["binaries"]["test"]["path"]
            self.assertNotEqual(baseline, bundle)
            with patch.dict(os.environ, PRPL_RUST_CASE="1"):
                subprocess.run([baseline], check=True, capture_output=True)
            self.assertEqual(build.schema.exercise(bundle, 1), (["cli"], ["cli"]))
            self.assertEqual(build.schema.exercise(bundle, None), (["cli"], []))

    def check_diagnostics(self, report, rows, source):
        rejection, = report["rejections"]
        errors = report["errors"]
        wrong = dict(rejection["diagnostic"], spans=[])
        for invalid in [[], [dict(rejection, id=1)], [dict(rejection, phase="bundle-2")],
                        [dict(rejection, code="E0000")], [dict(rejection, diagnostic=wrong)]]:
            with self.assertRaises(ValueError):
                build.validate_rejections(rows, invalid, errors, source)
        build.validate_rejections(rows, [rejection], errors, source)

    def test_interrupted_build_restores_all_private_sources(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            rows = control_workspace(work)
            path = work / "source" / rows[0]["file"]
            original = path.read_bytes()
            schemas = build.schema.render_inventory(rows, work / "pristine")

            def interrupted(*args, **kwargs):
                self.assertNotEqual(path.read_bytes(), original)
                raise TimeoutError("interrupted")

            with patch.object(build, "compile_group", side_effect=interrupted), self.assertRaises(TimeoutError):
                build.compile_variants(work, rows, [], {}, {}, schemas)
            self.assertEqual(path.read_bytes(), original)
            self.assertEqual(list(path.parent.iterdir()), [path])
            with self.assertRaisesRegex(ValueError, "empty private"):
                build.build(work, rows)

    def test_release_limits_and_package_ownership(self):
        deadline = time.monotonic() + 20
        with patch.object(os, "sched_getaffinity", return_value=set(range(8))):
            self.assertEqual(build.build_env(ROOT, 8, deadline=deadline)["CARGO_BUILD_JOBS"], "8")
            with self.assertRaises(ValueError):
                build.build_env(ROOT, 9, deadline=deadline)
        with self.assertRaises(TimeoutError):
            build.remaining(time.monotonic() - 1, 1200)
        rows = control_rows("fn flag() -> bool { true }")
        for bad in [dict(package="other"), dict(file="crates/probe/src/../../lib.rs"), dict(package="--all")]:
            with self.assertRaises(ValueError):
                build.selected_packages([dict(rows[0], **bad)])
        self.assertEqual(build.selected_packages(rows), {"probe"})

    def test_grouped_compile_attributes_only_real_errors_and_preserves_every_test(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            source = work / "source"
            env = build.build_env(work, 1)
            rows = control_workspace(work)
            subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=source, env=env, check=True)
            args = build.command(["probe"], work, 1)
            baseline = build.compile_group(work, args, env, "baseline")
            baseline.check_returncode()
            binaries = build.binaries(baseline.stdout, source, work / "target", {"probe"})
            expected = build.test_inventory(binaries, source, env)
            self.assertEqual(list(expected.values()), [["check"]])
            schemas = build.schema.render_inventory(rows, work / "pristine")
            report = build.compile_variants(work, rows, args, expected, env, schemas)
            self.assertEqual(report["errors"], {2: "E0308"})
            self.assertEqual(report["active"], [1])
            target, = report["binaries"]
            self.assertEqual(target["tests"], ["check"])
            self.assertEqual(build.schema.exercise(target["path"], None), (["check"], []))
            self.assertEqual(build.schema.exercise(target["path"], 1), (["check"], ["check"]))
            self.assertEqual(build.schema.exercise(target["path"], None), (["check"], []))
            with self.assertRaisesRegex(ValueError, "activation"):
                build.schema.exercise(target["path"], 2)

    def test_duplicate_missing_and_escaped_executables_block_inventory(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            target = work / "target"
            target.mkdir()
            path = target / "probe"
            path.touch()
            path.chmod(0o700)
            event = dict(reason="compiler-artifact", target=dict(kind=["lib"], name="probe"),
                         profile=dict(test=True), executable=str(path), manifest_path=str(work / "crates/probe/Cargo.toml"))
            finished = dict(reason="build-finished", success=True)
            other = work / "other"
            other.touch()
            other.chmod(0o700)
            for records in [[event], [finished], [event, event, finished],
                            [dict(event, executable=str(other)), finished]]:
                with self.assertRaises(ValueError):
                    build.binaries("\n".join(map(json.dumps, records)), work, target, {"probe"})

    def test_ambient_compiler_failures_never_qualify(self):
        failure = json.dumps(dict(reason="build-finished", success=False))
        for output, stderr in [("", ""), (failure, "error: disk full"), (failure, "Caused by:")]:
            with self.assertRaises(ValueError):
                build.failed_build(output, stderr)

    def test_no_inherited_activation_or_target(self):
        with tempfile.TemporaryDirectory() as temp:
            work = Path(temp)
            env = build.build_env(work, 2)
            self.assertEqual(env["CARGO_TARGET_DIR"], str(work / "target"))
            self.assertEqual(env["TMPDIR"], str(work))
            self.assertFalse({"PRPL_RUST_CASE", "PRPL_RUST_ACTIVATION", "CARGO_BUILD_BUILD_DIR"} & env.keys())
            with self.assertRaises(ValueError):
                build.build_env(work, 4)


if __name__ == "__main__":
    unittest.main()
