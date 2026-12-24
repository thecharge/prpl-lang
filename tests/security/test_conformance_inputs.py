"""Reject altered compiler inputs and stale execution evidence."""

import os
import re
import subprocess
from pathlib import Path
import shutil
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from conformance_contracts import compare_engines
from run_conformance import parse_headers
from subprocess import CompletedProcess
from conformance_inputs import Candidate, SUITE, digest, inventory, isolated_suite


class CompilerInputs(unittest.TestCase):
    def test_no_fixed_scratch_paths(self):
        pattern = re.compile(r"/(?:var/)?tmp[/}]|temp_dir\(\)\s*\.join\(")
        self.assertRegex("/" + "tmp/example", pattern)
        self.assertRegex("temp_dir()" + ".join(name)", pattern)
        self.assertNotRegex("tempfile::tempdir()", pattern)
        files = subprocess.check_output(
            ["git", "ls-files", "-z", "--", "crates", "scripts", "tests", "runtime",
             "tooling", "benchmarks", "examples", "docker", "ide", "web", ":!web/vendor"],
            cwd=ROOT, text=True,
        )
        sources = {".rs", ".sh", ".py", ".mjs", ".js", ".c", ".h", ".prpl", ".yaml", ".Dockerfile"}
        violations = []
        for name in files.split("\0"):
            path = ROOT / name
            if path.suffix in sources and path.is_file() and pattern.search(path.read_text()):
                violations.append(name)
        self.assertEqual(violations, [])

    def test_delivery_has_no_draft_dependency(self):
        retired = ROOT / "prototype"
        self.assertFalse(retired.exists() or retired.is_symlink())
        for folder in ("scripts", "crates", "editors", "benchmarks"):
            for path in (ROOT / folder).rglob("*"):
                if path.suffix in {".rs", ".sh", ".py"} and path.is_file():
                    self.assertNotIn("PRPL-Draft-6-E2E-v7", path.read_text(), str(path))

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.path = self.root / "compiler"
        self.path.write_bytes(b"selected")
        self.expected = digest(self.path)

    def test_fixture_controls_native_diagnostic(self):
        path = SUITE / "cases" / "typ_overflow.prpl"
        headers = parse_headers(path.read_text())
        vm = CompletedProcess([], 2, "", headers["vm-fault"] + "\n")
        native = CompletedProcess([], 2, "", headers["native-fault"] + "\n")
        with self.assertRaisesRegex(ValueError, "native diagnostic"):
            compare_engines(path, vm, native, dict(headers, **{"native-fault": "altered"}))
        self.assertEqual(compare_engines(path, vm, native, headers), "identical")
        native.stderr = "F002: different fault (line 3)\n"
        with self.assertRaisesRegex(ValueError, "fault diagnostics differ"):
            compare_engines(path, vm, native, dict(headers, **{"native-fault": native.stderr.rstrip()}))
        for line in (0, 4):
            message = headers["native-fault"].replace("(line 3)", f"(line {line})")
            native.stderr = message + "\n"
            with self.assertRaisesRegex(ValueError, "source line"):
                compare_engines(path, vm, native, dict(headers, **{"native-fault": message}))
        vm.stderr = native.stderr = "F002: overflow (line 0)\n"
        with self.assertRaisesRegex(ValueError, "source line"):
            compare_engines(path, vm, native, dict(headers, **{"native-fault": native.stderr.rstrip()}))

    def test_scratch_is_private_and_cleaned_on_failure(self):
        candidate = Candidate(self.path, self.expected)
        with self.assertRaisesRegex(ValueError, "interrupted"):
            with isolated_suite(candidate) as (tree, env):
                scratch = Path(env["TMPDIR"])
                self.assertEqual(scratch.parent, tree.parent)
                (scratch / "unfinished").touch()
                raise ValueError("interrupted")
        self.assertFalse(scratch.exists())
        with isolated_suite(candidate) as (_, env):
            self.assertFalse(list(Path(env["TMPDIR"]).iterdir()))

    def test_selected_compiler_link_and_delivery_digest(self):
        link = self.root / "link"
        link.symlink_to(self.path)
        self.path.chmod(0o700)
        command = ["bash", "-c", 'source "$1" && check_candidate_identity "$2"',
                   "check", ROOT / "scripts/release_toolchain.sh"]
        for path, digest_value, ok in ((link, self.expected, False), (self.path, "0" * 64, False),
                                       (self.path, self.expected, True)):
            result = subprocess.run([*command, path], capture_output=True,
                                    env=dict(os.environ, PRPL_COMPILER_SHA256=digest_value))
            self.assertEqual(result.returncode == 0, ok, result.stderr)
        probe = subprocess.run([sys.executable, "-B", ROOT / "scripts/run_conformance.py"],
                               env=dict(os.environ, PRPL_BIN=str(link), PRPL_COMPILER_SHA256=self.expected),
                               capture_output=True, text=True)
        self.assertNotEqual(probe.returncode, 0)
        self.assertIn("Compiler changed during verification", probe.stderr)
        Candidate(self.path, self.expected).verify()

    def test_change_during_run_and_recovery(self):
        candidate = Candidate(self.path, self.expected)
        with self.assertRaisesRegex(ValueError, "digest"):
            with isolated_suite(candidate) as (tree, env):
                self.assertEqual(env["PRPL_NO_CACHE"], "1")
                self.assertNotEqual(Path(env["PRPL_CACHE_DIR"]), Path(os.environ.get("PRPL_CACHE_DIR", ".")))
                self.path.write_bytes(b"replaced")
        self.assertFalse(tree.exists())
        with self.assertRaisesRegex(ValueError, "changed"):
            candidate.check_identity()
        self.path.write_bytes(b"selected")
        Candidate(self.path, self.expected).verify()

    def test_disabled_cache_write_and_recovery(self):
        candidate = Candidate(self.path, self.expected)
        with self.assertRaisesRegex(ValueError, "disabled native cache"):
            with isolated_suite(candidate) as (_, env):
                (Path(env["PRPL_CACHE_DIR"]) / "object").touch()
        with isolated_suite(candidate) as (_, env):
            self.assertFalse(list(Path(env["PRPL_CACHE_DIR"]).iterdir()))

    def test_inventory_removal_rename_duplicate_and_recovery(self):
        tree = shutil.copytree(SUITE, self.root / "cases")
        expected = inventory(tree)
        source = tree / next(iter(expected))
        renamed = source.with_name("renamed.prpl")
        source.rename(renamed)
        with self.assertRaisesRegex(ValueError, "inventory"):
            inventory(tree)
        renamed.rename(source)
        index = tree / "inventory.csv"
        original = index.read_text()
        for changed in (original.rsplit("\n", 2)[0], original + original.splitlines()[1] + "\n"):
            index.write_text(changed)
            with self.assertRaises(ValueError):
                inventory(tree)
        index.write_text(original)
        self.assertEqual(inventory(tree), expected)


if __name__ == "__main__":
    unittest.main()
