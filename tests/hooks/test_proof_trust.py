"""PRF1–PRF4. Distinguish evidence, a counterexample and an inconclusive proof."""
import re
import unittest
from trust import Paired

LOOP = """fn s(n: int): int {
    let mut count = 0
    for i in 0..n { count += 1 }
    return count
}
prove `count stays below 20` {
    let n: int(0, 100) = any()
    assert(s(n) < 20)
}
"""
IMPOSSIBLE = """prove `impossible` {
    let n: int(0, 100) = any()
    assume(n > 200)
    assert(false)
}
"""
EMPTY = """prove `empty` {
}
"""
UNSUPPORTED = """enum Color { Red, Blue }
fn count(n: int): int { return count(n) }
prove `text` {
    let t: text = any()
    assert(t.upper() == t)
}
prove `list` {
    let xs: int[] = any()
    assert(xs.sum() > 0)
}
prove `enum` {
    let c: Color = any()
    assert(c == Color.Red)
}
prove `recursive` {
    let n: int = any()
    assert(count(n) == n)
}
prove `variable` {
    let n: int = any()
    assert(div(6, n) == 1)
}
"""


class Proofs(Paired):
    def test_PRF4_no_fabricated_witness(self):
        for kind in ("text", "Color", "int[]", "int?", "decimal"):
            program = f"""enum Color {{ Red, Blue }}
prove `opaque` {{
    let a: {kind} = any()
    let b: {kind} = any()
    assert(a != b)
}}
"""
            expr = "a != b"
            if kind == "int?":
                (self.work / "probe.prpl").write_text(program)
                _, error = self.invoke(self.cli, "prove", "probe.prpl", status=3)
                self.assertIn("E005", error)
                expr = "a != null"
                program = program.replace("a != b", expr)
            out = self.proof(program, "--accept-bounded", status=1)
            self.assertIn("UNKNOWN opaque", out)
            self.assertIn(f"probe.prpl:5  assert({expr})", out)
            self.assertNotIn("Counterexample", out)
            self.assertNotIn("PROVED", out)

    def test_PRF2_declared_width_limits_the_witness(self):
        for kind, low, high in (("i8", -128, 127), ("u8", 0, 255), ("i16", -32768, 32767),
                                ("u16", 0, 65535), ("i32", -2147483648, 2147483647),
                                ("u32", 0, 4294967295)):
            source = f"""type Scalar = {kind}
prove `width` {{
    let a: Scalar = any()
    assert(a >= {low} && a <= {high})
}}
"""
            with self.subTest(kind=kind):
                self.assertIn("PROVED width", self.proof(source))
                wrong = source.replace(f"a >= {low}", f"a > {low}")
                self.assertIn(f"a = {low}.", self.proof(wrong, status=1))
                impossible = source.replace("assert(", f"assume(a > {high})\n    assert(")
                self.assertIn("UNREACHABLE width", self.proof(impossible, status=1))

    def proof(self, src, *options, status=0, released=False):
        (self.work / "probe.prpl").write_text(src)
        binary = self.previous if released else self.cli
        out, err = self.invoke(binary, "prove", "probe.prpl", *options, status=status)
        self.assertEqual(err, "")
        return out

    def test_PRF1_prove_only_completed_paths(self):
        self.assertIn("PROVED count stays below 20", self.proof(LOOP, released=True))
        for args, status in [((), 1), (("--accept-bounded",), 0)]:
            out = self.proof(LOOP, *args, status=status)
            self.assertIn("BOUNDED count stays below 20", out)
            self.assertIn("up to 8 rounds", out)
            self.assertNotIn("PROVED", out)
            self.assertNotIn("Counterexample", out)
        deeper = LOOP.replace("prove ", "@bound(30)\nprove ")
        out = self.proof(deeper, "--accept-bounded", status=1)
        self.assertIn("FAILED count stays below 20", out)
        witness = int(re.search(r"\bn = (\d+)", out).group(1))
        self.assertTrue(20 <= witness <= 30, out)
        (self.work / "actual.prpl").write_text(LOOP.split("prove")[0] + f"print(s({witness}))\n")
        stdout, stderr = self.invoke(self.cli, "run", "--vm", "actual.prpl")
        self.assertEqual((stdout, stderr), (f"{witness}\n", ""))

    def test_PRF1_no_failure_from_a_truncated_result(self):
        exact = LOOP.replace("s(n) < 20", "s(n) == n")
        self.assertIn("BOUNDED", self.proof(exact, status=1))
        for n in [0, 1, 8]:
            self.assertIn("PROVED", self.proof(exact.replace("100", str(n))))

    def test_PRF2_assumptions_need_a_witness(self):
        self.assertIn("PROVED impossible", self.proof(IMPOSSIBLE, released=True))
        out = self.proof(IMPOSSIBLE, "--accept-bounded", status=1)
        self.assertIn("UNREACHABLE impossible", out)
        self.assertIn("assumptions", out)
        self.assertNotIn("Counterexample", out)
        possible = IMPOSSIBLE.replace("n > 200", "n >= 100")
        self.assertIn("n = 100", self.proof(possible, status=1))
        self.assertIn("PROVED", self.proof(possible.replace("false", "n == 100")))

    def test_PRF3_nothing_to_prove(self):
        self.assertIn("PROVED empty: 1 obligation", self.proof(EMPTY, released=True))
        out = self.proof(EMPTY + "prove `ok` { assert(true) }\n", "--accept-bounded", status=1)
        self.assertIn("EMPTY empty", out)
        self.assertIn("nothing to prove", out)
        self.assertIn("PROVED ok: 1 obligation", out)
        self.assertNotIn("PROVED empty", out)
        self.assertIn("PROVED", self.proof(EMPTY.replace("{", "{\n    assert(true)")))

    def test_PRF4_unknown_names_expression_and_line(self):
        before = self.proof(UNSUPPORTED, status=1, released=True)
        self.assertEqual(before.count("FAILED "), 5)
        self.assertEqual(before.count("The solver cannot verify this expression."), 5)
        after = self.proof(UNSUPPORTED, "--accept-bounded", status=1)
        self.assertNotIn("FAILED", after)
        self.assertNotIn("Counterexample", after)
        for label, line in [("text", 5), ("list", 9), ("enum", 13), ("recursive", 2), ("variable", 21)]:
            self.assertIn(f"UNKNOWN {label}", after)
            self.assertIn(f"probe.prpl:{line}", after)
            self.assertIn(UNSUPPORTED.splitlines()[line - 1].strip(), after)
        self.assertIn("PROVED", self.proof("prove `ok` { assert(6 == 6) }\n"))
        self.assertIn("Counterexample", self.proof("prove `bad` { assert(6 != 6) }\n", status=1))


if __name__ == "__main__":
    unittest.main()
