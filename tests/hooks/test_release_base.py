"""Verify transitions, missing or moved predecessors and recovery."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import release_base as base


class ReleaseBase(unittest.TestCase):
    def test_two_transitions_and_tag_recovery(self):
        with tempfile.TemporaryDirectory() as repo:
            def git(*args):
                return subprocess.check_output(["git", *args], cwd=repo, text=True).splitlines()

            def commit():
                git("-c", "user.name=Test", "-c", "user.email=test@example.com",
                    "commit", "-q", "--allow-empty", "-m", "test: advance")
                return git("rev-parse", "HEAD")[0]

            git("init", "-q")
            first = commit()
            pin = dict(tag="v1.2.3", commit=first)
            second = commit()
            with self.assertRaises(ValueError):
                base.check(git, "v1.2.4", pin)
            git("tag", pin["tag"], first)
            self.assertEqual(base.check(git, "v1.2.4", pin), first)
            with self.assertRaises(ValueError):
                base.check(git, "v1.2.4", dict(pin, commit="0"*40))
            git("tag", "v1.2.4", second)
            self.assertEqual(base.check(git, "v1.2.4", pin), first)
            commit()
            with self.assertRaises(ValueError):
                base.check(git, "v1.2.5", pin)
            with self.assertRaises(ValueError):
                base.check(git, "v1.2.4", pin)
            self.assertEqual(base.check(git, "v1.2.5", dict(tag="v1.2.4", commit=second)), second)

    def test_reject_bad_pin_and_recover(self):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "pin.toml"
            text = base.PIN.read_text()
            for field in ("commit", "archive_sha256", "cli_sha256", "tag"):
                path.write_text(text.replace(f'{field} = "', f'{field} = "../'))
                with self.assertRaises(ValueError):
                    base.read_pin(path)
            path.write_text(text)
            self.assertEqual(base.read_pin(path), base.read_pin())


if __name__ == "__main__":
    unittest.main()
