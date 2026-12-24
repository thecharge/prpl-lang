"""Independent Unicode scalar, offset and regex diagnostic oracles."""
from pathlib import Path
import sys
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()

PREFIX = "use `std/regex`\n"


class Scanning(engines.Engines):
    def test_scalars(self):
        source = PREFIX + r"""print(regex.find_all(`é+`, `aéébbé`))
print(regex.find_all(`[é🤖]+`, `áxéé🤖😀a`))
print(regex.find_all(`.`, `aé🤖é`))
print(regex.find_all(`[α-ω]+`, `αβγ#δ`))
print(regex.find_all(`[^é]+`, `a🤖é😀éΩ`))
print(regex.is_match(`[é]`, `á`), regex.is_match(`^[🤖]$`, `🤖`))
print(regex.find_all(`(é|🤖)\{2,3}`, `é🤖🤖!🤖é`))
"""
        output = ('["éé", "é"]\n["éé🤖"]\n["a", "é", "🤖", "e", "́"]\n'
                  '["αβγ", "δ"]\n["a🤖", "😀", "Ω"]\nfalse true\n["é🤖🤖", "🤖é"]\n')
        self.verify(source, output)
        self.sanitize(source, output)

    def test_offsets(self):
        self.verify(PREFIX + r"""print(regex.replace(`é+|🤖`, `🫐éé🍉🤖ß`, `X`))
print(regex.split(`[é🤖]+`, `🫐éé🍉🤖ß`))
print(regex.replace(``, `é🤖`, `!`))
print(regex.split(``, `é🤖`))
print(regex.find_all(`a*`, `é🤖`))
print(regex.find_all(`b|abc`, `abcb`))
""", '🫐X🍉Xß\n["🫐", "🍉", "ß"]\n!é!🤖!\n["", "é", "🤖", ""]\n["", "", ""]\n["abc", "b"]\n')

    def test_boundaries(self):
        self.verify(PREFIX + r"""print(regex.find_all(`\\bhi\\b`, `hi high this hi_ hi-1`))
print(regex.replace(`\\Bhi\\B`, `hi high this`, `!`))
print(regex.find_all(`\\b`, `éhi!`))
print(regex.find_all(`\\W+`, `hello🥁é!123·_`))
print(regex.find_all(`[\\D]+`, `2hi é💜9`))
print(regex.find_all(`[\\dα-ω]+`, `éβ3_2`))
""", '["hi", "hi"]\nhi high t!s\n["", ""]\n["🥁é!", "·"]\n["hi é💜"]\n["β3", "2"]\n')

    def test_flags(self):
        self.verify(PREFIX + r"""print(regex.is_match(`(?i)abc`, `ABC`))
print(regex.find_all(`(?i)warn|error`, `WARN ok Error no`))
print(regex.find_all(`(?i)[a-z]+`, `!AbC5xY`))
print(regex.is_match(`(?i)^é+ω$`, `ÉéΩ`))
print(regex.is_match_i(`é+ω`, `ÉéΩ`))
print(regex.is_match(`(?i)^([^a]+)$`, `aaA`))
print(regex.is_match(`(?i:a)bc`, `Abc`), regex.is_match(`(?i:a)bc`, `ABC`))
print(regex.is_match(`(?i)hello(?-i)X`, `HELLOx`))
""", 'true\n["WARN", "Error"]\n["AbC", "xY"]\ntrue\ntrue\nfalse\ntrue false\nfalse\n')

    def test_equivalent_case(self):
        self.verify(PREFIX + r"""print(regex.is_match_i(`k`, `K`), regex.is_match_i(`s`, `ſ`))
print(regex.find_all(`(?i)[Kſ]+`, `kKKsSſπ`))
print(regex.find_all(`(?i)[ς]+`, `Σσςσ`))
print(regex.find_all(`(?i)[ß]+`, `SSẞß`))
print(regex.find_all(`(?i)\\w+`, `ſKk-sé`))
print(regex.find_all(`(?i)[^\\W]+`, `ſKk-sé`))
print(regex.find_all(`(?i)\\bABC\\b`, `Kabcſ`))
""", 'true true\n["kKKsSſ"]\n["Σσςσ"]\n["ẞß"]\n["k", "s"]\n["k", "s"]\n["abc"]\n')

    def test_providers(self):
        self.providers(PREFIX + r"""print(regex.find_all(`é+|🤖`, `aéé☘🤖`))
print(regex.is_match(`(?i)Α\\bB`, `αb`))
""", '["éé", "🤖"]\ntrue\n', unavailable_on_mcu="std/regex")

    def test_zero(self):
        self.verify(PREFIX + r"""use `std/json`
let data = json.parse(`"é\\u0000🤖"`) or exit `bad json`
let s = data as text or exit `bad text`
let pattern = json.parse(`"\\u0000🤖"`) or exit `bad json`
let p = pattern as text or exit `bad text`
print(regex.is_match(p, s), regex.is_match(p, `é`))
print(json.format(regex.replace(`é`, s, `x`)))
print(json.format(regex.replace(p, s, `!`)))
print(regex.find_all(`.`, s).len)
print(regex.split(p, s).len)
""", 'true false\n"x\\u0000🤖"\n"é!"\n3\n2\n')


class Invalid(engines.Engines):
    def test_dynamic(self):
        source = PREFIX + """fn get(): text { return `[` }
print(regex.is_match(`abc`, `abc`))
print(regex.is_match(get(), `abc`))
print(`unreachable`)
"""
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
        self.verify(PREFIX + r"""let found = regex.search_file(`é+|🤖`, `data`, {
    only_matching: true, line_numbers: true, column: true, byte_offset: true
})
print(found.matches, found.match_spans, found.error)
print(found.lines)
let grouped = regex.search_file(`unused`, `data`, {patterns: [`é`, `é+`, `🤖`], only_matching: true})
print(grouped.lines)
let folded = regex.search_file(`(?i)É`, `data`, {count_matches: true})
print(folded.matches, folded.match_spans)
""", '2 4 false\n["1:6:5:éé", "1:11:10:é", "2:1:13:é", "2:3:15:🤖"]\n'
             '["éé", "é", "é", "🤖"]\n2 4\n')

    def test_many(self):
        (self.work / "data").write_text("é🤖" * 150 + "\n")
        self.verify(PREFIX + r"""let found = regex.search_file(`.`, `data`, {only_matching: true})
print(found.matches, found.match_spans, found.lines.len)
print(found.lines[found.lines.len - 1])
""", '1 300 300\n🤖\n')

    def test_invalid_files(self):
        for args in ["search_file(`[`, `missing`, {})", "search_files(`[`, [], {})",
                     "search_files(`good`, [], {patterns: [`good`, `[`]})"]:
            with self.subTest(call=args):
                self.verify(PREFIX + f"print(regex.{args}.error)\n",
                            "", "F010: invalid regular expression", 2)

    def test_limits(self):
        nested = "(" * 64 + "é" + ")" * 64
        source = (PREFIX + f"print(regex.is_match(`{nested}`, `é`))\n"
                  + "print(regex.is_match(`a\\{2047}`, `a`.repeat(2047)))\n"
                  + "print(regex.is_match(`a\\{2048}`, `a`.repeat(2048)))\n")
        self.verify(source, "true\ntrue\n", "F010: invalid regular expression", 4)
        self.verify(PREFIX + f"print(regex.is_match(`({nested})`, `é`))\n",
                    "", "F010: invalid regular expression", 2)


if __name__ == "__main__":
    unittest.main()
