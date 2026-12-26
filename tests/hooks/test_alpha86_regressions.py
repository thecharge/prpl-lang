"""Exercise the shipped compiler against independent row and contract expectations."""

import os
from pathlib import Path
import subprocess
import tempfile
import unittest

CLI = Path(os.environ["PRPL_BIN"]).resolve()
MODES = ("--vm", "--no-optimize", "--optimize")
MANIFEST = '[package]\nname = "probe"\nversion = "1.0.0"\nlevel = 3\n[capabilities]\nfs = "read"\n'
ROWS = '''use `std/search`
fn direct(s: int, n: int) {
    for row in read_lines(`input.txt`, s, n) { print(row) }
}
fn saved(s: int, n: int) {
    let parts = read_lines(`input.txt`, s, n) or exit `read failed`
    for row in parts { print(row) }
}
'''


class ProductRegression(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        (self.root / "pkg.toml").write_text(MANIFEST)

    def cli(self, source, *args, stdin=None):
        (self.root / "main.prpl").write_text(source)
        return subprocess.run([CLI, *args, "main.prpl"], cwd=self.root, timeout=90,
                              env=dict(os.environ, PRPL_NO_CACHE="1"), text=True, input=stdin, capture_output=True)

    def test_line_by_line_standard_input_is_unbounded(self):
        source = "print(read_line() or exit `missing`)\n" * 3 + "print(is_err(read_line()))\n"
        for mode in MODES:
            with self.subTest(mode=mode):
                result = self.cli(source, "run", mode, stdin="one\n\nlast")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, "one\n\nlast\ntrue\n")

    def test_signed_zero_uses_numeric_equality(self):
        source = """fn same(x: float, y: float): bool { return x == y }
fn different(x: float, y: float): bool { return x != y }
print(same(0.0, -0.0))
print(different(0.0, -0.0))
print(same(1.0, -1.0))
print(different(1.0, -1.0))
"""
        for mode in MODES:
            with self.subTest(mode=mode):
                result = self.cli(source, "run", mode)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.splitlines(), ["true", "false", "false", "true"])

    def test_contract_verdict_and_recovery(self):
        for post, status, verdict in [("result < x", 1, "FAILED"), ("result >= x", 0, "PROVED")]:
            code = f"@verify(x >= 0 && x <= 1000, {post})\nfn inc(x: int): int {{ return x + 1 }}\n"
            result = self.cli(code, "prove")
            self.assertEqual(result.returncode, status, result.stderr)
            self.assertIn(f"{verdict} @verify inc", result.stdout)

    def test_exact_lines_and_first_matching_index(self):
        for raw in (b"a\nb\nc\nd\n", "α\r\n\n1234567\nfinal".encode()):
            (self.root / "input.txt").write_bytes(raw)
            source, expected = ROWS, []
            for name in ("direct", "saved"):
                # Include empty byte ranges, boundaries inside a UTF-8 character
                # and a line spanning several partitions.
                requests = [(2, 2), (-1, 2), (0, 0), (0, -1)]
                requests.extend((i, n) for n in (1, 2, 3, len(raw) + 1) for i in range(n))
                for shard, count in requests:
                    source += f"{name}({shard}, {count})\nprint(`end`)\n"
                    if 0 <= shard < count:
                        start, end = [len(raw) * i // count for i in (shard, shard + 1)]
                        offset = 0
                        for row in raw.splitlines(keepends=True):
                            if start <= offset < end:
                                expected.append(row.decode().rstrip("\r\n"))
                            offset += len(row)
                    expected.append("end")
            source += "print(search.interp([0,8,8,8,10], 8))\n"
            source += "print(search.interp([0.0,8.0,8.0,8.0,10.0], 8.0))\n"
            for mode in MODES:
                with self.subTest(data=raw, mode=mode):
                    result = self.cli(source, "run", mode)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual(result.stdout.splitlines(), expected + ["1", "1"])


if __name__ == "__main__":
    unittest.main()
