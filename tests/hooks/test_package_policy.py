"""Package contracts checked against a private, disposable workspace."""
from pathlib import Path
import sys
import unittest

import test_engine_contracts as engines
from test_compiler_cycles import Packages

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Policy(Packages):
    def setUp(self):
        super().setUp()
        self.workspace = self.work
        self.work = self.workspace / "app"
        self.work.mkdir()
        self.source = self.work / "main.prpl"
        self.write("fixture", "sample")

    def package(self, name, grants="none", deps=()):
        body = self.manifest(name) + f'[capabilities]\nfs = "{grants}"\n'
        if deps:
            body += "[dependencies]\n"
        for alias, target, grant in deps:
            cap = '' if grant is None else f', capabilities = {{ fs = "{grant}" }}'
            body += f'{alias} = {{ path = "../{target}"{cap} }}\n'
        return self.write(f"../{name}/pkg.toml", body)

    def rejected(self, program, code, location):
        self.check_error(program, code, location)
        for action in (("run", "--vm"), ("run",), ("build", "-o", "denied"),
                       ("test", "--vm"), ("test",)):
            with self.subTest(action=action):
                run = self.invoke(engines.CLI, *action, "--level", "2", self.source, status=3)
                self.assertIn(code, run.stderr)
                self.assertIn(location[0], run.stderr)
                self.assertFalse(run.stdout)
                self.assertFalse((self.work / "denied").exists())


class Limits(Policy):
    def test_denials_precede_target_selection(self):
        self.package("store", "read")
        self.package("app", "read", [("data", "store", "none")])
        self.write("../store/lib.prpl", "export fn value(): bool { return is_ok(`fixture` |> read) }\n")
        denied = "use `data`\nprint(data.value())\n"
        invalid = "print([`1`, `x`].map(s => s as int).sum())\n"
        modes = [
            ("--profile", "embedded", "--arch", "cortex-m4"),
            ("--profile", "embedded", "--arch", "riscv32"),
            ("--target", "wasm32-unknown-unknown"),
            ("--target", "wasm32-wasip2"),
            ("--backend", "llvm"),
            ("--backend", "gpu"),
            ("--backend", "wasm-lite"),
            ("--emit-c", "--optimize"),
        ]
        for program, code in [(denied, "E015"), (invalid, "E005")]:
            self.source.write_text(program)
            for mode in modes:
                with self.subTest(mode=mode, code=code):
                    out = self.work / "denied"
                    result = self.invoke(engines.CLI, "build", "--level", "2", *mode,
                                         self.source, "-o", out, status=3)
                    self.assertIn(code, result.stderr)
                    self.assertEqual(result.stdout, "")
                    self.assertEqual(list(self.work.glob("denied*")), [])


    def test_intersection(self):
        program = "use `data` as files\nprint(files.value())\n"
        self.write("../store/lib.prpl", "export fn value(): bool {\n    return is_ok(read(`fixture`))\n}\n")
        for requested, allowed in [("read", "none"), ("none", "write")]:
            with self.subTest(requested=requested, allowed=allowed):
                self.package("store", requested)
                self.package("app", "write", [("data", "store", allowed)])
                self.rejected(program, "E015", ("store/lib.prpl", 2))
        for requested, allowed in [("write", "read"), ("read", "read"), ("read", "write")]:
            self.package("store", requested)
            self.package("app", "write", [("data", "store", allowed)])
            self.verify(program, "true\n")

    def test_diamond(self):
        self.package("leaf", "read")
        self.write("../leaf/src/lib.prpl", "export fn value(): bool { return is_ok(read(`fixture`)) }\n")
        for name in ("left", "right"):
            self.package(name, "read", [("leaf", "leaf", None)])
            self.write(f"../{name}/lib.prpl", "use `leaf/src` as data\nexport fn value(): bool { return data.value() }\n")
        for one, two in (("left", "right"), ("right", "left")):
            program = f"use `{one}` as a\nuse `{two}` as b\nprint(a.value())\nprint(b.value())\n"
            self.package("app", "read", [("left", "left", "none"), ("right", "right", "read")])
            self.check_error(program, "E015", ("leaf/src/lib.prpl", 1))
            self.package("app", "read", [("left", "left", "read"), ("right", "right", "read")])
            self.verify(program, "true\ntrue\n")

    def test_stages(self):
        for expr in ("read(`fixture`)", "`fixture` |> read", "`fixture` |> read()"):
            with self.subTest(expression=expr):
                program = f"fn ok(): bool {{\n    return is_ok({expr})\n}}\nprint(ok())\n"
                self.package("app")
                self.rejected(program, "E015", ("main.prpl", 2))
                self.package("app", "read")
                self.verify(program, "true\n")

    def test_missing_and_invalid(self):
        program = "print(42)\n"
        self.verify(program, "42\n")
        for case in ("fs = true", "fs = ["):
            self.write("pkg.toml", f"[capabilities]\n{case}\n")
            self.rejected(program, "E050", ("pkg.toml", 2))
        self.package("app", "read", [("data", "store", None)])
        self.write("../store/lib.prpl", "export fn value(): int { return 42 }\n")
        program = "use `data`\nprint(data.value())\n"
        for case in ("fs = false", "fs = ["):
            self.write("../store/pkg.toml", f"[capabilities]\n{case}\n")
            self.rejected(program, "E050", ("store/pkg.toml", 2))
        self.package("store")
        self.verify(program, "42\n")

    def test_bad_edge(self):
        self.package("store")
        self.write("../store/lib.prpl", "export fn value(): int { return 42 }\n")
        program = "use `store`\nprint(store.value())\n"
        self.write("pkg.toml", '[dependencies]\nstore = { path = "../store", capabilities = { fs = true } }\n')
        self.rejected(program, "E050", ("pkg.toml", 2))
        self.package("app", "none", [("store", "store", "none")])
        self.verify(program, "42\n")

    def test_unreadable(self):
        path = self.work / "pkg.toml"
        path.symlink_to("pending.toml")
        self.rejected("print(7)\n", "E050", ("pkg.toml", 1))
        self.write("pending.toml", self.manifest("app"))
        self.verify("print(7)\n", "7\n")


