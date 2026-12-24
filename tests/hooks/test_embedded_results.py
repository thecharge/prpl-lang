"""Verify the shipped replay, including the failing packet, its fix and the receipt."""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT/"scripts"))
import embedded_results as results


class EmbeddedResults(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.record = results.read(ROOT)
        archive = ROOT/"site/benchmarks/peripherals.zip"
        if args.installed:
            installed = cli.parents[1]/"share/prpl/examples/peripherals.zip"
            self.assertEqual(installed.read_bytes(), archive.read_bytes())
            archive = installed
        with zipfile.ZipFile(archive) as project:
            self.assertCountEqual(project.namelist(), self.record["sources"])
            for name, digest in self.record["sources"].items():
                self.assertEqual(sha256(project.read(name)).hexdigest(), digest)
            project.extractall(self.work)

    def test_change_input_and_restore(self):
        source = self.work/results.DEMO/"main.prpl"
        original = source.read_bytes()
        source.write_bytes(original.replace(b"132, 3, 226]", b"132, 3, 225]"))
        with self.assertRaisesRegex(ValueError, "Different embedded replay sources"):
            results.validate(self.work, self.record)
        source.write_bytes(original)
        results.validate(self.work, self.record)

    def test_reject_changed_reading_record_and_missing_sample(self):
        for key, wrong in (("corrected", self.record["filtered"]), ("samples", self.record["samples"][:-1]),
                           ("rv32", [[1, 0, 0, 2, 1, 65537]]*2), ("kind", "physical")):
            with self.subTest(key=key), self.assertRaises(ValueError):
                results.validate(self.work, {**self.record, key: wrong})
        results.validate(self.work, self.record)

    def execute(self, script, *extra):
        env = dict(os.environ, PATH=f"{cli.parent}:{os.environ['PATH']}", PRPL_NO_CACHE="1")
        return subprocess.check_output([sys.executable, "-B", script, *extra], cwd=self.work,
                                       env=env, text=True, timeout=300)

    def test_walkthrough(self):
        output = self.execute(results.DEMO/"replay.py", *(["--emulate"] if args.emulate else []))
        self.assertIn("accepted=5 missing=2 corrupt=1 duplicate=1 stale=1", output)
        self.assertIn("accepted=6 missing=1 corrupt=0 duplicate=1 stale=1", output)
        self.assertIn(self.record["output"], output)
        self.assertIn(self.record["repaired"], output)
        if args.emulate:
            self.assertIn("Two simulated RV32 runs matched.", output)
        print(output, end="")
        if args.installed:
            for name in ("uart", "streams"):
                self.execute(f"tests/hooks/test_embedded_{name}.py", cli)
        self.assertEqual(results.sources(self.work), self.record["sources"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--installed", action="store_true")
    parser.add_argument("--emulate", action="store_true")
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    unittest.main(argv=sys.argv[:1])
