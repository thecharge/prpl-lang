"""Replay the same nested limits through casts and live HTTP handlers."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import unittest

from instrumented import MEMORY_ENGINES, instrumented
from test_http_fields import exchange

SERVER = """use `std/http`

type Small = int(0,9)
type U = SCHEMA

@validate(U)
@post(`/tags`)
fn submit(req: record): record {
    print(`accepted`)
    return http.json(201, { saved: true })
}

fn main(args: text[]) {
    let port = args.get(0) or exit `missing port`
    let count = int(args.get(1) or `0`)
    let served = http.serve(`127.0.0.1:{port}`, http.app(), count, { stream_json: true }) or exit `failed`
    print(served)
}
"""
PAYLOADS = [
    ("ada", ["waytoolong"], 400),
    ("longname", ["ok"], 400),
    ("ada", ["ok", ""], 400),
    ("ada", ["ok", "四五六七"], 400),
    ("ada", ["abc", "四五六"], 201),
    ("a", [], 201),
]
CLI = Path(sys.argv.pop(1)).resolve() if __name__ == "__main__" else None


def source_for_cast(target, bad, good):
    def literal(value):
        data = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
        return "`" + data.replace("{", "\\{") + "`" if isinstance(value, dict) else data
    return f"""type Small = int(0,9)