class Visibility(Policy):
    def test_qualified(self):
        self.package("app", deps=[("api", "store", None)])
        self.package("store")
        source = "fn value(): int { return 42 }\nexport fn public_value(): int { return value() }\n"
        self.write("../store/lib.prpl", source)
        head = "use `api` as data\n"
        for expr in ("print(data.value())", "print(`{data.value()}`)", "let f = data.value",
                     "let a = { x: data.value() }", "let x = true ? data.value() : 1"):
            with self.subTest(expr=expr):
                self.check_error(head + expr + "\n", "E002", ("main.prpl", 2))
        self.verify(head + "print(data.public_value())\n", "42\n")
        self.write("../store/lib.prpl", "export " + source)
        self.verify(head + "print(data.value())\n", "42\n")

    def test_transitive(self):
        self.package("app", deps=[("api", "api", None)])
        self.package("api", deps=[("other", "store", None)])
        self.package("store")
        self.write("../api/lib.prpl", "use `other` as dep\nexport fn value(): int {\n    return dep.number()\n}\n")
        private = "fn number(): int { return 42 }\n"
        self.write("../store/lib.prpl", private)
        program = "use `api`\nprint(api.value())\n"
        self.rejected(program, "E002", ("api/lib.prpl", 3))
        self.write("../store/lib.prpl", "export " + private)
        self.verify(program, "42\n")


