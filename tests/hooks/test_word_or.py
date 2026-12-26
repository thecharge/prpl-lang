"""Compare word disjunction with symbolic logic and the released default behavior."""
import hashlib
import json
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_alpha8_baseline import ROOT, compat

EFFECT = """fn probe(label: text, result: bool): bool {
    print(label)
    return result
}
"""
CASES = [
    ("false or true", "false", "true"),
    ("probe(`L`, true) or probe(`R`, false)", "L\ntrue", "L\ntrue"),
    ("probe(`L`, false) or probe(`R`, true)", "L\nfalse", "L\nR\ntrue"),
    ("false or true && false || true", "false", "true"),
    ("(false or true) ? 2 : 3", "3", "2"),
]
RECOVERY = """fn choose(flag: bool?): bool {
    if flag is null { return true }
    return flag or probe(`unexpected`, true)
}
let present: bool? = false
let missing: bool? = null
print(present or probe(`unexpected`, true))
print(missing or probe(`missing`, true))
print(choose(present))
"""
CONTROL = """fn selected(n: int): int? {
    if n == 2 { return null }
    return n
}
fn choose(n: int): int {
    defer print(`return {n}`)
    let v = selected(n) or return 9
    return v
}
print(choose(2))
for n in [1, 2, 3] {
    defer print(`skip {n}`)
    let v = selected(n) or skip
    print(v)
}
for n in [1, 2, 3] {
    defer print(`stop {n}`)
    let v = selected(n) or stop
    print(v)
}"""
NESTED = """fn nested() {
    defer print(`outer`)
    for i in 0..2 {
        defer print(`outer {i}`)
        for j in 0..2 {
            defer print(`inner {j}`)
            if j == 0 { skip }
            stop
        }
        print(i)
    }
}
nested()"""
EXIT = """fn bye() {
    defer print(`bye`)
    let x: int? = null
    let n = x or exit `gone`
    print(n)
}
bye()"""
FLAGS = """type Flags = { [name: text]: bool }
fn flag(flags: Flags, k: text): bool {
    if flags[k] is null { return true }
    return flags[k] or true
}
print(flag({test: false}, `test`))"""

BOARD = """use `std/board`
type Response = { appended?: bool }
fn chosen(response: Response): bool { return response.appended or true }
let seen: Board<bool> = board.open()
board.put(seen, `x`, false)
print(board.get(seen, `x`) or true)
print(chosen({appended: false}))"""
# Pin the source spans and expression forms, independently of inferred types.
INVENTORY = "d3cef092eec5f81442aa87baadbf05da0e90182202e3d0d04e5b54460a70408d"


def released_sources():
    paths = subprocess.check_output(
        ["git", "ls-tree", "-r", "--name-only", compat.ALPHA7_COMMIT], cwd=ROOT, text=True)
    return {path: subprocess.check_output(["git", "show", f"{compat.ALPHA7_COMMIT}:{path}"], cwd=ROOT).decode()
            for path in paths.splitlines() if path.endswith(".prpl")}


