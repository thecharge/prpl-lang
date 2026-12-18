"""Exercise the published script inventory, interpolation, and both sides of the word limit."""

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from published_script_prose import check_script, scripts


class ScriptText(unittest.TestCase):
    def test_dynamic_text_boundaries_and_location(self):
        with tempfile.TemporaryDirectory() as work:
            page = Path(work) / "help.js"
            for size in (20, 21):
                words = " ".join(["word"] * (size - 1))
                for expression in (f'"{words} " + label', f'`{words} ${{label}}`',
                                   f'"{words}" + (ready ? " finished" : "")'):
                    with self.subTest(expression=expression):
                        page.write_text(f"// Published help\nel.title = {expression};")
                        errors = check_script(page)
                        self.assertEqual(len(errors), int(size > 20), errors)
                        if errors:
                            self.assertIn("help.js:2: 21 words", errors[0])

    def test_future_scripts_in_nested_directories_are_checked(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            first = root / "assets/help/nested.js"
            supplied = root / "ide/vendor/editor.js"
            for path in (first, supplied):
                path.parent.mkdir(parents=True)
                path.touch()
            self.assertEqual(scripts(root), [first])
            first.write_text("export const incomplete = ;")
            self.assertIn("cannot parse", check_script(first)[0])


if __name__ == "__main__":
    unittest.main()
