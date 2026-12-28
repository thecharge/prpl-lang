"""Protect exported spelling edits and verify recovery through the installed CLI."""

from pathlib import Path
import json
import shutil
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]


class SpellingWorkspace(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = shutil.copytree(ROOT / "examples/21_payments_workspace", Path(temp.name) / "payments")
        self.lib = self.root / "money/lib.prpl"
        self.main = self.root / "app/main.prpl"
        self.lib.write_text(self.lib.read_text() + asset_text("hooks/test_spelling_workspace/typo_export.prpl"))
        self.main.write_text("use `money`\nprint(money.inpt())\n")

    def check_output(self):
        result = subprocess.check_output([self.cli, "run", "--vm", self.main], cwd=self.root)
        self.assertEqual(result, b"3\n")

    def snapshot(self):
        return {p: p.read_bytes() for p in self.root.rglob("*.prpl")}

    def fix(self, path, success):
        before = self.snapshot()
        result = subprocess.run([self.cli, "spell", "--fix", path], cwd=self.root, capture_output=True)
        if success:
            self.assertEqual(result.returncode, 0, result.stderr)
        else:
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(before, self.snapshot())
        return result

    def test_partial_and_complete_export_edits(self):
        self.check_output()
        for path in (self.main, self.lib):
            self.assertIn(b"cannot safely rename", self.fix(path, False).stderr)
        self.fix(self.root, True)
        self.assertIn("money.input()", self.main.read_text())
        self.assertIn("🌍\nexport fn input()", self.lib.read_text())
        self.check_output()
        before = self.snapshot()
        self.fix(self.root, True)
        self.assertEqual(before, self.snapshot())

    def test_peripheral_terms_keep_typo_detection(self):
        project = self.root / "peripherals"
        project.mkdir()
        shutil.copy(ROOT / "runtime/embedded/pkg.toml", project)
        source = project / "probe.prpl"
        source.write_text("// UART USB SPI DMA descriptor performace\n")
        result = subprocess.run([self.cli, "spell", "--json", source], capture_output=True)
        self.assertEqual(result.returncode, 1, result)
        self.assertEqual([issue["word"] for issue in json.loads(result.stdout)["issues"]], ["performace"])
        source.write_text("// UART USB SPI DMA descriptor performance\n")
        subprocess.run([self.cli, "spell", "--check", source], check=True)

    def test_sibling_collision_and_recovery(self):
        sibling = self.lib.with_name("another.prpl")
        sibling.write_text("export fn input(): int { return 7 }\n")
        self.assertIn(b"cannot safely rename", self.fix(self.root, False).stderr)
        self.check_output()
        sibling.write_text("export fn total(): int { return 7 }\n")
        self.fix(self.root, True)
        self.check_output()

    def test_readonly_and_suppressed_references(self):
        self.lib.chmod(0o444)
        self.fix(self.root, False)
        self.lib.chmod(0o644)
        original = self.main.read_text()
        self.main.write_text("// prpl-spell:ignore inpt\n" + original)
        self.assertIn(b"cannot safely rename", self.fix(self.root, False).stderr)
        self.main.write_text(original)
        self.fix(self.root, True)
        self.check_output()


if __name__ == "__main__":
    SpellingWorkspace.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
