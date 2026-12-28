"""Run checked programs through the VM and actual native executables."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from cleanup_cases import CASES, expected_error
from collection_cases import SETS, UPDATES
from prpl_assets import asset_text

ROOT = Path(__file__).resolve().parents[2]
CLI = Path(sys.argv.pop(1)).resolve() if __name__ == "__main__" else None
ENGINES = [("--vm",), (), ("--optimize",)]


class Engines(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.work = Path(work.name)
        self.env = dict(os.environ, PRPL_NO_CACHE="1", PRPL_OTEL_MODE="off")
        self.source = self.work / "main.prpl"

    def invoke(self, *args, status=0):
        proc = subprocess.run(args, cwd=self.work, env=self.env, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, text=True, timeout=90)
        self.assertEqual(proc.returncode, status, (args, proc.stdout, proc.stderr))
        return proc

    def build(self, *flags):
        proc = self.invoke(CLI, "build", "--level", "2", *flags, self.source, "-o", self.work / "app")
        self.assertEqual(proc.stderr, "")

    def verify(self, program, output, error=None, line=None):
        self.source.write_text(program)
        for engine in ENGINES:
            with self.subTest(engine=engine, program=program):
                if "--vm" in engine:
                    cmd = [CLI, "run", "--level", "2", *engine, self.source]
                else:
                    self.build(*engine)
                    cmd = [self.work / "app"]
                run = self.invoke(*cmd, status=2 if error else 0)
                self.assertEqual(run.stdout, output)
                if error:
                    self.assertIn(error, run.stderr)
                    self.assertNotIn("line 0", run.stderr)
                    if line is not None:
                        self.assertTrue(run.stderr.endswith(f"(line {line})\n"), run.stderr)
                else:
                    self.assertEqual(run.stderr, "")

    def providers(self, program, output, error="", *, slab=131072, unavailable_on_mcu=None,
                  browser_result=None):
        """Check the freestanding ABI on the host, a browser module in V8 and LLVM."""
        self.source.write_text(program)
        build = (CLI, "build", "--level", "2", self.source)
        helpers = ROOT / "tests" / "hooks"

        def expect(*cmd, result=(output, error)):
            run = self.invoke(*cmd, status=2 if result[1] else 0)
            self.assertEqual((run.stdout, run.stderr), result)

        with self.subTest(target="esp32c61 host ABI"):
            if unavailable_on_mcu:
                diagnostic = self.invoke(*build, "--mcu", "esp32c61", "--emit-c", status=3).stderr
                self.assertIn(f"E015: module '{unavailable_on_mcu}' is not supported on Embedded target", diagnostic)
            else:
                source = self.invoke(*build, "--mcu", "esp32c61", "--slab-bytes", str(slab), "--emit-c")
                (self.work / "main.c").write_text(source.stdout)
                self.invoke("gcc", "-std=c11", "-ffreestanding", "-fno-builtin", "-Os", "-Wall",
                            "-Wextra", "-Werror", "-Wno-unused-function", "-c", "main.c", "-o", "main.o")
                self.invoke("gcc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I",
                            ROOT / "crates" / "prpl-backend-c11" / "c_src", helpers / "engine_embedded.c",
                            "main.o", "-o", "embedded")
                expect("./embedded")
        with self.subTest(target="browser"):
            self.invoke(*build, "--target", "wasm32-unknown-unknown", "-o", "browser.wasm")
            expect("node", helpers / "engine_wasm.mjs", "browser.wasm",
                   result=browser_result if browser_result is not None else (output, error))
        with self.subTest(target="llvm"):
            self.invoke(*build, "--backend", "llvm", "-o", "llvm")
            expect("./llvm")

    def reject(self, program, diagnostic):
        self.source.write_text(program)
        err = self.invoke(CLI, "check", "--level", "2", self.source, status=3).stderr
        self.assertIn(diagnostic, err)

    def sanitize(self, program, output, *, ordered=False, error=""):
        self.source.write_text(program)
        self.invoke(CLI, "build", "--level", "2", "--emit-c", self.source, "-o", "main.c")
        runner = ROOT / "scripts/run_c11_sanitizer.sh"
        result = self.invoke("bash", runner, "address,undefined", self.work / "instrumented",
                             "-fno-pie", "-no-pie", "-Wno-unused-function", "main.c", status=2 if error else 0)
        self.assertEqual(result.stdout, output)
        if ordered:
            self.assertRegex(result.stderr, (
                r"\Amain.c: In function .*main.*:\nmain.c:\d+:\d+: note: .*#pragma message: "
                r"PRPL cap uses ordered execution because independent scalar results could not be proven.*\n"
                r"\s*\d+ \| #pragma message\(PRPL_MSG_CAP_ORDERED\)\n\s*\|\s*\^~+\n\Z"))
        else:
            self.assertEqual(result.stderr, error)


class Collections(Engines):
    def test_set_values(self):
        for case, (program, output) in SETS.items():
            with self.subTest(case=case):
                self.verify(program, output)

    def test_set_lifetimes(self):
        for case in SETS:
            with self.subTest(case=case):
                self.sanitize(*SETS[case], ordered=case == "setcap")

    def test_update_values(self):
        for case, (program, output) in UPDATES.items():
            with self.subTest(case=case):
                self.verify(program, output)

    def test_update_lifetimes(self):
        for case in ("mapfail", "mapwrap", "mapcap", "mapself", "pushalias", "pushgrowth"):
            with self.subTest(case=case):
                self.sanitize(*UPDATES[case], ordered=case in ("mapcap", "pushalias"))


class Recursion(Engines):
    def test_depth_error_and_recovery(self):
        body = asset_text("hooks/test_engine_contracts/recursion_depth_body.prpl")
        for n in (10000, 21):
            self.source.write_text(body + f"print(ping({n}))\n")
            result = self.invoke(CLI, "run", "--vm", "--level", "2", self.source,
                                 status=2 if n == 10000 else 0)
            self.assertEqual(result.stdout, "done\n" if n == 10000 else "21\ndone\n")
            fault = "F008: VM call depth limit exceeded (line 7)\n"
            self.assertEqual(result.stderr, fault if n == 10000 else "")


class Text(Engines):
    def test_orders(self):
        expressions = ["==", "!=", "<", "<=", ">", ">="]
        pairs = [("zebra", "apple"), ("az", "a"), ("α", "β"), ("", "b"), ("z", "z"),
                 ("a\0b", "a\0a"), ("a\0", "a"), ("a\0β", "a\0β")]
        source = asset_text("hooks/test_engine_contracts/text_orders_mx.prpl")
        for i, op in enumerate(expressions):
            source += f"fn c{i}(a: text, b: text): bool {{ return a {op} b }}\n"
        output = ""
        for a, b in pairs + [(b, a) for a, b in pairs]:
            args = f"`{a}`, `{b}`".replace("\0", "\\0")
            calls = ", ".join(f"c{i}({args})" for i in range(len(expressions)))
            source += f"print(mx({args}))\nprint({calls})\n"
            output += max(a, b) + "\n"
            output += " ".join(str(ans).lower() for ans in
                               (a == b, a != b, a < b, a <= b, a > b, a >= b)) + "\n"
        self.verify(source, output)

    def test_joins(self):
        self.verify(
            asset_text("hooks/test_engine_contracts/text_joins.prpl"),
            "zebraapple\nα,β\na\0β0\n4 5 true\ntrue true\n",
        )

    def test_incompatible(self):
        for expression in ["a + 1", "a - b", "a * b", "a / b", "a < 0"]:
            self.reject(f"fn invalid(a: text, b: text) {{ print({expression}) }}", "E005")
        self.verify("print(`left` + `right`)", "leftright\n")


class LoopStorage(Engines):
    def test_compound_decimal(self):
        program = asset_text("hooks/test_engine_contracts/loop_compound_decimal.prpl")
        output = "16 -14 243 0.03125 1\n22\n5\n20\n20\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_mixed_owners(self):
        program = asset_text("hooks/test_engine_contracts/loop_mixed_owners.prpl")
        output = "vxxxzz [0, 1, 2, 3, 4] 5 4 12\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_bounded_decimal(self):
        program = asset_text("hooks/test_engine_contracts/loop_bounded_decimal.prpl")
        self.verify(program, "60001\n")
        self.sanitize(program, "60001\n")


class Cleanup(Engines):
    def test_scopes(self):
        for name, (program, output, line) in CASES.items():
            with self.subTest(case=name):
                self.verify(program, output, expected_error(line))

    def test_optimized_frames(self):
        for name in ("jumps", "mutation", "nested"):
            program, output, line = CASES[name]
            self.source.write_text(program)
            self.invoke(CLI, "build", "--level", "2", "--emit-c", self.source, "-o", "main.c")
            for mode in ("-O2", "-O3"):
                with self.subTest(case=name, mode=mode):
                    self.invoke("gcc", "-std=c11", mode, "main.c", "-lm", "-pthread", "-o", "case")
                    run = self.invoke(self.work / "case", status=2)
                    self.assertEqual(run.stdout, output)
                    self.assertEqual(run.stderr, expected_error(line))
            check = self.invoke("bash", ROOT / "scripts/run_c11_sanitizer.sh", "address,undefined",
                                self.work / "san", "-fno-pie", "-no-pie",
                                "-Wno-unused-function", "main.c", status=2)
            self.assertEqual(check.stdout, output)
            self.assertEqual(check.stderr, expected_error(line))

    def test_wasm(self):
        for name, (program, output, line) in CASES.items():
            with self.subTest(case=name):
                self.source.write_text(program)
                self.build("--target", "wasm32-unknown-unknown")
                run = self.invoke("node", ROOT / "tests/hooks/engine_wasm.mjs", "app",
                                  status=2 if line else 0)
                self.assertEqual(run.stdout, output)
                self.assertEqual(run.stderr, expected_error(line))


class Calls(Engines):
    def test_missing(self):
        for program in [
                "let v = nosuch(1)", "print(sin(1.0))", "print(ceil(-1.5))",
                "print([1].nosuch())", "print([1].reverse().nosuch())", "print(int(3).nosuch())",
                "use `std/crypto` as digest\nprint(digest.missing(`hi`))"]:
            with self.subTest(program=program):
                self.reject(program, "E002")

    def test_wrong_count(self):
        for program in [
                "use `std/crypto`\nprint(crypto.sha256())",
                "use `std/crypto`\nprint(crypto.sha256(...[]))",
                "use `std/crypto` as c\nprint(c.sha256(`a`, `b`))",
                "print(`hi`.upper(1))", "print(`hi`.upper().lower(1))",
                "print(len())", "print(len([1], [2]))",
                "fn size(x: int, n: int = 2): int { return x * n }\nprint(size())",
                "fn identity(x: int): int { return x }\nprint(identity(1, 2))",
                "let v = 2\nprint(v(1))", "let f = (a: int) => a\nprint(f(...[]))",
                "let f = (a: int) => a\nprint(f())"]:
            with self.subTest(program=program):
                self.reject(program, "E005")

    def test_overloads_choose_by_count_before_result(self):
        self.verify('fn f(x: int): text { return `word` }\n'
                    'fn f(x: int, y: int): int { return x+y }\n'
                    'let v: int = f(3,5)\nprint(v, f(2))\n', "8 word\n")

    def test_resolved_calls(self):
        self.verify(
            asset_text("hooks/test_engine_contracts/calls_resolved.prpl"),
            "4 14 15\n11 22 7\n6.0 HEY\n[1, 2] [2]\n"
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n",
        )


class MemberChecks(Engines):
    def test_review_casts(self):
        self.verify(asset_text("hooks/test_engine_contracts/member_review_casts.prpl"), "true true true\n")

    def test_scalar_members_and_aliases(self):
        self.verify(
            asset_text("hooks/test_engine_contracts/member_scalar_aliases.prpl"),
            "007 9\ntrue 0.25\ntrue true true true true\n7\n",
        )

    def test_nested_members(self):
        self.verify(
            asset_text("hooks/test_engine_contracts/member_nested.prpl"),
            "true true true true\n[\"001\", \"002\"] false\n",
        )

    def test_float_endpoints_and_recovery(self):
        self.verify(
            asset_text("hooks/test_engine_contracts/member_float_endpoints.prpl"),
            "0.0 1.0 0.5\ntrue true true true true\n0.25\n",
        )

    def test_inline_union(self):
        self.verify(asset_text("hooks/test_engine_contracts/member_inline_union.prpl"), "true\n007\n")


class FileGrants(Engines):
    def package(self, grants, version=""):
        manifest = self.work / "pkg.toml"
        manifest.write_text('[package]\nname = "demo"\n' + version + '[capabilities]\n' + grants + "\n")

    def test_bad_manifest(self):
        for grants in ['fs_read = ["./data"]', 'fs_write = ["./out"]',
                       'netw = true', 'fs = "any"', 'fs = true']:
            with self.subTest(grants=grants):
                self.package(grants)
                self.reject("print(1)\n", "E050")
                err = self.invoke(CLI, "check", self.source, status=3).stderr
                self.assertIn("pkg.toml", err)
                self.assertIn("(line 4)", err)
                self.assertIn(grants.split()[0], err)

    def test_denied(self):
        for version in ["", 'version = "1.0.0"\n']:
            for grant, call in [("", "read(`a`)"), ('fs = "none"', "open(`a`)"),
                                ('fs = "read"', "create(`a`)"), ('fs = "read"', "write(`a`, `b`)")]:
                with self.subTest(grant=grant, call=call, version=version):
                    self.package(grant, version)
                    self.reject(f"print(is_ok({call}))\n", "E015")
                    for action in [("run", "--vm"), ("run",), ("build",)]:
                        err = self.invoke(CLI, *action, "--level", "2", self.source, status=3).stderr
                        self.assertIn("E015", err)
                    self.assertFalse((self.work / "a").exists())

    def test_grants_cover_paths_the_process_can_access(self):
        package = self.work / "lib"
        package.mkdir()
        (self.work / "fixture").write_text("outside")
        (package / "link").symlink_to("../fixture")
        self.work = package
        self.source = package / "main.prpl"
        program = "print(read(`../fixture`) or exit `bad`)\nprint(read(`link`) or exit `bad`)\n"
        self.package('fs = "read"')
        self.verify(program, "outside\noutside\n")
        self.package('fs = "write"')
        self.verify("write(`a`, `ok`) or exit `write`\nprint(read(`a`) or exit `read`)\n", "ok\n")


class SourceLines(Engines):
    def test_locations(self):
        cases = [
            ("F008:", 2, "let n = 9223372036854775807\nlet xs = fill(n, 5)\nprint(len(xs))\n"),
            ("F008:", 3, "let lo = -9223372036854775808\nlet hi = 9223372036854775807\nlet xs = lo..=hi\nprint(len(xs))\n"),
            ("F002:", 3, "fn fail(n: int): int {\n    let v = n\n    return -v\n}\nprint(fail(-9223372036854775808))\n"),
            ("F002:", 3, "let n = -9223372036854775808\nlet vals = [1,2]\nprint(-n, vals)\n"),
            ("F002:", 2, "fn fail(n: int): int {\n    return n.abs\n}\nprint(fail(-9223372036854775808))\n"),
            ("F002:", 2, "fn fail(n: int): int {\n    return n + 1\n}\nprint(fail(9223372036854775807))\n"),
            ("F002:", 2, "let mut total = 9223372036854775807\ntotal *= 2\nprint(total)\n"),
            ("F002:", 2, "let xs = [9223372036854775807,1]\nprint(xs.sum())\n"),
            ("F003:", 3, "let values = [1,2,3]\nlet step = 0\nprint(values[::step])\n"),
            ("F003:", 3, "fn fail(xs: int[]): int {\n    let i = 3\n    return xs[i]\n}\nprint(fail([1]))\n"),
            ("F003:", 3, "let mut xs = [1,2]\nlet i = 2\nxs[i] = 9\n"),
            ("F004:", 2, "let n = 0\nprint(div(44,n))\n"),
            ("F004:", 2, "let n = 0\nprint(5 % n)\n"),
            ("F001:", 2, "let v = 2\nassert(v == 5, `bad`)\n"),
        ]
        for error, line, program in cases:
            self.verify(program, "", error, line)


class ValueProviders(Engines):
    sources = ROOT / "tests" / "hooks" / "providers"

    def test_sort_search(self):
        error = "F003: sort or search index or count is out of range"
        for operation in ("nth([1], 1)", "topk([1], -1)"):
            invalid = f"use `std/sort`\nprint(sort.{operation})\n"
            self.verify(invalid, "", error, 2)
            self.providers(invalid, "", error + " (line 2)\n")
        program = (self.sources / "sort_search.prpl").read_text()
        self.verify(program, "true\n" * 24)
        self.providers(program, "true\n" * 24)

    def test_records_and_text(self):
        for name, output in [("record", "20\n1\n1\n1\n"), ("text", "zebra\naa\nab猫\n")]:
            with self.subTest(case=name):
                program = (self.sources / f"{name}.prpl").read_text()
                self.verify(program, output)
                self.providers(program, output)

    def test_gpu_rejects_non_numeric_kernels(self):
        text = (self.sources / "text.prpl").read_text()
        record = (self.sources / "record.prpl").read_text()
        cases = [
            ("larger", "@gpu\n" + text.split("fn join")[0], 2),
            ("join", "@gpu\nfn join" + text.split("fn join")[1].split("print(")[0], 2),
            ("bump", record.split("let row:")[0].replace("fn bump", "@gpu\n@allow_mutation(`change the copy`)\nfn bump"), 4),
        ]
        for name, program, line in cases:
            self.source.write_text(program)
            for fmt in ["spirv", "wgsl", "ptx", "hip"]:
                for opts in [(), ("--optimize",)]:
                    with self.subTest(kernel=name, target=fmt, opts=opts):
                        out = self.work / f"{name}.{fmt}"
                        result = self.invoke(CLI, "build", "--level", "3", "--backend", "gpu",
                                             "--gpu-format", fmt, *opts, self.source, "-o", out, status=3)
                        self.assertIn(f"E022: unsupported @gpu kernel '{name}'", result.stderr)
                        self.assertIn(f"(line {line})", result.stderr)
                        self.assertFalse(out.exists())


if __name__ == "__main__":
    unittest.main()
