"""Reject changes to every input of a reused site check."""

import copy
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from site_verification import SUCCESS, SiteVerification, site_key
from verify_site_delivery import PAGES_FILES, check_publication


class PublishTests(unittest.TestCase):
    def test_build_and_link_failure_keep_previous_site_then_recover(self):
        import build_pages as pages
        def generate(path):
            path.mkdir()
            (path / ".nojekyll").touch()
            (path / "index.html").write_text("new")

        with tempfile.TemporaryDirectory() as work:
            out = Path(work) / "site"
            generate(out)
            index = out / "index.html"
            index.write_text("old")
            with patch.object(pages, "build_site", side_effect=ValueError("stale receipt")):
                with self.assertRaisesRegex(ValueError, "stale receipt"):
                    pages.publish_local(out, True)
            self.assertEqual(index.read_text(), "old")
            with patch.object(pages, "build_site", side_effect=generate):
                with patch.object(pages, "check_links", return_value=["broken"]):
                    self.assertEqual(pages.publish_local(out, True), 1)
                self.assertEqual(index.read_text(), "old")
                self.assertEqual(pages.publish_local(out, True), 0)
            self.assertEqual(index.read_text(), "new")
            self.assertEqual(list(Path(work).iterdir()), [out])
            (out / ".nojekyll").unlink()
            with self.assertRaisesRegex(ValueError, "unrelated"):
                pages.publish_local(out, True)


class ReuseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for folder in ("scripts", "site", ".githooks"):
            (self.root / folder).mkdir()
        for filename in ("AGENTS.md", ".githooks/pre-push", "scripts/verify_delivery.sh", "input.md", "site/index.html"):
            (self.root / filename).write_text("first\n")
        self.script = self.root / "scripts/build_pages.py"
        self.script.write_text(f"from pathlib import Path\nwith Path('count').open('a') as f: f.write('x')\nprint({SUCCESS!r})\n")
        self.git("init", "--quiet")
        self.git("add", ".")
        self.git("-c", "user.name=Review", "-c", "user.email=review@example.test",
                 "commit", "--quiet", "-m", "fixture")
        self.gate = SiteVerification(self.root)

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.root, check=True)

    def test_stage_inputs_include_environment_and_tool_bytes(self):
        original = site_key(self.root)
        with patch.dict(os.environ, {"LANG": "fixture"}):
            self.assertNotEqual(original, site_key(self.root))
        with patch("site_verification.shutil.which", return_value=str(self.script)):
            self.assertNotEqual(original, site_key(self.root))
        self.assertEqual(original, site_key(self.root))

    def test_publication_requires_regular_files_and_correct_domain(self):
        site = self.root / "site"
        for name in PAGES_FILES:
            path = site / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("test")
        with self.assertRaises(ValueError):
            check_publication(site)
        (site / "CNAME").write_text("prpl.sndv.xyz")
        check_publication(site)
        for name in PAGES_FILES:
            path = site / name
            data = path.read_bytes()
            path.unlink()
            with self.assertRaises(ValueError):
                check_publication(site)
            path.symlink_to(site / "index.html")
            with self.assertRaises(ValueError):
                check_publication(site)
            path.unlink()
            path.write_bytes(data)
        check_publication(site)

    def test_only_one_execution_for_two_consumers(self):
        self.gate.run()
        self.gate.reuse()
        self.assertEqual(self.gate.executions, 1)
        self.assertEqual((self.root / "count").read_text(), "x")

    def test_changed_files_and_index(self):
        self.gate.run()
        for name in ("input.md", "scripts/verify_delivery.sh", "site/index.html", "scripts/build_pages.py"):
            with self.subTest(name=name):
                path = self.root / name
                original = path.read_bytes()
                path.write_bytes(original + b"# changed\n")
                with self.assertRaises(ValueError):
                    self.gate.reuse()
                path.write_bytes(original)
                self.gate.reuse()
        self.git("add", "count")
        with self.assertRaises(ValueError):
            self.gate.reuse()

    def test_wrong_tool_and_incomplete_result(self):
        self.gate.run()
        original = copy.deepcopy(self.gate.receipt)
        with patch("site_verification.sys.version", "changed interpreter"):
            with self.assertRaises(ValueError):
                self.gate.reuse()
        for field in ("inputs", "result", "exit"):
            self.gate.receipt = {k: v for k, v in original.items() if k != field}
            with self.assertRaises(ValueError):
                self.gate.reuse()
        self.gate.receipt = original
        self.gate.reuse()

    def test_failed_or_silent_producer(self):
        for program, error in (("raise SystemExit(1)", subprocess.CalledProcessError), ("pass", ValueError)):
            self.script.write_text(program)
            with self.assertRaises(error):
                self.gate.run()
            with self.assertRaises(ValueError):
                self.gate.reuse()


if __name__ == "__main__":
    unittest.main()
