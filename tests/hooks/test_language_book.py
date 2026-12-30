"""Exercise the language documentation gate with a real candidate CLI."""

from pathlib import Path
import re
import os
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from verify_language_book import BOOKS, CURRICULUM, SOURCE, verify, verify_index


class LanguageBookTests(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory(prefix="prpl-book-test-")
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.source = self.root / SOURCE
        self.original = (ROOT / SOURCE).read_text()
        shutil.copytree(ROOT / "docs/data", self.root / "docs/data")
        shutil.copyfile(ROOT / CURRICULUM, self.root / CURRICULUM)
        self.source.write_text(self.original)

    def generate(self):
        return subprocess.run([self.cli, "doc", self.source], cwd=self.root,
                              capture_output=True, text=True)

    def test_each_required_lesson_must_execute_before_writing(self):
        curriculum = tomllib.loads((ROOT / CURRICULUM).read_text())
        for lesson in curriculum["lessons"]:
            with self.subTest(lesson=lesson):
                marker = f'@doc(`{lesson}`)'
                self.assertEqual(self.original.count(marker), 1)
                self.source.write_text(self.original.replace(marker, ""))
                result = self.generate()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(lesson, result.stderr)
                self.assertFalse(any((self.root / book).exists() for book in BOOKS))
        self.source.write_text(self.original)
        self.assertEqual(self.generate().returncode, 0)
        for lesson in curriculum["lessons"]:
            page = (Path("docs/PRPL-Syntax.md") if lesson.startswith("syntax/")
                    else Path("docs", lesson).with_suffix(".md"))
            self.assertEqual((self.root / page).read_bytes(), (ROOT / page).read_bytes())

    def test_csv_lesson_runs_with_its_declared_tier_and_real_fixture(self):
        fixture = self.root / "docs/data/people.csv"
        fixture.unlink()
        result = self.generate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("CSV", result.stderr)
        shutil.copyfile(ROOT / "docs/data/people.csv", fixture)
        self.source.write_text(self.original.replace("@e2e", ""))
        result = self.generate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("E043", result.stderr)
        self.source.write_text(self.original)
        self.assertEqual(self.generate().returncode, 0)
        verify(self.cli, self.root)

    def test_orphan_stale_missing_and_staged_pages(self):
        self.assertEqual(self.generate().returncode, 0)
        page = self.root / BOOKS[0] / "01-hello-and-install.md"
        original = page.read_bytes()
        page.unlink()
        with self.assertRaisesRegex(ValueError, page.name):
            verify(self.cli, self.root)
        page.write_bytes(original + b" ")
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)
        page.write_bytes(original)
        with self.assertRaisesRegex(ValueError, page.name):
            verify_index(self.cli, self.root)
        subprocess.run(["git", "add", page], cwd=self.root, check=True)
        verify_index(self.cli, self.root)
        orphan = page.with_name("orphan.md")
        orphan.touch()
        with self.assertRaisesRegex(ValueError, orphan.name):
            verify(self.cli, self.root)
        orphan.unlink()
        (self.root / CURRICULUM).unlink()
        with self.assertRaisesRegex(ValueError, CURRICULUM.name):
            verify(self.cli, self.root)
        shutil.copyfile(ROOT / CURRICULUM, self.root / CURRICULUM)
        verify(self.cli, self.root)

    def test_empty_suite_fails_with_and_without_a_kb_manifest(self):
        (self.root / CURRICULUM).unlink()
        self.source.write_text('test `ordinary` { assert(true, `ok`) }\n')
        manifest = self.source.with_name("kb.toml")
        for packaged in (False, True):
            if packaged:
                manifest.write_text('[book]\ntitle = "Test"\n[sections]\n')
            result = self.generate()
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("no documentation tests", result.stderr)
            self.assertFalse((self.root / "docs/kb.json").exists())

    def test_syntax_reference_requires_its_example_even_after_curriculum_edit(self):
        lesson = "language/02-bindings-and-math"
        curriculum = self.root / CURRICULUM
        original = curriculum.read_text()
        published = self.root / "docs/PRPL-Syntax.md"
        self.source.write_text(self.original.replace(f'@doc(`{lesson}`)', ""))
        curriculum.write_text(original.replace(f'    "{lesson}",\n', ""))
        result = self.generate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(lesson, result.stderr)
        self.assertFalse(published.exists())
        self.source.write_text(self.original)
        curriculum.write_text(original)
        self.assertEqual(self.generate().returncode, 0)
        self.assertEqual(published.read_bytes(), (ROOT / "docs/PRPL-Syntax.md").read_bytes())
        self.assertIn("port=445 kbps=640 pow=512 poly=19 sign=-1", published.read_text())
        published.write_text(published.read_text().replace("port=445 kbps=640 pow=512 poly=19 sign=-1", "port=999 kbps=640 pow=512 poly=19 sign=-1"))
        with self.assertRaisesRegex(ValueError, "PRPL-Syntax"):
            verify(self.cli, self.root)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)
        self.assertEqual(self.generate().returncode, 0)
        with self.assertRaisesRegex(ValueError, "PRPL-Syntax"):
            verify_index(self.cli, self.root)
        subprocess.run(["git", "add", published], cwd=self.root, check=True)
        verify_index(self.cli, self.root)

    def test_published_syntax_examples_pass_native_tests(self):
        self.assertEqual(self.generate().returncode, 0)
        published = (self.root / "docs/PRPL-Syntax.md").read_text()
        recipes = re.findall(r"^```prpl\n(.*?)\n```$", published, re.MULTILINE | re.DOTALL)
        self.assertEqual(len(recipes), 16)
        source = self.root / "docs/syntax-example.prpl"
        for recipe in recipes[1:]:
            with self.subTest(recipe=recipe):
                source.write_text(recipe + "\n")
                subprocess.run([self.cli, "fmt", "--check", source], check=True, capture_output=True)
                result = subprocess.run([self.cli, "test", "--level", "2", source], cwd=source.parent,
                                        env=dict(os.environ, PRPL_NO_CACHE="1"),
                                        capture_output=True, text=True, timeout=90)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn("engine: native C11", result.stdout)
                self.assertIn("1 passed, 0 failed", result.stdout)

    def test_published_program_edit_and_repair(self):
        self.assertEqual(self.generate().returncode, 0)
        published = (self.root / "docs/PRPL-Syntax.md").read_text()
        recipe, output = re.search(r"```prpl\n(.*?)```\n\nOutput:\n\n```text\n(.*?)```",
                                   published, re.DOTALL).groups()
        values = "[10, 20, 30, 40, 50]"
        original = "[10, 20, 90, 40, 50]"
        expected = f"[10, 20]\n[40, 50]\n{values}\n{original}\n[20, 30, 40]\n50\n"
        self.assertEqual(output, expected)
        wrong = f"[10, 20, 90]\n[40, 50]\n[10, 20, 90, 30, 40, 50]\n{original}\n[20, 90, 30]\n50\n"
        source = self.root / "readings.prpl"
        for program, answer in ((recipe, expected), (recipe.replace("[..2]", "[..3]"), wrong), (recipe, expected)):
            source.write_text(program)
            subprocess.run([self.cli, "fmt", "--check", source], check=True, capture_output=True)
            for mode in ([], ["--vm"]):
                result = subprocess.run([self.cli, "run", *mode, "--level", "1", source], cwd=self.root,
                                        env=dict(os.environ, PRPL_NO_CACHE="1"), capture_output=True,
                                        text=True, timeout=90, check=True)
                self.assertEqual(result.stdout, answer)

    def test_inline_program_rejects_missing_dependencies(self):
        self.assertEqual(self.generate().returncode, 0)
        reference = self.root / "docs/PRPL-Syntax.md"
        original = reference.read_bytes()
        self.source.write_text(self.original.replace("print(before)", "print(correct(before, 0, 0))"))
        result = self.generate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("syntax/replace-reading", result.stderr)
        self.assertEqual(reference.read_bytes(), original)
        self.source.write_text(self.original)
        self.assertEqual(self.generate().returncode, 0)
        self.assertEqual(reference.read_bytes(), original)

    def test_invalid_curriculum_reports_file_and_preserves_existing_reference(self):
        self.assertEqual(self.generate().returncode, 0)
        reference = self.root / "docs/PRPL-Syntax.md"
        published = reference.read_bytes()
        curriculum = self.root / CURRICULUM
        original = curriculum.read_bytes()
        curriculum.write_text('lessons = "one"\n')
        result = self.generate()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(curriculum.name, result.stderr)
        self.assertIn("E037", result.stderr)
        self.assertIn("cannot load the lesson curriculum", result.stderr)
        self.assertEqual(reference.read_bytes(), published)
        curriculum.write_bytes(original)
        self.assertEqual(self.generate().returncode, 0)
        self.assertEqual(reference.read_bytes(), published)


if __name__ == "__main__":
    LanguageBookTests.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
