"""Integration controls for the Rust bundle compiler and inventory."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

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
            event = dict(reason="compiler-artifact", target=dict(kind=["lib"], name="probe"),
                         profile=dict(test=True), executable=str(path), manifest_path=str(work / "crates/probe/Cargo.toml"))
            finished = dict(reason="build-finished", success=True)
            other = work / "other"
            other.touch()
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
