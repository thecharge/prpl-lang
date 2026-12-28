"""Independent arithmetic, fault order, shape and spread expectations."""
import sys
import unittest
from pathlib import Path
from prpl_assets import asset_text
import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


def pair(kind, size, a, b):
    return f"let left: {kind}[{size}] = {a}\nlet right: {kind}[{size}] = {b}\n"


class Arithmetic(engines.Engines):
    def test_pairs(self):
        for kind in ["int", "float"]:
            a = [7, 9] if kind == "int" else [7.0, 9.0]
            b = [2, 3] if kind == "int" else [2.0, 3.0]
            expected = [[9, 12], [5, 6], [14, 27], [3, 3], [1, 0], [49, 729]]
            if kind == "float":
                expected = [list(map(float, xs)) for xs in expected]
                expected[3][0] = 3.5
            outputs = [*expected, a + b, a, b]
            for size in ["", "2"]:
                with self.subTest(kind=kind, size=size):
                    code = pair(kind, size, a, b)
                    code += "".join(f"print(left {op} right)\n" for op in "+-*/%^")
                    code += asset_text("hooks/test_list_operators/pairs_tail.prpl")
                    self.verify(code, "".join(f"{row}\n" for row in outputs))

    def test_sanitized_storage(self):
        program = asset_text("hooks/test_list_operators/sanitized_storage.prpl")
        expected = "[[1, 2, 3], [1, 0, 4], [1, 0, 2]]\n[1, 2, 3, 2, 3, 4]\n[\"red!\", \"blue!\"]\n[1, 2, 3]\n"
        self.verify(program, expected)
        self.sanitize(program, expected)

    def test_axes(self):
        self.verify(asset_text("hooks/test_list_operators/axes.prpl"), """[5, 6, 7]
[9, 8, 7]
[3, 6, 9]
[24, 12, 8]
[0, 1, 2]
[2, 4, 8]
[2.25, 8.0]
[[2, 4, 8], [4, 16, 64]]
[[2, 2], [0, 3]]
onetwo
""")

    def test_zero_axes(self):
        self.verify(asset_text("hooks/test_list_operators/zero_axes.prpl"), "[]\n[]\n[]\n[]\n[[], []]\n[1]\n")

    def test_checked_arithmetic(self):
        for op, a, b, fault in [
            ("+", 9223372036854775807, 1, "F002"),
            ("-", -9223372036854775807, 2, "F002"),
            ("*", 4611686018427387904, 2, "F002"),
            ("^", 2, 63, "F002"),
            ("^", 3, -1, "F002"),
            ("/", 4, 0, "F004"),
            ("%", 3, 0, "F004"),
            ("/", 3.0, 0.0, "F004"),
            ("%", 3.0, 0.0, "F004"),
        ]:
            with self.subTest(op=op, left=a, right=b):
                one = type(a)(1)
                code = pair("float" if isinstance(a, float) else "int", "", [one, a], [one, b])
                self.verify(code + f"print(`before`)\nprint(left {op} right)\nprint(`after`)\n",
                            "before\n", fault + ":", 4)

    def test_first_fault(self):
        template = asset_text("hooks/test_list_operators/first_fault_template.prpl")
        for divisors, code in [("[0, -1]", "F004"), ("[-1, 0]", "F002")]:
            with self.subTest(divisors=divisors):
                self.verify(template.replace("__DIVISORS__", divisors), "", code + ":", 4)

    def test_expressions(self):
        self.verify(asset_text("hooks/test_list_operators/expressions.prpl"),
                    "[4, 6, 8]\n[1, 2, 3]\n[3, 6, 9]\n[2.0, 3.0, 4.0]\n")

    def test_lengths(self):
        for op in "+-*/%^":
            with self.subTest(op=op):
                self.reject(f"print([2, 4] {op} [1, 2, 3])\n", "E005")
                code = pair("int", "", [2, 4], [1, 2, 3])
                self.verify(code + f"print(left {op} right)\n", "", "F009:", 3)
        self.reject("print([1, 2] + [1.0])\n", "E005")
        self.reject("print([true, false] * 2)\n", "E005")
        self.reject("print(1 / 2)\n", "E009")


if __name__ == "__main__":
    unittest.main()
