"""Exercise PRPL's typed scanner at byte boundaries against Python's JSON parser."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

BENCH = Path(__file__).resolve().parents[2] / "benchmarks/jq_1gb"
EVENT = b'{"service":"checkout","level":"error","latency_ms":251}'
BASE = EVENT[:-1] + b',"padding":"'
END = b'"}'


def padded(size, newline=b"\n"):
    count = size - len(BASE + END + newline)
    return BASE + b"x" * count + END + newline


def run(cmd, work):
    return subprocess.run(cmd, cwd=work, text=True, capture_output=True, timeout=60,
                          env=dict(os.environ, PRPL_NO_CACHE="1", UBSAN_OPTIONS="halt_on_error=1"))


def scanner(cli, root, source):
    shutil.copyfile(BENCH / "pkg.toml", root / "pkg.toml")
    (root / "main.prpl").write_text(source)
    program = [cli, "build", "main.prpl"]
    compilation = run([*program, "-o", "scan"], root)
    if compilation.returncode:
        raise AssertionError(compilation.stderr)
    commands = {"vm": [cli, "run", "--vm", "main.prpl", "--"], "c11": ["./scan"]}
    if os.environ.get("PRPL_CHECK_ASAN"):
        for command in ([*program, "--emit-c", "-o", "scan.c"],
                        ["gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=undefined,address",
                         "-no-pie", "scan.c", "-lm", "-pthread", "-o", "checked"]):
            result = run(command, root)
            if result.returncode:
                raise AssertionError(result.stderr)
        commands["sanitized"] = ["./checked"]
    return commands


class ChunkRecords(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.root = Path(temp.name)
        cls.commands = scanner(cls.cli, cls.root, (BENCH / "prpl_jq.prpl").read_text())

    def check_bytes(self, data):
        path = self.root / "events.ndjson"
        path.write_bytes(data)
        rows = [json.loads(row) for row in data.splitlines()]
        matches = [r["latency_ms"] for r in rows if r["service"] == "checkout"
                   and r["level"] == "error" and r["latency_ms"] > 250]
        expected = {"LINES": len(rows), "MATCHES": len(matches),
                    "LATENCY_SUM": sum(matches), "BYTES": len(data)}
        for name, command in self.commands.items():
            with self.subTest(engine=name, size=len(data)):
                result = run([*command, str(path)], self.root)
                self.assertEqual(result.returncode, 0, result.stderr)
                fields = [line.split() for line in result.stdout.splitlines()]
                self.assertEqual({k: int(v[0]) for k, *v in fields if k in expected}, expected)

    def test_sizes(self):
        for size in (262143, 262144, 262145, 262146, 524288, 1048576):
            self.check_bytes(padded(size) + EVENT + b"\n")

    def test_split_codepoint(self):
        for boundary in (262144, 524288):
            for split in (1, 2, 3):
                pad = b"x" * (boundary - split - len(BASE))
                self.check_bytes(BASE + pad + "🙂".encode() + END + b"\r\n" + EVENT)

    def test_carry(self):
        self.check_bytes(EVENT + b"\n" + padded(524288) + EVENT + b"\r\n")
        self.check_bytes(padded(800000, b""))
        self.check_bytes(EVENT.replace(b"checkout", br"check\u006fut") + b"\n" + EVENT)
        self.check_bytes(b"")

    def test_missing(self):
        for name, command in self.commands.items():
            with self.subTest(engine=name):
                result = run([*command, str(self.root / "missing.ndjson")], self.root)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertIn("cannot read", result.stderr)
                self.assertNotIn("MATCHES", result.stdout)

    def test_record_limit(self):
        prefix = EVENT + b"\n"
        path = self.root / "oversize.ndjson"
        path.write_bytes(prefix + padded(4194305))
        for name, command in self.commands.items():
            with self.subTest(engine=name):
                result = run([*command, str(path)], self.root)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn(f"read_chunks record exceeds 4 MiB at byte {len(prefix)}", result.stderr)
                self.assertNotIn("MATCHES", result.stdout)

    def test_utf16(self):
        # Python retains unpaired surrogates. Strict UTF-8 output rejects them,
        # including those in object names and fields outside the projection.
        escapes = [r"check\u006fut", r"\uD83D\uDE42", r"\ud800\udc00",
                   r"\udbff\udfff", r"\ud7ff", r"\uE000", r"\ud800", r"\udc00",
                   r"\ud800\ud800", r"\udc00\ud800", r"\ud800a", r"\ud800\u0001",
                   r"\ud800\u", r"\u12x4", r"\u", r"\u123"]
        rows = [r'{"\u0073":"checkout"}', '{"s":"ok"}x', '{}']
        for value in escapes:
            rows.extend(['{"s":"' + value + '"}', '{"' + value + '":1,"s":"k"}',
                         '{"s":"v","ignored":["' + value + '"]}'])
        expected = []
        for raw in rows:
            try:
                row = json.loads(raw)
                json.dumps(row, ensure_ascii=False).encode("utf-8", "strict")
                expected.append(row["s"])
            except (ValueError, KeyError):
                expected.append("invalid")
        source = """
type Row = { s: text }
fn main(args: text[]) {
    for line in read_lines(args[0]) or exit `cannot read` {
        let row = line as Row or { s: `invalid` }
        print(row.s)
    }
}
"""
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            path = root / "escapes.ndjson"
            path.write_text("\n".join(rows))
            for name, command in scanner(self.cli, root, source).items():
                with self.subTest(engine=name):
                    result = run([*command, str(path)], root)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(result.stdout.splitlines(), expected)


if __name__ == "__main__":
    ChunkRecords.cli = str(Path(sys.argv.pop(1)).resolve())
    unittest.main()
