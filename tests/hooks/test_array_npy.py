"""Exchange NPY streams with NumPy using all nine hosted dtypes."""

import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np


CLI = Path(sys.argv.pop(1)).resolve()
SOURCE = Path("tests/language/array_npy.prpl").read_text()
PREFIX = "use `std/array` as num\n"
EXPECTED = "\n".join([
    "136 [147, 78, 85, 77, 80, 89, 1, 0, 118, 0] [3, 0, 0, 0, 4, 0, 0, 0]",
    "[2] i32 [3, 4]",
    "[2, 2] f64 [3.0, 4.25, 1.5, 2.0]",
    "[3, 0] f64 []",
    "[] i64 [25]",
]) + "\n"
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])


def encoded(array):
    out = io.BytesIO()
    np.save(out, array, allow_pickle=False)
    return list(out.getvalue())


def vectors():
    for dtype in ("i1", "u1", "i2", "u2", "i4", "u4", "i8", "f4", "f8"):
        kind = np.dtype(dtype)
        if kind.kind == "f":
            data = [-0.0, 0.125, -1.5, 2.25]
        else:
            info = np.iinfo(kind)
            data = [int(info.min), 1, 2, int(info.max)]
        yield dtype[0] + str(kind.itemsize * 8), np.array(data, dtype=kind)


def failures():
    sample = encoded(np.array([3, 4], dtype="<i4"))
    raw = bytes(sample)

    def substitute(a, b):
        assert len(a) == len(b) and a in raw
        return list(raw.replace(a, b, 1))

    return {
        "empty": [], "truncated": sample[:-1], "appended": sample + [0],
        "version": sample[:6] + [4] + sample[7:],
        "oversized": sample[:8] + [255, 255] + sample[10:],
        "shape": substitute(b"(2,)", b"(3,)"),
        "fortran": substitute(b"False", b"True "),
        "object": substitute(b"<i4", b"|O8"),
        "unknown": substitute(b"<i4", b"|V4"),
        "duplicate": substitute(b"shape", b"descr"),
        "bad tuple": substitute(b"(2,)", b"(2 )"),
        "byte": sample[:-1] + [256], "negative": sample[:-1] + [-1],
    }


class Npy(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.src = self.root / "sample.prpl"

    def invoke(self, *args):
        return subprocess.run(args, cwd=self.root, text=True, capture_output=True, timeout=120,
                              env=dict(os.environ, PRPL_NO_CACHE="1", UBSAN_OPTIONS="halt_on_error=1"))

    def run_program(self, program, engine):
        self.src.write_text(program)
        result = self.invoke(CLI, "run", *engine, self.src)
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        return result.stdout

    def test_roundtrip(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.assertEqual(self.run_program(SOURCE, engine), EXPECTED)

    def test_interop(self):
        source = PREFIX
        expected = []
        for name, vector in vectors():
            source += f"print(num.save(num.astype(num.array({vector.tolist()}), `{name}`)))\n"
            expected.append(vector)
            foreign = encoded(vector.astype(vector.dtype.newbyteorder(">")))
            source += f"print(num.save(num.load({foreign})))\n"
            expected.append(vector)
        for engine in ENGINES:
            with self.subTest(engine=engine):
                lines = self.run_program(source, engine).splitlines()
                for text, vector in zip(lines, expected, strict=True):
                    data = bytes(json.loads(text))
                    self.assertEqual(data[:8], b"\x93NUMPY\x01\x00")
                    start = 10 + int.from_bytes(data[8:10], "little")
                    self.assertEqual(start % 64, 0)
                    self.assertEqual(data[start:], vector.astype(vector.dtype.newbyteorder("<")).tobytes())
                    restored = np.load(io.BytesIO(data), allow_pickle=False)
                    self.assertEqual(restored.dtype.str, vector.dtype.newbyteorder("<").str)
                    np.testing.assert_array_equal(restored, vector)

    def test_reject_then_recover(self):
        cases = failures()
        for engine in ENGINES:
            for name, data in cases.items():
                with self.subTest(name=name, engine=engine):
                    self.src.write_text(PREFIX + f"print(num.load({data}))\n")
                    result = self.invoke(CLI, "run", *engine, self.src)
                    self.assertEqual((result.returncode, result.stdout), (2, ""), result.stderr)
                    self.assertRegex(result.stderr, r"F009.*NPY.*line 2")
            self.assertEqual(self.run_program(SOURCE, engine), EXPECTED)

    def test_sanitized(self):
        self.src.write_text(SOURCE)
        for args in ([CLI, "build", "--emit-c", self.src, "-o", "main.c"],
                     ["gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=undefined,address",
                      "-no-pie", "main.c", "-lm", "-pthread", "-o", "checked"]):
            result = self.invoke(*args)
            self.assertEqual(result.returncode, 0, result.stderr)
        result = self.invoke("./checked")
        self.assertEqual((result.returncode, result.stderr, result.stdout), (0, "", EXPECTED))

    def test_static_errors(self):
        for expr in ("num.load([true])", "num.save(3)", "num.load()", "num.save()"):
            self.src.write_text(PREFIX + f"print({expr})\n")
            result = self.invoke(CLI, "check", "--level", "3", self.src)
            self.assertIn("E005", result.stderr)
            self.assertIn("line 2", result.stderr)

    def test_host_only(self):
        obj = self.root / "array.o"
        self.src.write_text(SOURCE)
        result = self.invoke(CLI, "build", "--mcu", "esp32c61", self.src, "-o", obj)
        self.assertIn("E015", result.stderr)
        self.assertIn("std/array", result.stderr)
        self.assertFalse(obj.exists())
        for expr in ("num.load([x]).offset", "len(num.save(num.array([x])))"):
            self.src.write_text(PREFIX + "@gpu\nfn bad(x: int): int { return " + expr + " }\n")
            result = self.invoke(CLI, "check", "--level", "3", self.src)
            self.assertIn("E022", result.stderr)


if __name__ == "__main__":
    unittest.main()
