"""Import graphs and recursive declarations exercised through real PRPL programs."""
import json
from pathlib import Path
import sys
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Packages(engines.Engines):
    def write(self, name, body):
        path = self.work / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body)
        return path

    def manifest(self, name, deps=None):
        body = f'[package]\nname = "{name}"\nlevel = 2\n'
        if deps:
            body += "[dependencies]\n" + "".join(
                f'{key} = {{ path = "{path}" }}\n' for key, path in deps.items())
        return body

    def check_error(self, program, code, location):
        self.source.write_text(program)
        result = self.invoke(engines.CLI, "check", "--level", "2", "--json",
                             self.source, status=3)
        errors = [d for d in json.loads(result.stdout) if d["code"] == code]
        self.assertTrue(errors, result.stdout)
        self.assertTrue(any(d["file"].endswith(location[0]) and d["line"] == location[1]
                            for d in errors), errors)
        return errors


class FunctionOrder(Packages):
    def test_scalars(self):
        first = "fn first(n: int): int { return second(n) }\n"
        second = """fn second(n: int): int {
    if n < 0 { return 0 }
    return n + 1
}
"""
        for code in (first + second, second + first):
            self.verify(code + "print(first(41), first(-1))\n", "42 0\n")

    def test_mutual(self):
        source = """fn even(n: int): bool {
    if n == 0 { return true }
    return odd(n - 1)
}
fn odd(n: int): bool {
    if n == 0 { return false }
    return even(n - 1)
}
print(even(10), odd(11), odd(0))
"""
        self.verify(source, "true true false\n")
        self.source.write_text(source)
        self.invoke(engines.CLI, "build", "--level", "2", "--emit-c", self.source, "-o", "unit.c")
        code = (self.work / "unit.c").read_text()
        body = code.index("static bool prpl_fn_even(int64_t prpl_v_n) {")
        for name in ("even", "odd"):
            decl = f"static bool prpl_fn_{name}(int64_t prpl_v_n);"
            self.assertLess(code.index(decl), body)

    def test_alias_and_import(self):
        self.write("pkg.toml", self.manifest("shop"))
        self.write("pricing/prices.prpl", """type Cost = int
export fn adjusted(x: Cost): Cost { return plus(x) }
fn plus(x: Cost): Cost { return x + 1 }
""")
        self.verify("use `shop/pricing` as p\nprint(p.adjusted(41))\n", "42\n")


class Imports(Packages):
    def test_unknown_import(self):
        missing = "\nuse `absent`\n"
        for main in ("print(42)", "print(absent.answer())"):
            self.check_error(missing + main, "E002", ("main.prpl", 2))
        self.write("pkg.toml", self.manifest("app"))
        self.check_error(missing + "print(42)", "E002", ("main.prpl", 2))
        self.write("pkg.toml", self.manifest("app", {"absent": "lib"}))
        self.check_error(missing + "print(42)", "E002", ("main.prpl", 2))
        self.write("lib/pkg.toml", self.manifest("library"))
        self.write("lib/lib.prpl", "export fn answer(): int { return 42 }\n")
        self.verify(missing + "print(absent.answer())", "42\n")

    def test_nested_import(self):
        self.write("pkg.toml", self.manifest("shop"))
        self.write("orders/lib.prpl", """use `shop/customers` as people
export fn run(): int { return people.number() + 1 }
""")
        program = "use `shop/orders` as order\nprint(order.run())\n"
        self.check_error(program, "E002", ("orders/lib.prpl", 1))
        self.write("customers/lib.prpl", "export fn number(): int { return 41 }\n")
        self.verify(program, "42\n")

    def test_sibling_missing(self):
        self.write("pkg.toml", self.manifest("shop"))
        self.write("sibling.prpl", "\n\nuse `absent`\n")
        self.check_error("print(42)\n", "E002", ("sibling.prpl", 3))

    def test_transitive_missing(self):
        self.write("pkg.toml", self.manifest("app", {"db": "libs/data"}))
        self.write("libs/data/pkg.toml", self.manifest("storage"))
        self.write("libs/data/lib.prpl", "\nuse `nope`\nexport fn load(): int { return 42 }\n")
        self.check_error("use `db`\nprint(db.load())\n", "E002", ("libs/data/lib.prpl", 2))


class Locations(Packages):
    def test_siblings(self):
        self.write("pkg.toml", self.manifest("shop"))
        a = self.write("a.prpl", "\n\n\nfn earlier(): int {\n    return `wrong`\n}\n")
        b = self.write("b.prpl", "\n\n\nfn later(): int {\n    return `wrong`\n}\n")
        diagnostics = self.check_error("print(later())", "E005", ("b.prpl", 5))
        self.assertEqual({(d["file"], d["line"]) for d in diagnostics},
                         {(str(a), 5), (str(b), 5)})
        a.write_text("fn earlier(): int { return 1 }\n")
        b.write_text("fn later(): int { return earlier() + 41 }\n")
        self.verify("print(later())", "42\n")

    def test_dependency(self):
        self.write("pkg.toml", self.manifest("app", {"one": "libs/a"}))
        self.write("libs/a/pkg.toml", self.manifest("orders", {"two": "../b"}))
        self.write("libs/a/lib.prpl", """use `two` as helper
export fn answer(): int { return helper.price() }
""")
        self.write("libs/b/pkg.toml", self.manifest("prices"))
        source = "\n\n\nexport fn price(): int {\n    return nosuch(1)\n}\n"
        b = self.write("libs/b/b.prpl", source)
        program = "use `one` as orders\nprint(orders.answer())\n"
        errors = self.check_error(program, "E002", ("b/b.prpl", 5))
        self.assertTrue(all(Path(d["file"]).samefile(b) for d in errors))
        messages = self.invoke(engines.CLI, "check", "--level", "2", self.source, status=3)
        self.assertIn("b/b.prpl: E002", messages.stderr)
        self.assertNotIn("main.prpl: E002", messages.stderr)
        b.write_text(source.replace("nosuch(1)", "42"))
        self.verify(program, "42\n")
        self.check_error(program + "print(nosuch(2))", "E002", ("main.prpl", 3))


if __name__ == "__main__":
    unittest.main()
