"""Enforce the same sentence boundary in each public text surface."""

from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from hashlib import sha256
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from published_prose import PublishedProse
from reviewed_pages import review_errors
from check_prose import check_text


class PageReview(unittest.TestCase):
    def test_inventory_rejects_missing_stale_duplicate_and_open_reviews(self):
        with TemporaryDirectory() as work:
            root = Path(work)
            page = root / "index.html"
            page.write_text("<p>Run the compiler.</p>")
            inventory = root / "review.csv"
            header = "page,status,instruction,sha256\n"
            row = f"index.html,checked,Run the compiler,{sha256(page.read_bytes()).hexdigest()}\n"
            for body in ("", row * 2, row.replace("checked", "open"), row.replace("index", "gone")):
                inventory.write_text(header + body)
                self.assertTrue(list(review_errors(root, inventory)))
            inventory.write_text(header + row)
            self.assertFalse(list(review_errors(root, inventory)))
            page.write_text("<p>Run another compiler.</p>")
            self.assertTrue(list(review_errors(root, inventory)))


class SentenceBoundaries(unittest.TestCase):
    def test_markdown_and_bundled_ide_help(self):
        for size in (20, 21):
            text = " ".join(["word"] * size)
            for template in ("# {}", "- {}", "> {}", "| field | {} |", "**{}**"):
                errors = check_text("ide#guide", template.format(text))
                self.assertEqual(len(errors), int(size > 20), errors)
                if errors:
                    self.assertIn("ide#guide:1:", errors[0])

    def test_exact_limit_in_visible_and_revealed_content(self):
        for size in (20, 21):
            text = " ".join(["word"] * size)
            for template in ("<li>{}</li>", "<td>{}</td>", "<caption>{}</caption>",
                             "<h2>{}</h2>", "<button title='{}'>Run</button>",
                             "<details><summary>Open</summary>{}</details>",
                             '<div class="mermaid">flowchart LR\nnode["{}"]</div>',
                             '<label><strong>Enter</strong> {}</label>'):
                with self.subTest(template=template, words=size):
                    parser = PublishedProse("guide.html")
                    parser.feed("\n" + template.format(text))
                    parser.close()
                    expected = size + int("Enter" in template) > 20
                    self.assertEqual(bool(parser.errors), expected, parser.errors)
                    if expected:
                        self.assertRegex(parser.errors[0], r"guide.html:[23]: 2[12] words")


if __name__ == "__main__":
    unittest.main()