class MoreInterfaces(Policy):
    def test_sibling_and_type(self):
        self.package("app", deps=[("api", "store", None)])
        self.package("store")
        shape = "type Number = int\n"
        self.write("../store/lib.prpl", shape)
        self.write("helper.prpl", "use `api` as data\nfn number(x: data.Number): int { return x }\n")
        program = "print(number(42))\n"
        self.rejected(program, "E002", ("helper.prpl", 2))
        self.write("../store/lib.prpl", "export " + shape)
        self.verify(program, "42\n")

    def test_shadow(self):
        self.package("app", deps=[("api", "store", None)])
        self.package("store")
        self.write("../store/lib.prpl", "let value = 2\nexport fn get(): int { return value }\n")
        program = """use `api` as data
fn total(data: { value: int }): int { return data.value }
print(total({ value: 40 }) + data.get())
"""
        self.verify(program, "42\n")

    def test_public_wrapper(self):
        self.package("app", deps=[("facade", "facade", None)])
        self.package("facade", deps=[("data", "data", None)])
        self.package("data")
        self.write("../data/lib.prpl", "type Cost = int\nexport fn fee(): int { return 7 }\n")
        self.write("../facade/types.prpl", "use `data` as m\nexport type Fee = m.Cost\n")
        self.write("../facade/lib.prpl", "use `data`\nexport fn price(): int { return data.fee() }\n")
        self.rejected("use `facade`\nprint(facade.price())\n", "E002", ("facade/types.prpl", 2))
        self.write("../data/lib.prpl", "export type Cost = int\nexport fn fee(): int { return 7 }\n")
        self.verify("use `facade`\nprint(facade.price())\n", "7\n")


class PublishedPolicy(Policy):
    def versioned(self, name, grants="none", deps=()):
        manifest = self.package(name, grants, deps)
        manifest.write_text(manifest.read_text().replace("level = 2", 'level = 2\nversion = "1.0.0"\nlicense = "MIT"'))

    def test_ceiling(self):
        program = "use `data`\nprint(data.value())\n"
        self.versioned("store", "write")
        self.versioned("app", "read", [("data", "store", None)])
        self.write("../store/lib.prpl", "export fn value(): bool {\n    return is_ok(write(`out`, `ok`))\n}\n")
        self.rejected(program, "E015", ("store/lib.prpl", 2))
        self.assertFalse((self.work / "out").exists())
        self.write("../store/lib.prpl", "export fn value(): bool {\n    return is_ok(read(`fixture`))\n}\n")
        self.verify(program, "true\n")

    def test_guide(self):
        guide = (engines.ROOT / "docs" / "PRPL-Syntax.md").read_text()
        example = guide.split("### Configure a package", 1)[1].split("```toml\n", 1)[1].split("```", 1)[0]
        self.write("pkg.toml", example)
        self.versioned("shared", "read")
        program = "use `shared`\nprint(shared.sample())\n"
        self.write("../shared/lib.prpl", "export fn sample(): bool { return is_ok(read(`fixture`)) }\n")
        self.verify(program, "true\n")
        self.assertIn('capabilities = { fs = "read" }', example)
        denied = example.replace('capabilities = { fs = "read" }', 'capabilities = { fs = "none" }')
        self.write("pkg.toml", denied)
        self.rejected(program, "E015", ("shared/lib.prpl", 1))
        self.write("pkg.toml", example)
        self.verify(program, "true\n")


class OperationLimits(Policy):
    def test_foreign_declaration(self):
        self.write("pkg.toml", '[package]\nname = "app"\nlevel = 3\n[capabilities]\nffi = true\n'
                   '[dependencies]\nstore = { path = "../store", capabilities = { ffi = false } }\n')
        self.write("../store/pkg.toml", '[package]\nname = "store"\nlevel = 3\n[capabilities]\nffi = true\n')
        self.write("../store/lib.prpl", "@allow_unsafe(`local adapter`)\nextern fn sample(n: int): int\n"
                   "export fn value(): int { return 7 }\n")
        self.source.write_text("use `store`\nprint(store.value())\n")
        args = ("check", "--level", "3", self.source)
        refused = self.invoke(engines.CLI, *args, status=3)
        self.assertIn("E015", refused.stderr)
        self.assertIn("ffi", refused.stderr)
        self.assertIn("store/lib.prpl", refused.stderr)
        manifest = self.work / "pkg.toml"
        manifest.write_text(manifest.read_text().replace("ffi = false", "ffi = true"))
        self.invoke(engines.CLI, *args)

    def test_network_module(self):
        self.write("../store/pkg.toml", self.manifest("store") + "[capabilities]\nnet = true\n")
        self.write("../store/lib.prpl", "use `std/http` as service\nexport fn value(): int { return 42 }\n")
        program = "use `store`\nprint(store.value())\n"
        for root, edge in [("false", "true"), ("true", "false"), ("true", "true")]:
            with self.subTest(root=root, edge=edge):
                self.write("pkg.toml", f"[capabilities]\nnet = {root}\n[dependencies]\n"
                           'store = { path = "../store", capabilities = { net = ' + edge + ' } }\n')
                if root == edge:
                    self.verify(program, "42\n")
                else:
                    self.rejected(program, "E015", ("store/lib.prpl", 1))


