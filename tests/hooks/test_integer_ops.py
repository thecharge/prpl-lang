"""Check both PRPL engines against Python's unbounded integer arithmetic."""
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

import integer_words_oracle
from prpl_assets import asset_text
import test_engine_contracts as engines

POINTER = struct.calcsize("P") * 8
SIZES = [(str(n), n) for n in (8, 16, 32, 64, 128, 256)] + [("size", POINTER)]

MASK = (1 << 64) - 1
BITS = asset_text("hooks/test_integer_ops/bits_catalog.prpl")
CATALOG = """1 7 6 -6
2 1 -9223372036854775808 -9223372036854775808
64 63 3
0 true -1 true
-9223372036854775808 9223372036854775807 1
64 64 -8 17
1 2
"""


def signed(n):
    pattern = n & MASK
    return pattern if pattern < 1 << 63 else pattern - (1 << 64)


def patterns():
    for value in (0, 1, -1, -8, -(1 << 63), (1 << 63) - 1, -0x123456789ABC):
        for count in (0, 1, 31, 32, 62, 63):
            yield f"{value} << {count}", signed(value << count)
            yield f"{value} >> {count}", value >> count
            yield f"{value} >>> {count}", signed((value & MASK) >> count)
        yield f"~{value}", ~value
        yield f"{value} & -11", value & -11
        yield f"{value} | 5", value | 5
        yield f"{value} xor -3", value ^ -3


class IntegerOperations(unittest.TestCase):
    def invoke(self, src, *args, status=0):
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "main.prpl"
            path.write_text(src + "\n")
            p = subprocess.run([self.cli, *args, "--level", "2", path], cwd=work, text=True,
                               timeout=75, capture_output=True)
            self.assertEqual(p.returncode, status, p.stderr[:1500])
            return p

    def compare(self, src, expected):
        for flags in [("--vm",), (), ("--optimize",)]:
            with self.subTest(engine=flags):
                p = self.invoke(src, "run", *flags)
                self.assertEqual(p.stdout, expected)
                self.assertEqual(p.stderr, "")

    def test_limb_arithmetic(self):
        self.assertGreater(integer_words_oracle.check(self), 10000)

    def test_explicit_widths(self):
        source, expected = [], []
        for suffix, width in SIZES:
            mask = (1 << width) - 1
            for prefix in ("i", "u"):
                name = prefix + suffix
                variable = "v" + name
                initial = -1 if prefix == "i" else min(mask, (1 << 63) - 1)
                source.append(f"let {variable}: {name} = {initial}")
                for shift in (0, 1, width - 1):
                    for op, value in (("<<", initial << shift), (">>", initial >> shift),
                                      (">>>", (initial & mask) >> shift)):
                        bits = value & mask
                        if prefix == "i" and bits >= 1 << (width - 1):
                            bits -= 1 << width
                        source.append(f"print({variable} {op} {shift})")
                        expected.append(str(bits))
        self.compare("\n".join(source), "\n".join(expected) + "\n")

    def test_lexical_width(self):
        self.compare(asset_text("hooks/test_integer_ops/lexical_width.prpl"), "-128 -1 127 -1 0 254 31 127 0 254 252\n1\n-2147483648\n254\n65280\n252\n")

    def test_projected_widths(self):
        source = asset_text("hooks/test_integer_ops/projected_widths.prpl")
        self.compare(source, "254 254 1 254 1\n254 254\n")
        for index, (expr, width) in enumerate([("byte()", 8), ("packet.flags", 8),
                                               ("bytes[0]", 8), ("row[0]", 16)]):
            for flags in [("--vm",), (), ("--optimize",)]:
                with self.subTest(case=index, engine=flags):
                    run = self.invoke(source + f"print({expr} << {width})", "run", *flags, status=2)
                    self.assertIn(f"F002: shift count must be between 0 and {width-1}", run.stderr)

    def test_declared_count_errors(self):
        for suffix, width in SIZES:
            for prefix in ("i", "u"):
                for op in ("<<", ">>", ">>>"):
                    source = f"fn shift(x: {prefix}{suffix}, n: int): int {{\n    return x {op} n\n}}\n"
                    for count in (-1, width, (1 << 32) + 1):
                        for flags in [("--vm",), (), ("--optimize",)]:
                            with self.subTest(width=width, prefix=prefix, op=op, count=count, flags=flags):
                                run = self.invoke(source + f"print(shift(1, {count}))", "run", *flags, status=2)
                                self.assertEqual(run.stdout, "")
                                self.assertIn(f"F002: shift count must be between 0 and {width-1} (line 2)", run.stderr)
                    self.compare(source + "print(shift(1, 0))", "1\n")

    def test_large_patterns(self):
        for width in (64, 128, 256):
            top = 1 << (width - 1)
            mask = top * 2 - 1
            for prefix in ("i", "u"):
                kind = f"{prefix}{width}"
                source = [f"let one: {kind} = 1", f"let high = one << {width - 1}",
                          "let pattern = high | 13"]
                expected = []
                first = 13 - top if prefix == "i" else top + 13

                def check(expr, result):
                    value = result & mask
                    if prefix == "i" and value >= top:
                        value -= top * 2
                    source.append("print(" + expr + ")")
                    expected.append(str(value))

                check("high", top)
                check("pattern", first)
                check("~pattern", ~first)
                check("high xor pattern", 13)
                check("pattern & high", top)
                check("pattern | 2", first | 2)
                for distance in (0, 1, 31, 32, 63, 64, 65, 127, 128, 129, 191, 192, 255):
                    if distance >= width:
                        continue
                    check(f"pattern << {distance}", first << distance)
                    check(f"pattern >> {distance}", first >> distance)
                    check(f"pattern >>> {distance}", (first & mask) >> distance)
                with self.subTest(kind=kind):
                    self.compare("\n".join(source), "\n".join(expected) + "\n")

    def test_wide_origins(self):
        template = asset_text("hooks/test_integer_ops/wide_origins.prpl")
        for width in (64, 128, 256):
            with self.subTest(width=width):
                source = template.replace("__WIDTH__", str(width)).replace("__SHIFT__", str(width - 1))
                top = 1 << (width - 1)
                self.compare(source, f"{top} {top-1}\n{top} 1\n{top} {top}\n{top} 0\n1 true\n")

    def test_patterns(self):
        cases = list(patterns())
        self.compare("\n".join(f"print({expr})" for expr, _ in cases),
                     "".join(f"{n}\n" for _, n in cases))

    def test_precedence(self):
        self.compare(
            asset_text("hooks/test_integer_ops/precedence.prpl"),
            "1\n7\n6\n-1\n8\n-2\n1\n8\n512\n8\n3\n-9223372036854775808\n-1\n-1\ntrue\ntrue\n-9\n4\n1\n",
        )

    def test_catalog(self):
        self.compare(BITS, CATALOG)

    def test_operand_errors(self):
        for expr in ["~false", "5 & 3 == 1", "3 | true", "false xor 1", "3 << true", "2.5 >> 1", "1 >>> false"]:
            with self.subTest(expr=expr):
                check = self.invoke(f"print({expr})", "check", status=3)
                self.assertIn("E005", check.stderr)

    def test_count_errors_and_recovery(self):
        for op in ["<<", ">>", ">>>"]:
            src = f"fn shift(n: int): int {{ return -1 {op} n }}\n"
            for bad in [-1, 64, 1 << 32]:
                for flags in [("--vm",), (), ("--optimize",)]:
                    with self.subTest(op=op, bad=bad, flags=flags):
                        run = self.invoke(src + f"print(shift({bad}))", "run", *flags, status=2)
                        self.assertEqual(run.stdout, "")
                        self.assertIn("F002: shift count must be between 0 and 63", run.stderr)
            self.compare(src + "print(shift(0))", "-1\n")


