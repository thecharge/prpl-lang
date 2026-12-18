"""Replay stale index contents and new native files against the actual format gate."""

from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

from check import POLICY


class NativeFormatTests(unittest.TestCase):
    def test_working_and_index_checks_read_their_own_source(self):
        checker = Path(__file__).with_name("native_format.py").resolve()
        with TemporaryDirectory() as work:
            root = Path(work)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            policy = root / POLICY
            policy.parent.mkdir(parents=True)
            policy.write_text("[complexity]\ncopies=[]\nvendor=[]\n")
            (root / ".clang-format").write_text("BasedOnStyle: LLVM\n")
            source = root / "new file.c"
            source.write_text("int   n;\n")

            def run(*flags):
                return subprocess.run([sys.executable, "-B", checker, *flags], cwd=root,
                                      capture_output=True, text=True, timeout=30)

            self.assertNotEqual(run().returncode, 0)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            source.write_text("int n;\n")
            self.assertEqual(run().returncode, 0)
            self.assertNotEqual(run("--staged").returncode, 0)
            subprocess.run(["git", "add", "--", source.name], cwd=root, check=True)
            self.assertEqual(run("--staged").returncode, 0)
            source.write_text("int    n;\n")
            self.assertEqual(run("--staged").returncode, 0)
            self.assertNotEqual(run().returncode, 0)


if __name__ == "__main__":
    unittest.main()