class WordOr(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.work = Path(temp.name)
        compat.alpha7_baseline(cls.work)
        cls.old = cls.work / "prpl"
        compat.verify_previous_cli(cls.old, compat.ALPHA7_CLI)

    def invoke(self, cli, src, *args, status=0):
        path = self.work / "main.prpl"
        path.write_text(src + "\n")
        p = subprocess.run([cli, *args, "--level", "2", path], cwd=self.work, text=True,
                           timeout=40, capture_output=True)
        self.assertEqual(p.returncode, status, src + "\n" + p.stderr)
        return p

    def replay(self, cli, src, expected):
        for flags in [("--vm",), ()]:
            with self.subTest(engine=flags, src=src):
                p = self.invoke(cli, src, "run", *flags)
                self.assertEqual(p.stdout, expected + "\n", p.stderr)
                self.assertEqual(p.stderr, "")

    def test_inventory(self):
        files = released_sources()
        self.assertEqual(len(files), 634)
        sources = {path: text for path, text in files.items() if re.search(r"\bor\b", text)}
        self.assertEqual(len(sources), 287)
        scan = subprocess.run(
            ["cargo", "run", "--locked", "-q", "-p", "prpl-check", "--example", "word_inventory"],
            input=json.dumps(sources), text=True, capture_output=True, check=True, cwd=ROOT)
        self.assertEqual(scan.stderr.strip(),
                         "tests/language/conformance/cases/err_or_same_line.prpl: 2 parse diagnostics")
        rows = [line.split("\t") for line in scan.stdout.splitlines()]
        self.assertEqual(len(rows), 988)
        forms = "".join("\t".join(row[:4] + row[5:]) + "\n" for row in rows)
        self.assertEqual(hashlib.sha256(forms.encode()).hexdigest(), INVENTORY)
        self.assertFalse([row for row in rows if row[4] in ("bool", "generic", "unresolved")])
        sites = [(path, int(line), int(start), int(end), origin) for
                 path, line, start, end, _, origin, literal in rows if literal == "true"]
        kernel = "examples/vector_db/kernel/hnsw_sq8.prpl"
        server = "examples/vector_db/server/mini_qdrant_server.prpl"
        for prefix in ["", "site/"]:
            self.assertIn("seen: Board<bool>", files[prefix + kernel].splitlines()[181])
            self.assertIn("seen: Board<bool>", files[prefix + kernel].splitlines()[673])
            self.assertIn("response: Response", files[prefix + server].splitlines()[20])
            self.assertIn("appended?: bool", files[prefix + "examples/vector_db/server/api_schemas.prpl"])
        self.assertEqual(sites, [(prefix + name, line, start, end, origin)
                                for prefix in ["", "site/"] for name, line, start, end, origin in [
                                    (kernel, 184, 5998, 6000, "board.get()"),
                                    (kernel, 678, 27019, 27021, "board.get()"),
                                    (server, 23, 798, 800, "response.appended")]])
        for cli in (self.old, self.cli):
            self.replay(cli, BOARD, "false\nfalse")

    def test_baseline(self):
        for expression, before, _ in CASES:
            self.replay(self.old, EFFECT + f"print({expression})", before)
        self.replay(self.old, EFFECT + RECOVERY, "false\nmissing\ntrue\nfalse")

    def test_migrations(self):
        for expression, before, after in CASES:
            self.replay(self.cli, EFFECT + f"print({expression})", after)
            self.replay(self.cli, EFFECT + "print(" + expression.replace(" or ", " || ") + ")", after)
            if before != after:
                repair = expression.split(" or ")[0] if not expression.startswith("(") else "false ? 2 : 3"
                self.replay(self.cli, EFFECT + f"print({repair})", before)

    def test_grouping(self):
        for expression, expected in [
            ("false or true ? 8 : 9", "8"),
            ("false ? false : false or true", "true"),
            ("false or true |> invert()", "false"),
            ("(false or true) |> invert()", "false"),
            ("true or (false |> invert())", "true"),
            ("true or false |> invert()", "false"),
            ("true or explode()", "true"),
        ]:
            for op in [" or ", " || "]:
                source = "fn invert(v: bool): bool { return !v }\nfn explode(): bool { exit `boom` }\n"
                self.replay(self.cli, source + "print(" + expression.replace(" or ", op) + ")", expected)

    def test_absence(self):
        self.replay(self.cli, EFFECT + RECOVERY, "false\nmissing\ntrue\nfalse")
        src = """enum ReadError { Failed }
fn read_flag(): bool or ReadError { return false }
print(read_flag() or true)"""
        self.replay(self.cli, src, "false")

    def test_scopes(self):
        self.replay(self.cli, FLAGS, "false")
        self.replay(self.cli, """let flag = (b: bool) => b or true
print(flag(false))""", "true")
        self.replay(self.cli, """let flag = (b: bool) => { return b or true }
print(flag(false))""", "true")

    def test_control(self):
        self.replay(self.cli, CONTROL, "return 2\n9\n1\nskip 1\nskip 2\n3\nskip 3\n1\nstop 1\nstop 2")
        self.replay(self.cli, NESTED, "inner 0\ninner 1\n0\nouter 0\ninner 0\ninner 1\n1\nouter 1\nouter")
        for flags in [("--vm",), ()]:
            p = self.invoke(self.cli, EXIT, "run", *flags, status=1)
            self.assertEqual((p.stdout, p.stderr), ("bye\n", "gone\n"))

    def test_generic_repairs(self):
        diag = self.invoke(self.cli, "fn pick<T>(v: T, other: T): T { return v or other }", "check", status=3).stderr
        self.assertIn("bool and ||", diag)
        self.assertIn("T?", diag)
        self.replay(self.cli, """fn pick(v: bool, other: bool): bool { return v || other }
print(pick(false, true))""", "true")
        self.replay(self.cli, """fn pick<T>(v: T?, other: T): T { return v or other }
let x: bool? = false
print(pick(x, true))""", "false")

    def test_reject(self):
        for src in ["print(true or 7)", "let f = (b: bool) => true or 7", "fn pick<T>(v: T, other: T): T { return v or other }"]:
            err = self.invoke(self.cli, src, "check", status=3).stderr
            self.assertIn("E005", err)


if __name__ == "__main__":
    WordOr.cli = Path(sys.argv.pop(1)).resolve()
    unittest.main()
