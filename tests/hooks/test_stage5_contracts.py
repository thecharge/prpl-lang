"""Stage 5 regression and recovery checks for MIS1, T3-T5, T7.1, and C2-C6."""
import json
from pathlib import Path
import subprocess
import sys
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class FormatterSafety(engines.Engines):
    def test_unit_powers_and_dimensionless_numerators(self):
        science = engines.ROOT / "tests/language/examples/05_science.prpl"
        original = science.read_text()
        out = self.invoke(engines.CLI, "fmt", "--stdout", science).stdout
        self.assertIn("4.0<1/s^2>", out)
        self.assertIn("0.2<1/s>", out)
        self.assertEqual(out, original)
        copy = self.work / "science.prpl"
        copy.write_text(out)
        self.invoke(engines.CLI, "fmt", "--check", copy)
        self.invoke(engines.CLI, "check", "--level", "2", copy)

    def test_invalid_source_leaves_file_intact_and_recovers(self):
        path = self.work / "broken.prpl"
        broken = "let x = (\n"
        path.write_text(broken)
        self.invoke(engines.CLI, "fmt", path, status=3)
        self.assertEqual(path.read_text(), broken)
        path.write_text("let x=1+2\n")
        self.invoke(engines.CLI, "fmt", path)
        self.assertEqual(path.read_text(), "let x = 1 + 2\n")


class TypeChecks(engines.Engines):
    def test_returns_void_and_generics(self):
        for src, code in [
            ("fn f(): float { return `hi` }\n", "E005"),
            ("fn f(): int[] { return [`hi`] }\n", "E005"),
            ("enum A { X }\nenum B { Y }\nfn f(): A { return B.Y }\n", "E005"),
            ("fn f(): int? { return `hi` }\n", "E005"),
            ("fn f(): int { return }\n", "E005"),
            ("fn f() { return 1 }\n", "E005"),
            ("fn noop() {}\nlet x = noop()\n", "E005"),
            ("fn id<T>(x: T): T { return x }\nlet n: int = id(`42` as int)\n", "E006"),
        ]:
            with self.subTest(src=src):
                self.reject(src, code)
        self.verify("fn pick<T>(a: T, b: T): T { return a }\nprint(pick(1, 2))\n", "1\n")

    def test_declarations_enums_units_and_char(self):
        for src, code in [
            ("fn f(x: NoSuchType): int { return 1 }\n", "E002"),
            ("enum Mode { Fast }\nlet m = Mode.Slow\n", "E002"),
            ("enum Mode { Fast(int) }\nlet m = Mode.Slow(1)\n", "E002"),
            ("enum Mode { Fast(int) }\nlet m = Mode.Fast(1, 2)\n", "E005"),
            ("enum Mode { Fast }\nfn f(m: Mode): bool { return m is Mode.Slow }\n", "E002"),
            ("let r = { a: 1, a: 2 }\n", "E001"),
            ("type R = { a: int }\ntype R = { b: int }\n", "E014"),
            ("type Bad = int(10, 5)\n", "E005"),
            ("let x = 1.0<bogus_unit>\n", "E012"),
            ("let c: char = `ab`\n", "E005"),
        ]:
            with self.subTest(src=src):
                self.reject(src, code)

    def test_check_types_report(self):
        path = self.work / "typed.prpl"
        path.write_text("let xs: any[] = [1, true]\nlet n = 40 + 2\nprint(n)\n")
        out = self.invoke(engines.CLI, "check", "--types", "--json", path).stdout
        data = json.loads(out)
        self.assertGreater(data["checked"], 0)
        self.assertEqual(data["unresolved"], 0)
        self.assertIn("literal", data["by_kind"])