class EnumInterfaces(Policy):
    def test_ambiguous_choice(self):
        names = ("first", "second")
        for name in names:
            self.package(name)
            self.write(f"../{name}/lib.prpl", "export enum Mode { Idle }\n")
        self.package("app", deps=[(name, name, None) for name in names])
        prefix = "use `first`\nuse `second`\n"
        for choice in ("Mode.Idle", "first.Mode.Idle is Mode.Idle"):
            failures = self.check_error(prefix + f"print({choice})\n", "E014", ("main.prpl", 3))
            self.assertEqual(len(failures), 1)
            for name in names:
                self.assertIn(name, str(failures[0]))
        self.verify(prefix + "print(first.Mode.Idle == first.Mode.Idle)\n", "true\n")

    def test_scoped_module(self):
        self.package("app", deps=[("api", "store", None)])
        self.package("store")
        file = "../store/parts/items/lib.prpl"
        self.write(file, "fn price(): int { return 7 }\n")
        program = "use `api/parts/items` as parts\nprint(parts.price())\n"
        self.rejected(program, "E002", ("main.prpl", 2))
        self.write(file, "export fn price(): int { return 7 }\n")
        self.verify(program, "7\n")

    def test_choice(self):
        self.package("app", deps=[("api", "store", None)])
        self.package("store")
        body = """enum Phase { Idle, Full }
export fn phase(): Phase { return Phase.Idle }
export fn matches(p: Phase): bool { return p is Phase.Idle }
"""
        program = """use `api` as data
fn is_idle(p: Phase): bool { return p is Phase.Idle }
print(data.phase() is Phase.Idle)
print(is_idle(data.phase()))
print(data.matches(Phase.Idle))
print(data.matches(data.Phase.Full))
"""
        self.write("../store/lib.prpl", body)
        self.rejected("use `api`\nprint(api.Phase.Idle)\n", "E002", ("main.prpl", 2))
        self.write("../store/lib.prpl", "export " + body)
        self.verify(program, "true\ntrue\ntrue\nfalse\n")

    def test_local_choice(self):
        self.package("app", deps=[("api", "store", None)])
        self.package("store")
        self.write("../store/lib.prpl", "export enum Mode { Idle }\nexport fn ready(): Mode { return Mode.Idle }\n")
        self.verify("use `api`\nenum Mode { Idle }\nprint(Mode.Idle is Mode.Idle)\n"
                    "print(api.ready() is Mode.Idle)\n", "true\nfalse\n")


class PolicySources(Policy):
    def test_return_and_sink_in_different_siblings(self):
        self.package("app", "write")
        self.write("value.prpl", "fn value(): text {\n    return env(`SAMPLE`) or `x`\n}\n")
        self.write("save.prpl", "fn save(name: text) {\n    write(name.upper(), ``) or exit `failed`\n}\n")
        self.rejected("if false { save(value()) }\nprint(7)\n", "E016", ("save.prpl", 2))

    def test_dependency_static_policy_file(self):
        self.package("app", "none", [("store", "store", None)])
        self.package("store")
        self.write("../store/lib.prpl", "export fn value(): bool {\n"
                   "    for false { let password = `placeholder-value` }\n    return true\n}\n")
        self.rejected("use `store`\nprint(store.value())\n", "E035", ("store/lib.prpl", 2))


if __name__ == "__main__":
    unittest.main()
