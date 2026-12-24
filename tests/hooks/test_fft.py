"""Independent DFT, NumPy and adversarial checks for the hosted Fourier API."""

import cmath
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np


CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language").resolve()
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])
SIZES = (1, 2, 3, 4, 5, 6, 9, 16, 29, 64, 97, 257, 1024, 1440)
ERRORS = json.loads((FIXTURES / "fft.json").read_text())


def direct(values):
    n = len(values)
    return [sum(x * cmath.exp(-2j * cmath.pi * k * j / n) for j, x in enumerate(values)) for k in range(n)]


def check_case(n, items):
    r, i, back_r, back_i, hr, hi, back = map(np.asarray, items)
    j = np.arange(n)
    a = ((17 * j + 1) % 31 - 15) / 8.0
    b = ((23 * j + 3) % 13 - 6) / 4.0
    signal = a + 1j * b
    limits = dict(rtol=2e-12, atol=2e-10 * max(1, sum(abs(signal))))
    np.testing.assert_allclose(r + 1j*i, np.fft.fft(signal), **limits)
    if n <= 257:
        np.testing.assert_allclose(r + 1j*i, direct(signal), **limits)
    np.testing.assert_allclose(hr + 1j*hi, np.fft.rfft(a), rtol=2e-12, atol=2e-10 * max(1, sum(abs(a))))
    np.testing.assert_allclose(back_r + 1j*back_i, signal, rtol=0, atol=2e-10 * max(1, max(abs(signal))))
    np.testing.assert_allclose(back, a, rtol=0, atol=2e-10 * max(1, max(abs(a))))
    np.testing.assert_equal(hi[0], 0)
    weights = np.full(n // 2 + 1, 2.0)
    weights[0] = 1
    if n % 2 == 0:
        np.testing.assert_equal(hi[-1], 0)
        weights[-1] = 1
    np.testing.assert_allclose(weights @ (hr**2 + hi**2) / n, a @ a, rtol=2e-10, atol=1e-10)


class Fourier(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.case = self.root / "case.prpl"

    def invoke(self, *args):
        return subprocess.run(args, cwd=self.root, text=True, capture_output=True, timeout=100)

    def good(self, *args):
        result = self.invoke(*args)
        self.assertEqual((result.returncode, result.stderr), (0, ""), result.stderr[:400])
        return result.stdout.splitlines()

    def compare(self, lines):
        self.assertEqual(len(lines), 7 * len(SIZES))
        for index, n in enumerate(SIZES):
            check_case(n, map(json.loads, lines[7*index:7*index+7]))

    def test_numeric(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.compare(self.good(CLI, "run", "--level", "2", *engine, FIXTURES / "fft.prpl"))

    def test_sanitized(self):
        self.good(CLI, "build", "--level", "2", "--emit-c", FIXTURES / "fft.prpl", "-o", "main.c")
        self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                  "-no-pie", "main.c", "-lm", "-pthread", "-o", "main")
        self.compare(self.good("./main"))

    def test_plans(self):
        source = Path(__file__).with_name("fft_plan.c").resolve()
        self.good(CLI, "build", "--level", "2", "--emit-c", FIXTURES / "fft.prpl", "-o", "main.c")
        for flags in ([], ["-DPRPL_FFT_COMPARE_AVX2"]):
            self.good("gcc", "-O3", "-ffp-contract=off", "-fno-tree-vectorize", "-fno-inline",
                      *flags, "-I.", source, "-lm", "-pthread", "-o", "probe")
            result = self.invoke("./probe")
            if flags and result.returncode == 77:
                print("AVX2 unavailable, tested the portable transform only.")
                continue
            self.assertEqual((result.returncode, result.stderr), (0, ""))
            if flags:
                asm = self.good("objdump", "-d", "--disassemble=pv_fft_stage_avx2", "probe")
                self.assertIn("vaddsubpd", "\n".join(asm))
            print("AVX2" if flags else "portable", result.stdout)
            for row, n in zip(result.stdout.splitlines(), (17, 97, 257, 1009, 1440), strict=True):
                length, workspace, *times = row.split()
                self.assertEqual((int(length), int(workspace)), (n, 16 * (1 << (2*n - 2).bit_length())))
                self.assertEqual(len(times), 4)
                self.assertTrue(all(float(t) > 0.0 for t in times))
            if flags:
                self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                          "-no-pie", *flags, "main.c", "-lm", "-pthread", "-o", "wide")
                self.compare(self.good("./wide"))

    def test_diagnostics_and_repair(self):
        for engine in ENGINES:
            for code, expressions in ERRORS.items():
                for expr in expressions:
                    with self.subTest(engine=engine, expr=expr):
                        self.case.write_text("use `std/fft`\nuse `std/math`\nprint(" + expr + ")\n")
                        result = self.invoke(CLI, "run", "--level", "2", *engine, self.case)
                        self.assertRegex(result.stderr, code + ".*line 3")
                        self.assertEqual((result.returncode, result.stdout), (3 if code == "E005" else 2, ""))
            self.case.write_text("""use `std/fft`
let zero = fill(5, 0.0)
let unit = [1.0, 0.0, 0.0, 0.0, 0.0]
let all = fft.fft(unit, zero)
let half = fft.rfft(unit)
print(all.real)
print(all.imag)
print(half.real)
print(half.imag)
print(fft.irfft([1.0,1.0,1.0], [0.0,0.0,0.0], 5))
print(fft.ifft(fill(4,1.0),fill(4,0.0)).real)
""")
            lines = self.good(CLI, "run", "--level", "2", *engine, self.case)
            expected = [[1]*5, [0]*5, [1]*3, [0]*3, [1,0,0,0,0], [1,0,0,0]]
            for line, reference in zip(lines, expected, strict=True):
                np.testing.assert_allclose(json.loads(line), reference, rtol=0, atol=2e-10)


if __name__ == "__main__":
    unittest.main()
