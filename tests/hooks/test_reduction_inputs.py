"""Verify result handling at numeric reductions, including the dynamic runtime path."""
import json
import unittest

from instrumented import MEMORY_ENGINES, instrumented
from trust import Paired, ROOT


REDUCTIONS = ["xs.sum()", "sum(xs)", "mean(xs)"]
ENGINES = [("--vm",), (), ("--optimize",)]
ERROR = "F003: expected numbers with matching physical units in reduction"
SAMPLE = "[`1`, `x`].map(s => s as int)"


class Reductions(Paired):
    def write(self, source):
        (self.work / "main.prpl").write_text(source)

    def rejected(self, source):
        self.write(source)
        out, _ = self.invoke(self.cli, "check", "--level", "2", "--json", "main.prpl", status=3)
        errors = [d for d in json.loads(out) if d["code"] == "E005"]
        self.assertTrue(any("ValidationError" in d["message"] and d["line"] == len(source.splitlines())
                            for d in errors), out)

    def run_modes(self, source, expected, status=0, error=""):
        self.write(source)
        for engine in ENGINES:
            with self.subTest(engine=engine):
                out, err = self.invoke(self.cli, "run", "--level", "2", *engine, "main.prpl", status=status)
                self.assertEqual((out, err), (expected, error))

    def test_t1_1(self):
        source = f"print({SAMPLE}.sum())\n"
        self.write(source)
        self.invoke(self.previous, "check", "--level", "2", "main.prpl")
        self.rejected(source)
        for engine in ENGINES:
            out, err = self.invoke(self.cli, "run", "--level", "2", *engine, "main.prpl", status=3)
            self.assertEqual(out, "")
            self.assertIn("E005", err)
        self.run_modes("print([`1`, `x`].map(s => (s as int) or 0).sum())\n", "1\n")

    def test_checked_sources(self):
        cases = [
            f"let xs = {SAMPLE}",
            "let xs = map([`1`, `x`], s => s as int)",
            "let xs = [`1`].map(s => { return s as int })",
            "let xs = [`1`].map(s => { if s == `x` { return s as int }\n    return 3\n})",
            "let xs = [`1`].map(s => s == `x` ? (s as int) : 3)",
            "fn parse(s: text): int or ValidationError { return s as int }\nlet xs = [`1`].map(parse)",
            "let f = s => s as int\nlet xs = map([`1`], f)",
            "let xs = for s in [`1`, `x`] { yield s as int }",
            "let xs = for row in [[`1`]] { for s in row { yield s as int } }",
            f"let xs = {SAMPLE}.filter(x => true).reverse()",
            f"let xs = {SAMPLE}.map(x => x)",
            f"let xs = [...{SAMPLE}]",
        ]
        for source in cases:
            for operation in REDUCTIONS:
                with self.subTest(source=source, op=operation):
                    self.rejected(f"{source}\nprint({operation})\n")
        self.rejected(f"let xs = {SAMPLE}\nprint(xs |> sum)\n")

    def test_recovery(self):
        source = """let xs = map([`2`, `x`], s => (s as int) or 0)
print(xs.sum())
print(sum(xs))
print(mean(xs))
let ys = for s in [`1`, `4`] { yield (s as int) or 0 }
print(ys.sum())
print(sum([2, 4]))
print(mean([2.0, 4.0]))
"""
        self.run_modes(source, "2\n2\n1.0\n5\n6\n3.0\n")

    def test_dynamic_values(self):
        for items in ("item(1), item(`x`)", "item(1.0), item(false)", "item(null), item(2)",
                      "item(1), item(`x` as int)"):
            for op in REDUCTIONS:
                with self.subTest(items=items, op=op):
                    source = f"fn item(x: any): any {{ return x }}\nlet xs = [{items}]\nprint({op})\n"
                    self.run_modes(source, "", status=2, error=f"{ERROR} (line 3)\n")
        self.run_modes("let xs: any[] = [1, 2, 3]\nprint(xs.sum())\n", "6\n")

    def test_dynamic_targets(self):
        helpers = ROOT / "tests" / "hooks"
        fixture = (ROOT / "tests" / "wasm" / "reduction_fault.prpl").read_text()
        self.assertEqual(fixture.count("xs.sum()"), 1)
        expected = ("", f"{ERROR} (line 3)\n")
        for op in REDUCTIONS:
            self.write(fixture.replace("xs.sum()", op))
            build = ("build", "--level", "2", "main.prpl")
            with self.subTest(op=op, target="esp32c61 host ABI"):
                source, _ = self.invoke(self.cli, *build, "--mcu", "esp32c61", "--slab-bytes", "131072",
                                        "--emit-c")
                (self.work / "main.c").write_text(source)
                self.invoke("gcc", "-std=c11", "-ffreestanding", "-fno-builtin", "-Os", "-Wall",
                            "-Wextra", "-Werror", "-Wno-unused-function", "-c", "main.c", "-o", "main.o")
                self.invoke("gcc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I",
                            ROOT / "crates" / "prpl-backend-c11" / "c_src", helpers / "engine_embedded.c",
                            "main.o", "-o", "embedded")
                self.assertEqual(self.invoke("./embedded", status=2), expected)
            with self.subTest(op=op, target="browser"):
                self.invoke(self.cli, *build, "--target", "wasm32-unknown-unknown", "-o", "browser.wasm")
                self.assertEqual(self.invoke("node", helpers / "engine_wasm.mjs", "browser.wasm",
                                             status=2), expected)
            with self.subTest(op=op, target="llvm"):
                self.invoke(self.cli, *build, "--backend", "llvm", "-o", "llvm")
                self.assertEqual(self.invoke("./llvm", status=2), expected)

    def test_native_instrumentation(self):
        for op in REDUCTIONS:
            with self.subTest(op=op):
                self.write("fn item(x: any): any { return x }\nlet xs = [item(1), item(`x` as int)]\n"
                           f"print({op})\n")
                for engine in MEMORY_ENGINES:
                    with self.subTest(engine=engine):
                        result = instrumented(self.cli, self.work / "main.prpl", self.env, engine)
                        self.assertEqual((result.returncode, result.stdout, result.stderr),
                                         (2, "", f"{ERROR} (line 3)\n"))


if __name__ == "__main__":
    unittest.main()