class CycleChecks(engines.Engines):
    def test_type_and_validator_cycles(self):
        for src, code in [
            ("type A = B\ntype B = A\nlet x = 1 as A\n", "E013"),
            ("type Node = { next: Node }\n", "E005"),
            ("type Node = { x: int?, next: Node }\n", "E005"),
            ("type Bad = int check(x => (x as Bad) != null, `bad`)\n", "E013"),
            ("fn h(v: int): bool { return v is Bad }\ntype Bad = int check(x => h(x), `bad`)\n", "E013"),
        ]:
            with self.subTest(src=src):
                self.reject(src, code)
        self.verify("type Node = { x: int, next: Node? }\nlet n: Node = { x: 1, next: null }\nprint(n.x)\n", "1\n")

    def test_native_recursion_depth_guard(self):
        for name, src in [
            ("self", "fn f(n: int): int { return 1 + f(n + 1) }\nprint(f(0))\n"),
            ("mutual", "fn a(n: int): int { return 1 + b(n + 1) }\nfn b(n: int): int { return 1 + a(n + 1) }\nprint(a(0))\n"),
            ("boxed", "fn f(s: text): text { return `a` + f(s) }\nprint(f(``))\n"),
            ("defer", "fn f(n: int): int { defer print(``)\n return f(n + 1) }\nprint(f(0))\n"),
        ]:
            with self.subTest(name=name):
                p = self.work / f"{name}.prpl"
                p.write_text(src)
                for flags in [("--vm",), (), ("--optimize",)]:
                    res = subprocess.run(
                        [engines.CLI, "run", "--level", "2", *flags, p],
                        env=self.env, capture_output=True, text=True, timeout=30,
                    )
                    self.assertEqual(res.returncode, 2, (name, flags, res.stderr))
                    self.assertIn("F008", res.stderr)

    def test_test_root_vs_production_cycles(self):
        root = self.work / "ws"
        (root / "a").mkdir(parents=True)
        (root / "b").mkdir(parents=True)
        (root / "pkg.toml").write_text('[workspace]\nmembers = ["a", "b"]\n')
        (root / "a" / "pkg.toml").write_text('[package]\nname = "a"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n[dependencies]\nb = { path = "../b" }\n')
        (root / "a" / "lib.prpl").write_text("export fn base(): int { return 40 }\n")
        (root / "a" / "a_test.prpl").write_text("use `b`\ntest `back` { assert(b.plus_two() == 42) }\n")
        (root / "b" / "pkg.toml").write_text('[package]\nname = "b"\nversion = "1.0.0"\nlevel = 2\nlicense = "MIT"\n[dependencies]\na = { path = "../a" }\n')
        (root / "b" / "lib.prpl").write_text("use `a`\nexport fn plus_two(): int { return a.base() + 2 }\n")
        for flags in [("--vm",), ()]:
            self.invoke(engines.CLI, "test", *flags, root / "a" / "a_test.prpl")
        (root / "a" / "lib.prpl").write_text("use `b`\nexport fn base(): int { return b.plus_two() }\n")
        err = self.invoke(engines.CLI, "check", root / "a" / "lib.prpl", status=3).stderr
        self.assertIn("E013", err)

    def test_result_text_bounds_narrowing_and_snapshots(self):
        t32 = """type Code = text(2, 4)
fn make(x: int): Code {
    defer print(`clean`)
    if x == 1 { return `ab` }
    return `toolong`
}
print(make(1))
print(make(2))
"""
        p = self.work / "t32.prpl"
        p.write_text(t32)
        for flags in [("--vm",), (), ("--optimize",)]:
            res = subprocess.run([engines.CLI, "run", "--level", "2", *flags, p],
                                 env=self.env, capture_output=True, text=True, timeout=30)
            self.assertEqual(res.returncode, 2, (flags, res.stderr))
            self.assertIn("F005", res.stderr)
            self.assertEqual(res.stdout.count("clean"), 2)
        for src in [
            "let mut xs: int[] = [1]\nxs = xs.push(`bad`)\n",
            "let xs: int[] = [1]\nlet ys = xs.concat([`bad`])\n",
            "let mut xs: int[] = [1]\nxs[0] = `bad`\n",
            "fn f(mut x: int?): int {\n    if x != null { x = null\n return x + 1 }\n    return 0\n}\n",
        ]:
            self.reject(src, "E005")
        self.reject("let a = b + 1\nlet b = 2\n", "E002")
        self.verify("fn f(x: int?): int { if null != x { return x + 1 }\n return 0 }\nprint(f(null), f(5))\n", "0 6\n")
        self.verify("let mut xs: any[] = [1]\nxs = xs.push(xs)\nprint(len(xs))\n", "2\n")

    def test_c7_cycle_edges_and_ranked_repairs(self):
        root = self.work / "c7"
        for name, dep in [("a", "b"), ("b", "c"), ("c", "a")]:
            d = root / name
            d.mkdir(parents=True)
            (d / "pkg.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "0.1.0"\nlevel = 2\nlicense = "MIT"\n'
                f'[dependencies]\n{dep} = {{ path = "../{dep}" }}\n'
            )
        (root / "a" / "main.prpl").write_text("use `b`\nprint(b.val())\n")
        (root / "b" / "lib.prpl").write_text("use `c`\nexport fn val(): int { return c.num() }\n")
        # c imports a, but never uses a -> unused import should be ranked #1
        (root / "c" / "lib.prpl").write_text("use `a`\nexport fn num(): int { return 7 }\n")
        res = subprocess.run(
            [engines.CLI, "check", "--json", root / "a" / "main.prpl"],
            env=self.env, capture_output=True, text=True, timeout=30,
        )
        self.assertEqual(res.returncode, 3, res.stdout + res.stderr)
        diags = json.loads(res.stdout)
        e013 = [d for d in diags if d["code"] == "E013"]
        self.assertTrue(e013, diags)
        msg = e013[0]["message"] + " " + e013[0]["why"] + " " + e013[0]["fix"]
        self.assertIn("a -> b -> c -> a", msg)
        self.assertIn("Remove unused import 'a'", msg)
        # Recovery after removing the unused import
        (root / "c" / "lib.prpl").write_text("export fn num(): int { return 7 }\n")
        self.invoke(engines.CLI, "check", root / "a" / "main.prpl")
        for flags in [("--vm",), ()]:
            out = self.invoke(engines.CLI, "run", *flags, root / "a" / "main.prpl").stdout
            self.assertEqual(out.strip(), "7")

    def test_c10_mutual_tail_calls_three_million(self):
        base = (
            "fn is_even(n: int): bool {\n"
            "  if n == 0 { return true }\n"
            "  return is_odd(n - 1)\n"
            "}\n"
            "fn is_odd(n: int): bool {\n"
            "  if n == 0 { return false }\n"
            "  return is_even(n - 1)\n"
            "}\n"
        )
        for flags, n in [(("--vm",), 100000), ((), 3000000), (("--optimize",), 3000000)]:
            with self.subTest(flags=flags, n=n):
                p = self.work / f"c10_{n}.prpl"
                p.write_text(base + f"print(is_even({n}), is_odd({n}))\n")
                out = self.invoke(engines.CLI, "run", "--level", "2", *flags, p).stdout
                self.assertEqual(out.strip(), "true false")


if __name__ == "__main__":
    unittest.main()
