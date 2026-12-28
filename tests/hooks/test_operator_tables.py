"""Exercise the same table inputs through portal rendering and bundled IDE help."""

from html import unescape
from pathlib import Path
import re
import sys
import unittest

from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import site_markdown as md
import prpl_highlight
from check_docs_standards import check_help_text

MIXED = r"""| Field | Expression | Notes |
| --- | --- | --- |
| left \| right | ``row[`a|b`] || fallback`` | `x \|> f` |
| empty | | ```a``b|c``` |
"""
REFERENCE = ROOT / "docs/PRPL-Syntax.md"


class Tables(unittest.TestCase):
    def test_native_lesson_keeps_highlighting_without_browser_action(self):
        source = "let response = http.app()"
        local = md.render_code_block("prpl local", source, "./ide/")
        self.assertIn('class="tok-kw"', local)
        self.assertIn("Local program", local)
        self.assertNotIn("href=", local)
        browser = md.render_code_block("prpl", source, "./ide/")
        self.assertIn('href="./ide/', browser)

    def test_integer_highlighting(self):
        code = asset_text("hooks/test_operator_tables/integer_highlighting.prpl")
        for renderer in (md, prpl_highlight):
            output = renderer.highlight_prpl(code)
            self.assertEqual(unescape(re.sub(r"</?span[^>]*>", "", output)), code)
            ops = re.findall(r'<span class="tok-op">(.*?)</span>', output)
            self.assertEqual([unescape(op) for op in ops if op != "="], ["~", "&", "|", "xor", "<<", ">>", ">>>"])

    def test_operator_and_level_rows(self):
        lines = REFERENCE.read_text().splitlines()
        for label, header, expected, code in [
            ("Logical OR", "Precedence", 4, "`||`"),
            ("Pipeline", "Precedence", 4, "`|>`"),
            ("Systems and concurrency", "Level", 3, "pipelines (`|>`)"),
        ]:
            with self.subTest(label=label):
                title = next(row for row in lines if row.startswith(f"| {header} |"))
                row = next(row for row in lines if f"| {label} |" in row)
                self.assertEqual(len(md.split_table_row(title)), expected)
                cells = md.split_table_row(row)
                self.assertEqual(len(cells), expected)
                self.assertIn(code, cells[2])

    def test_mixed_spans(self):
        first, second = MIXED.splitlines()[2:]
        self.assertEqual(md.split_table_row(first), ["left | right", "``row[`a|b`] || fallback``", "`x |> f`"])
        self.assertEqual(md.split_table_row(second), ["empty", "", "```a``b|c```"])
        self.assertEqual(md.split_table_row(r"| a\\|b |"), [r"a\\", "b"])
        self.assertEqual(md.split_table_row("| a | b ||"), ["a", "b", ""])
        self.assertEqual(md.split_table_row(r"| a | b\|"), ["a", "b|"])
        self.assertEqual(md.split_table_row("| `unmatched | b |"), ["`unmatched", "b"])

    def test_embedded_fixture(self):
        html, _ = md.md_to_html(MIXED, "")
        self.assertEqual(re.findall(r"<code>(.*?)</code>", html), ["row[`a|b`] || fallback", "x |&gt; f", "a``b|c"])
        self.assertEqual(md.help_tables(MIXED, "mixed.md").strip(), html)
        fenced = "```prpl\n" + MIXED + "```\n"
        self.assertEqual(md.help_tables(fenced, "mixed.md"), fenced)

    def test_each_help_cell_keeps_both_prose_limits(self):
        short = "word " * 15
        def verify(first):
            source = f"Title\n\n| A | B |\n| --- | --- |\n| {first} | {short} |\n"
            return check_help_text("fixture", md.help_tables(source, "fixture"))
        self.assertEqual(verify(short), [])
        self.assertIn("fixture:3: sentence has 21 words", verify("word " * 21)[0])
        self.assertIn("fixture:3: paragraph has 7 sentences", verify("Word. " * 7)[0])

    def test_damage_and_restore(self):
        original = REFERENCE.read_text()
        line = next(i for i, row in enumerate(original.splitlines(), 1) if "| Logical OR |" in row)
        for render in [lambda text: md.md_to_html(text, "", source="syntax.md")[0],
                       lambda text: md.help_tables(text, "syntax.md")]:
            good = render(original).encode()
            for replacement, width in [("| Logical OR ", 3), ("| Logical | OR |", 5)]:
                damaged = original.replace("| Logical OR |", replacement, 1)
                with self.assertRaisesRegex(ValueError, rf"syntax\.md:{line}: expected 4 cells, got {width}"):
                    render(damaged)
                self.assertEqual(render(damaged.replace(replacement, "| Logical OR |", 1)).encode(), good)
            with self.assertRaisesRegex(ValueError, r"syntax\.md:2: expected 2 cells, got 1"):
                render("| A | B |\n| --- |\n| 1 | 2 |\n")


if __name__ == "__main__" and sys.argv[1:] == ["--fixture"]:
    print(md.help_tables(MIXED, "mixed.md"))
elif __name__ == "__main__":
    unittest.main()
