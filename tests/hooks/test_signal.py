"""Independent SciPy comparisons for the hosted real-signal operations."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np
from scipy import signal

from prpl_assets import asset_text


CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language").resolve()
BROWSER = Path("web/test_signal.mjs").resolve()
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])
ERRORS = json.loads((FIXTURES / "signal.json").read_text())


def answers():
    x = ((np.arange(257)*13 + 19) % 31 - 17) / 8.0
    y = ((np.arange(43)*23 + 3) % 17 - 9) / 4.0
    for a, b in [([1., 2.], [1., 1.]), ([1., 2.], [3., 4.]), ([2.], [1.]),
                 ([1., 0.], [-1., 2., 3., 4., 1., 0.]), (x, y), (y, x)]:
        for mode in ("full", "same", "valid"):
            yield signal.convolve(a, b, mode=mode, method="direct"), 2e-8
            yield signal.fftconvolve(a, b, mode=mode), 2e-8
            yield signal.correlate(a, b, mode=mode, method="direct"), 2e-8
    for series in ([], [1], [0, 2, 2, 2, 0], [5, 5, 1, 3, 3, 1, 8, 1, 2, 2], x):
        yield signal.find_peaks(series)[0], 0
    sos = [[.5, .25, 0., 1., -.25, .125], [.75, -.25, .125, 1., .25, -.125]]
    initial = [[0., -.25], [.125, 0.]]
    samples, delays = signal.sosfilt(sos, x, zi=initial)
    yield samples, 2e-12
    yield delays, 2e-12
    yield initial, 0
    yield initial, 0
    yield [1., 2., 3.], 0
    yield [[0., 0.]], 0


class Signal(unittest.TestCase):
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
        for i, (line, (expected, tolerance)) in enumerate(zip(lines, answers(), strict=True)):
            actual = json.loads(line)
            self.assertEqual(np.shape(actual), np.shape(expected))
            if not tolerance:
                np.testing.assert_array_equal(actual, expected)
            else:
                np.testing.assert_allclose(actual, expected, rtol=min(tolerance, 2e-10), atol=tolerance,
                                           err_msg=f"line {i+1}")

    def test_numeric(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.compare(self.good(CLI, "run", "--level", "2", *engine, FIXTURES / "signal.prpl"))

    def test_browser(self):
        self.compare(self.good("node", BROWSER))

    def test_crossover(self):
        source = Path(__file__).with_name("signal_time.c").resolve()
        self.good(CLI, "build", "--level", "2", "--emit-c", FIXTURES / "signal.prpl", "-o", "main.c")
        self.good("gcc", "-O3", "-ffp-contract=off", "-I.", source, "-lm", "-pthread", "-o", "probe")
        lines = self.good("./probe")
        print("length, direct ns, FFT ns, maximum error")
        for i, line in zip(range(3, 13), lines, strict=True):
            length, direct, fourier, error = line.split()
            self.assertEqual(int(length), 1 << i)
            self.assertGreater(min(float(direct), float(fourier)), 0)
            self.assertLess(float(error), 2e-8)
            print(line)

    def test_sanitized(self):
        self.good(CLI, "build", "--level", "2", "--emit-c", FIXTURES / "signal.prpl", "-o", "main.c")
        self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                  "-no-pie", "main.c", "-lm", "-pthread", "-o", "main")
        self.compare(self.good("./main"))

    def test_repair(self):
        probe_template = asset_text("hooks/test_signal/expr_probe_template.prpl")
        for engine in ENGINES:
            for code, expressions in ERRORS.items():
                for expr in expressions:
                    with self.subTest(engine=engine, expr=expr):
                        self.case.write_text(probe_template.replace("__EXPR__", expr))
                        result = self.invoke(CLI, "run", "--level", "2", *engine, self.case)
                        self.assertRegex(result.stderr, code + ".*line 3")
                        self.assertEqual((result.returncode, result.stdout), (3 if code == "E005" else 2, ""))
            self.case.write_text("use `std/signal`\nprint(signal.find_peaks([0.0,2.0,2.0,0.0]))\n")
            self.assertEqual(self.good(CLI, "run", "--level", "2", *engine, self.case), ["[1]"])


if __name__ == "__main__":
    unittest.main()
