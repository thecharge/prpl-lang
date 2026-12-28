"""Independent Unicode scalar, offset and regex diagnostic oracles."""
from pathlib import Path
import sys
import unittest

from prpl_assets import asset_text
import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()

PREFIX = "use `std/regex`\n"


class Scanning(engines.Engines):
    def test_scalars(self):
        source = PREFIX + asset_text("hooks/test_regex_parity/scalars.prpl")
        output = ('["éé", "é"]\n["éé🤖"]\n["a", "é", "🤖", "e", "́"]\n'
                  '["αβγ", "δ"]\n["a🤖", "😀", "Ω"]\nfalse true\n["é🤖🤖", "🤖é"]\n')
        self.verify(source, output)
        self.sanitize(source, output)

    def test_offsets(self):
        self.verify(PREFIX + asset_text("hooks/test_regex_parity/offsets.prpl"),
                    '🫐X🍉Xß\n["🫐", "🍉", "ß"]\n!é!🤖!\n["", "é", "🤖", ""]\n["", "", ""]\n["abc", "b"]\n')

    def test_boundaries(self):
        self.verify(PREFIX + asset_text("hooks/test_regex_parity/boundaries.prpl"),
                    '["hi", "hi"]\nhi high t!s\n["", ""]\n["🥁é!", "·"]\n["hi é💜"]\n["β3", "2"]\n')

    def test_flags(self):
        self.verify(PREFIX + asset_text("hooks/test_regex_parity/flags.prpl"),
                    'true\n["WARN", "Error"]\n["AbC", "xY"]\ntrue\ntrue\nfalse\ntrue false\nfalse\n')

    def test_equivalent_case(self):
        self.verify(PREFIX + asset_text("hooks/test_regex_parity/equivalent_case.prpl"),
                    'true true\n["kKKsSſ"]\n["Σσςσ"]\n["ẞß"]\n["k", "s"]\n["k", "s"]\n["abc"]\n')

    def test_providers(self):
        self.providers(PREFIX + r"""print(regex.find_all(`é+|🤖`, `aéé☘🤖`))
print(regex.is_match(`(?i)Α\\bB`, `αb`))
""", '["éé", "🤖"]\ntrue\n', unavailable_on_mcu="std/regex")

    def test_zero(self):
        self.verify(PREFIX + asset_text("hooks/test_regex_parity/zero.prpl"),
                    'true false\n"x\\u0000🤖"\n"é!"\n3\n2\n')


class Invalid(engines.Engines):
    def test_dynamic(self):
        source = PREFIX + asset_text("hooks/test_regex_parity/dynamic_invalid.prpl")
        self.verify(source, "true\n", "F010: invalid regular expression", 4)
        self.verify(PREFIX + "print(regex.is_match(`a+`, `a`))\n", "true\n")

    def test_literal(self):
        for method in ["is_match", "is_match_i", "find_all", "replace", "split"]:
            with self.subTest(method=method):
                tail = ", `x`" if method == "replace" else ""
                self.verify(PREFIX + f"print(regex.{method}(`[`, `abc`{tail}))\n",
                            "", "F010: invalid regular expression", 2)

    def test_invalid_syntax(self):
        for pattern in ["*a", "a++", "[z-a]", "(?x)a", "a\\{3,2}", "a\\{9999999}", "("]:
            with self.subTest(pattern=pattern):
                self.verify(PREFIX + f"print(regex.is_match(`{pattern}`, `abc`))\n",
                            "", "F010: invalid regular expression", 2)


class Search(engines.Engines):
    def test_file(self):
        (self.work / "data").write_text("a🤣éé!é\né🤖\nzá\n")
        self.verify(PREFIX + asset_text("hooks/test_regex_parity/search_file.prpl"),
                    '2 4 false\n["1:6:5:éé", "1:11:10:é", "2:1:13:é", "2:3:15:🤖"]\n'
                    '["éé", "é", "é", "🤖"]\n2 4\n')

    def test_many(self):
        (self.work / "data").write_text("é🤖" * 150 + "\n")
        self.verify(PREFIX + asset_text("hooks/test_regex_parity/search_many.prpl"), '1 300 300\n🤖\n')

    def test_invalid_files(self):
        for args in ["search_file(`[`, `missing`, {})", "search_files(`[`, [], {})",
                     "search_files(`good`, [], {patterns: [`good`, `[`]})"]:
            with self.subTest(call=args):
                self.verify(PREFIX + f"print(regex.{args}.error)\n",
                            "", "F010: invalid regular expression", 2)

    def test_limits(self):
        nested = "(" * 64 + "é" + ")" * 64
        source = PREFIX + asset_text("hooks/test_regex_parity/limits_template.prpl").replace("__NESTED__", nested)
        self.verify(source, "true\ntrue\n", "F010: invalid regular expression", 4)
        self.verify(PREFIX + f"print(regex.is_match(`({nested})`, `é`))\n",
                    "", "F010: invalid regular expression", 2)


if __name__ == "__main__":
    unittest.main()