class TargetWidths(engines.Engines):
    def test_integer_conversions(self):
        src = asset_text("hooks/test_integer_ops/integer_conversions.prpl")
        output = "1 18446744073709551615\n5 6 7\n255 3\n"
        self.verify(src, output)
        self.providers(src, output)
        self.sanitize(src, output)

    def test_narrowing_cannot_wrap(self):
        prefix = "fn value(n: int): int { return n }\n"
        cases = [(prefix + "let x: u64 = value(-1)", 2),
                 (prefix + "let x: u128 = value(-1)", 2),
                 ("let x: u64 = -9223372036854775808", 1),
                 ("let y: i128 = 1\nlet z = (y << 96) + 1\nlet x: u64 = z", 3)]
        for statement, line in cases:
            src = statement + "\nprint(x)\n"
            fault = f"F005: int out of range (line {line})\n"
            with self.subTest(statement=statement):
                self.verify(src, "", fault)
                self.providers(src, "", fault)
                self.sanitize(src, "", error=fault)

    def test_wide_json(self):
        src = asset_text("hooks/test_integer_ops/wide_json.prpl")
        self.verify(src, '{"xs":[' + str(1 << 255) + ',0],"label":"test"}\n')

    def test_pointer_size(self):
        src = asset_text("hooks/test_integer_ops/pointer_size.prpl")

        def row(n):
            return f"{(1 << n) - 2} {(1 << (n - 1)) - 1} 2147483648\n"

        fault = "F002: shift count must be between 0 and 31 (line 4)\n"
        native = (row(POINTER) + "4294967296\n", "") if POINTER == 64 else (row(32), fault)
        self.verify(src, *native)
        self.providers(src, *native, browser_result=(row(32), fault))
        self.sanitize(src, native[0], error=native[1])

    def test_word_shift(self):
        src = asset_text("hooks/test_integer_ops/word_shift.prpl")
        result = f"{1 << 63} {(1 << 255) + 1}\n{-(1 << 255)} -1 1\n"
        self.verify(src, result)
        self.providers(src, result)
        self.sanitize(src, result)

    def test_wrong_distance(self):
        for kind, width in (("i128", 128), ("u256", 256)):
            for count in ("-1", str(width), "one << 100"):
                src = f"let one: {kind} = 1\nlet distance = {count}\nprint(one >> distance)\n"
                error = f"F002: shift count must be between 0 and {width-1} (line 3)\n"
                with self.subTest(kind=kind, count=count):
                    self.verify(src, "", error)
                    self.providers(src, "", error)


if __name__ == "__main__":
    engines.CLI = IntegerOperations.cli = Path(sys.argv.pop(1)).resolve()
    unittest.main()