type Check = {target}
let invalid = {literal(bad)} as Check
if invalid is ValidationError {{ print(invalid.path) }} else {{ print(`accepted`) }}
let repaired = {literal(good)} as Check
if repaired is ValidationError {{ print(`failed`) }} else {{ print(`ok`) }}
"""


class Validation(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.file = self.root / "main.prpl"
        self.env = dict(os.environ, PRPL_NO_CACHE="1", PRPL_OTEL_MODE="off")

    def launch(self, flags):
        if "--vm" in flags:
            return [CLI, "run", "--vm", "--level", "2", self.file, "--"]
        exe = self.root / "server"
        subprocess.run([CLI, "build", "--level", "2", *flags, self.file, "-o", exe],
                       cwd=self.root, env=self.env, check=True, timeout=60)
        return [exe]

    def test_validate_rejects_before_handler(self):
        self.serve("{ name: text(1,5), tags: text(1,3)[] }",
                   [(dict(name=name, tags=tags), status) for name, tags, status in PAYLOADS])

    def test_validate_nested_recovery(self):
        first = {"score": None, "tags": [], "samples": [1, 5]}
        valid = {"score": 9, "tags": ["猫猫"], "samples": [2, 4]}
        cases = []
        for invalid in [dict(score=10), dict(tags=["ok", "猫猫猫"]),
                        dict(samples=[5]), dict(samples=[5, 6])]:
            cases.append(({"rows": [first, valid | invalid]}, 400))
            cases.append(({"rows": [first, valid]}, 201))
        self.serve("{ rows: { score: Small?, tags: text(1,2)[], samples: int(1,5)[2] }[] }", cases)

    def test_json_integer_and_zero(self):
        good = {"n": 3, "values": [0, 9], "name": "a\0b"}
        requests = [(dict(good, n="3"), 400), (dict(good, values=[0, "9"]), 400),
                    (dict(good, name="a\0bc"), 400),
                    ({"n\0other": 3, "values": [0, 9], "name": "abc"}, 400),
                    ({**good, "n\0extra": 7}, 201), (good, 201)]
        for streaming in (False, True):
            with self.subTest(streaming=streaming):
                self.serve("{ n: int, values: Small[], name: text(3,3) }", requests,
                           streaming=streaming)

    def serve(self, schema, cases, *, streaming=True):
        self.file.write_text(SERVER.replace("SCHEMA", schema).replace(
            "stream_json: true", f"stream_json: {str(streaming).lower()}"))
        for flags in [("--vm",), (), ("--optimize",), ("--mem-engine", "slab"),
                      ("--optimize", "--mem-engine", "slab"), ("--backend", "llvm")]:
            with self.subTest(engine=flags):
                self.requests(self.launch(flags), cases)

    def requests(self, command, cases):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        args = [*command, str(port), str(len(cases))]
        with subprocess.Popen(args, cwd=self.root, text=True, env=self.env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            try:
                for body, expected in cases:
                    status, _, reply = exchange(port, "POST", "/tags", body, proc)
                    self.assertEqual(status, expected, (body, reply))
                    payload = {"saved": True} if expected == 201 else {"error": "invalid request body"}
                    self.assertEqual(json.loads(reply), payload)
                stdout, stderr = proc.communicate(timeout=6)
                accepted = sum(status == 201 for _, status in cases)
                output = "accepted\n" * accepted + f"{len(cases)}\n"
                self.assertEqual((proc.returncode, stdout, stderr), (0, output, ""))
            finally:
                if proc.poll() is None:
                    proc.kill()

    def compare(self, source, expected):
        self.file.write_text(source)
        for flags in [("--vm",), (), ("--optimize",)]:
            with self.subTest(engine=flags):
                result = subprocess.run([CLI, "run", "--level", "2", *flags, self.file],
                                        cwd=self.root, env=self.env, text=True, timeout=45, capture_output=True)
                self.assertEqual((result.returncode, result.stdout, result.stderr), (0, expected, ""))

    def test_schema_paths_and_recovery(self):
        cases = [
            ("int(0,9)[]", [3, 10], [0, 9], "[1]"),
            ("Small[]", [-1, 5], [0, 9], "[0]"),
            ("int(1,5)?", 6, 5, ""),
            ("{ a: { b: int(1,5) } }", {"a": {"b": 0}}, {"a": {"b": 1}}, "a.b"),
            ("{ a: { b: int(1,5)[] }[] }", {"a": [{"b": [1, 6]}]}, {"a": [{"b": [5]}]}, "a[0].b[1]"),
            ("{ a: int(1,5)? }", {"a": 0}, {"a": None}, "a"),
            ("{ a: { b?: int(1,5) } }", {"a": {"b": 9}}, {"a": {}}, "a.b"),
            ("{ a: { b: int(1,5) = 2 } }", {"a": {"b": 6}}, {"a": {}}, "a.b"),
            ("{ a: text(1,3)[] }", {"a": ["long"]}, {"a": ["one"]}, "a[0]"),
            ("{ rows: { score: Small? }[]? }", {"rows": [{"score": None}, {"score": 10}]},
             {"rows": [{"score": 0}]}, "rows[1].score"),
            ("{ a: int(1,5)?[] }", {"a": [None, 7]}, {"a": [None, 1]}, "a[1]"),
            ("{ a: int(1,5)[][] }", {"a": [[2], [4, 6]]}, {"a": [[5], [1, 3]]}, "a[1][1]"),
            ("{ a: text(1,2)[]? }", {"a": ["x", "猫猫猫"]}, {"a": ["猫", "猫猫"]}, "a[1]"),
            ("{ a: float(0.0,1.0)[] }", {"a": [1.25]}, {"a": [0.75]}, "a[0]"),
            ("{ a: int(1,5) | bool }", {"a": 9}, {"a": True}, "a"),
        ]
        for target, bad, good, path in cases:
            with self.subTest(target=target):
                self.compare(source_for_cast(target, bad, good), f"{path}\nok\n")

    def test_fixed_arrays(self):
        cases = [
            ("{ a: int(1,5)[2] }", {"a": [2, 6]}, {"a": [1, 5]}, "a[1]"),
            ("{ a: int(1,5)[2] }", {"a": [2]}, {"a": [2, 3]}, "a"),
            ("{ a: Small[2,2] }", {"a": [[1, 2], [3, 10]]}, {"a": [[1, 2], [3, 9]]}, "a[1][1]"),
            ("{ a: Small[2,2] }", {"a": [[1, 2], [3]]}, {"a": [[1, 2], [3, 4]]}, "a"),
            ("{ a: int(1,5)[2]? }", {"a": [1, 2, 3]}, {"a": None}, "a"),
            ("int(1,5)[2]", [1, 6], [1, 5], "[1]"),
        ]
        for target, bad, good, path in cases:
            with self.subTest(target=target):
                self.compare(source_for_cast(target, bad, good), f"{path}\nok\n")

    def test_sanitized_matrix(self):
        schema = "{ rows: { score: Small?, tags: text(1,2)[], samples: int(1,5)[2,2] }[] }"
        row = {"score": 9, "tags": ["猫猫"], "samples": [[5, 4], [1, 2]]}
        invalid = row | {"samples": [[1, 1], [5, 6]]}
        self.file.write_text(source_for_cast(schema, {"rows": [row, invalid]}, {"rows": [row, row]}))
        for engine in MEMORY_ENGINES:
            with self.subTest(engine=engine):
                result = instrumented(CLI, self.file, self.env, engine)
                self.assertEqual((result.returncode, result.stdout, result.stderr),
                                 (0, "rows[1].samples[1][1]\nok\n", ""))

    def test_inline_cast(self):
        self.compare("""let a = [1, 6] as int(1,5)[]
if a is ValidationError { print(a.path) }
let b = 6 as int(1,5)?
if b is ValidationError { print(`bounded`) }
let c = `\\{"a":0}` as { a: int(1,5) }
if c is ValidationError { print(c.path) }
""", "[1]\nbounded\na\n")


if __name__ == "__main__":
    unittest.main()
