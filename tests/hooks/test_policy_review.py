"""Replay private package and data handling reports with disposable inputs."""
import json
import unittest
from trust import Paired


class Checks(Paired):
    def write(self, name, text):
        path = self.work / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def rejected(self, source, code, file, line):
        self.write("main.prpl", source)
        args = ("check", "--level", "2", "--json", "main.prpl")
        old, _ = self.invoke(self.previous, *args)
        self.assertFalse(any(d.get("code", "").startswith("E") for d in json.loads(old)), old)
        new, _ = self.invoke(self.cli, *args, status=3)
        self.assertTrue(any(d["code"] == code and d["file"].endswith(file) and d["line"] == line
                            for d in json.loads(new)), new)

    def repaired(self, expected, source=None):
        if source is not None:
            self.write("main.prpl", source)
        self.invoke(self.cli, "check", "--level", "2", "main.prpl")
        for flags in [("--vm",), (), ("--optimize",)]:
            with self.subTest(flags=flags):
                out, err = self.invoke(self.cli, "run", "--level", "2", *flags, "main.prpl")
                self.assertEqual((out, err), (expected+"\n", ""))


class Permissions(Checks):
    def setUp(self):
        super().setUp()
        self.work = self.work / "app"
        self.work.mkdir()
        self.write("fixture", "sample")

    def dependency(self, limit, body):
        self.write("pkg.toml", '[package]\nname = "app"\nlevel = 2\n[capabilities]\nfs = "read"\n'
                   '[dependencies]\nstore = { path = "../store", capabilities = { fs = "' +
                   limit + '" } }\n')
        self.write("../store/pkg.toml", '[package]\nname = "store"\nlevel = 2\n[capabilities]\nfs = "read"\n')
        self.write("../store/lib.prpl", body)

    def test_sec1(self):
        body = "export fn value(): bool {\n    return is_ok(read(`fixture`))\n}\n"
        self.dependency("none", body)
        self.rejected("use `store`\nprint(store.value())\n", "E015", "store/lib.prpl", 2)
        self.dependency("read", body)
        self.repaired("true")

    def test_sec2(self):
        self.write("pkg.toml", '[capabilities]\nfs = "none"\n')
        self.rejected("let value = `fixture` |> read\nprint(is_ok(value))\n", "E015", "main.prpl", 1)
        self.write("pkg.toml", '[capabilities]\nfs = "read"\n')
        self.repaired("true")

    def test_sec3(self):
        for bad in ["true", "["]:
            with self.subTest(bad=bad):
                self.write("pkg.toml", f'[capabilities]\nfs = {bad}\n')
                self.rejected("print(is_ok(read(`fixture`)))\n", "E050", "pkg.toml", 2)
                self.write("pkg.toml", '[capabilities]\nfs = "read"\n')
                self.repaired("true")

    def test_sec4(self):
        body = "fn value(): int { return 12 }\n"
        self.dependency("none", body)
        source = "use `store`\nprint(store.value())\n"
        self.write("main.prpl", source)
        # This form already produced E002 on the pinned Linux release.
        for cli in (self.previous, self.cli):
            out, _ = self.invoke(cli, "check", "--level", "2", "--json", "main.prpl", status=3)
            self.assertTrue(any(d["code"] == "E002" and d["line"] == 2 for d in json.loads(out)), out)
        self.dependency("none", "export " + body)
        self.repaired("12")

    def test_sec4_imported_interface(self):
        body = "fn value(): int { return 12 }\n"
        self.dependency("none", body)
        self.write("../api/pkg.toml", '[package]\nname = "api"\nlevel = 2\n[dependencies]\n'
                   'store = { path = "../store" }\n')
        self.write("../api/lib.prpl", "use `store`\nexport fn public_value(): int {\n"
                   "    return store.value()\n}\n")
        self.write("pkg.toml", '[package]\nname = "app"\nlevel = 2\n[dependencies]\n'
                   'api = { path = "../api" }\n')
        self.rejected("use `api`\nprint(api.public_value())\n", "E002", "api/lib.prpl", 3)
        self.write("../store/lib.prpl", "export " + body)
        self.repaired("12")


class DataFlow(Checks):
    def test_sec5(self):
        head = "use `std/db`\nlet q = env(`SAMPLE`) or `x`\n"
        for lines, expr in [("", "q.upper()"), ("let mut s = ``\nfor i in 0..3 {\n    s += q\n    s += `!`\n}\n", "s")]:
            with self.subTest(expr=expr):
                source = head + lines + f"let _ = db.query(`fixture`, {expr}) or exit `failed`\n"
                self.rejected(source, "E016", "main.prpl", source.count("\n"))
                repair = head + lines + "if false {\n" + (
                    f"    let _ = db.query_with(`fixture`, `select $1`, [{expr}]) or exit `failed`\n"
                    "}\nprint(7)\n")
                self.repaired("7", repair)


class Validation(Checks):
    def test_b1(self):
        from test_nested_validation import source_for_cast
        cases = [
            ("int(0,9)[]", [3, 10], [0, 9], "[1]"),
            ("int(1,5)?", 6, 5, ""),
            ("{ a: { b: int(1,5) } }", {"a": {"b": 0}}, {"a": {"b": 1}}, "a.b"),
            ("{ a: text(1,3)[] }", {"a": ["long"]}, {"a": ["one"]}, "a[0]"),
        ]
        for target, bad, good, path in cases:
            with self.subTest(target=target):
                self.write("main.prpl", source_for_cast(target, bad, good))
                self.assertEqual(self.invoke(self.previous, "run", "--level", "2", "main.prpl"),
                                 ("accepted\nok\n", ""))
                self.repaired(path + "\nok")

    def test_b12(self):
        self.write("pkg.toml", '[package]\nname = "demo"\n[capabilities]\nfs_read = ["./data"]\n')
        self.rejected("print(7)\n", "E050", "pkg.toml", 4)
        self.write("pkg.toml", '[package]\nname = "demo"\n[capabilities]\nfs = "read"\n')
        self.write("fixture", "data")
        self.repaired("true", "print(is_ok(read(`fixture`)))\n")


if __name__ == "__main__":
    unittest.main()
