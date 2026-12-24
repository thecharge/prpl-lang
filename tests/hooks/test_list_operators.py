"""Independent arithmetic, fault order, shape and spread expectations."""
import sys
import unittest
from pathlib import Path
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
                    code += "print([...left, ...right])\nprint(left)\nprint(right)\n"
                    self.verify(code, "".join(f"{row}\n" for row in outputs))

    def test_sanitized_storage(self):
        program = """let base: int[] = [1, 2, 3]
let rows = [[1], [2], [3]]
print((base ^ rows) % [2, 4, 5])
print([...base, ...(base + 1)])
print([`red`, `blue`] + [`!`])
print(base)
"""
        expected = "[[1, 2, 3], [1, 0, 4], [1, 0, 2]]\n[1, 2, 3, 2, 3, 4]\n[\"red!\", \"blue!\"]\n[1, 2, 3]\n"
        self.verify(program, expected)
        self.sanitize(program, expected)

    def test_axes(self):
        self.verify("""let x: int[] = [1, 2, 3]
print(x + [4])
print(10 - x)
print(x * 3)
print(24 / x)
print(17 % x)
print(2 ^ x)
print([1.5, 2.0] ^ [2, 3])
print([[2], [4]] ^ [1, 2, 3])
print([8, 11] % [[3], [4]])
print(`one` + `two`)
""", """[5, 6, 7]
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
        self.verify("""let empty: int[] = []
let width: int[0, 2] = []
let rows: int[2, 0] = [[], []]
print(empty + [1])
print(empty / 0)
print(1 % empty)
print(width ^ [2, 2])
print([2] ^ rows)
print([...empty, ...[1]])
""", "[]\n[]\n[]\n[]\n[[], []]\n[1]\n")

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
        for divisors, code in [("[0, -1]", "F004"), ("[-1, 0]", "F002")]:
            with self.subTest(divisors=divisors):
                self.verify(f"""let low = -9223372036854775807 - 1
let xs: int[] = [low, low]
let ys: int[] = {divisors}
print(xs / ys)
""", "", code + ":", 4)

    def test_expressions(self):
        self.verify("""let mut xs: int[] = []
for i in 1..4 { xs = xs.push(i) }
let before = xs
xs += [1]
xs *= 2
print(xs)
print(before)
print((for i in 1..4 { yield i * 2 }) + before)
print((for i in 1..4 { yield float(i) }) + [1.0])
""", "[4, 6, 8]\n[1, 2, 3]\n[3, 6, 9]\n[2.0, 3.0, 4.0]\n")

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
