"""SciPy cross-checks for two-sided tests and standardized samples."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np
from scipy import special, stats

from prpl_assets import asset_text


CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language").resolve()
BROWSER = Path("web/test_inference.mjs").resolve()
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])
ERRORS = json.loads((FIXTURES / "inference.json").read_text())


X = np.array([4., 3., 6., 1., 8., 0., -4., 7.])
Y = np.array([2., 8., 3., 4., 7., 3., 1., 6.])
A = np.arange(1024) % 41 - 19.
B = np.arange(1024) * 19 % 23 + A*.05
VALUES = [1., 2., 3.]


def comparisons():
    for x, y in ((VALUES, [3., 2., 1.]), ([1., 3.], [3., 7.]), (X, Y), (A, B),
                 (VALUES, [2., -1., 3.])):
        r = stats.pearsonr(x, y)
        yield [r.statistic, r.pvalue], 1
    for x, y in (([0., 1., 2.], [1., 3., 5.]), (X, Y), (A, B), ([1., 3.], [3., 7.])):
        fit = stats.linregress(x, y)
        yield [fit.slope, fit.intercept, fit.rvalue, fit.pvalue, fit.stderr, fit.intercept_stderr], 3
    yield [0., 4., 0., 1., 0., 0.], 3
    for x, y in (([1., 3.], [0., 2., 4.]), (X, Y[:5]), (X, VALUES), (A, B),
                 ([0., 0.], VALUES), (VALUES, [4., 5.])):
        test = stats.ttest_ind(x, y, equal_var=False)
        yield [test.statistic, test.df, test.pvalue], 2


class Statistics(unittest.TestCase):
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
        data = (json.loads(line) for line in lines)
        for expected in [None, 2., 2., 2.5, 1.7e308, 0., 5e-324, 8.5e307]:
            self.assertEqual(next(data), expected)
        for x in (-37., -20., -9., -3., -1., 0., 1., 3., 9.):
            np.testing.assert_allclose(next(data), special.ndtr(x), rtol=5e-13, atol=0)
        for expected, p_index in comparisons():
            actual = next(data)
            for i, (observed, ref) in enumerate(zip(actual, expected, strict=True)):
                if i == p_index:
                    self.assertTrue(0 <= observed <= 1)
                    np.testing.assert_allclose(observed, ref, rtol=5e-11, atol=1e-14)
                else:
                    np.testing.assert_allclose(observed, ref, rtol=5e-12, atol=5e-12)
            steps = next(data)
            self.assertIsInstance(steps, int)
            self.assertTrue(0 <= steps <= 256)
        for values in ([1., 3.], VALUES, VALUES, X):
            np.testing.assert_allclose(next(data), stats.zscore(values), rtol=5e-12, atol=5e-12)
        np.testing.assert_array_equal(next(data), X)
        np.testing.assert_array_equal(next(data), Y)
        self.assertEqual(list(data), [])

    def test_targets(self):
        obj = self.root / "stats.o"
        result = self.invoke(CLI, "build", "--mcu", "esp32c61", FIXTURES / "modules/stats.prpl", "-o", obj)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(obj.exists())
        for name in ("pearsonr", "ttest_ind", "linregress", "normal_cdf", "zscore"):
            self.assertIn("stats." + name, result.stderr)
        self.case.write_text("use `std/stats`\nprint(stats.median([1.0, 3.0]))\n")
        self.good(CLI, "build", "--mcu", "esp32c61", self.case, "-o", obj)
        self.assertTrue(obj.is_file())
        self.case.write_text(asset_text("hooks/test_inference/gpu_reject.prpl"))
        result = self.invoke(CLI, "check", "--level", "3", self.case)
        self.assertIn("E022", result.stderr)
        self.case.write_text("@gpu\nfn good(x: float): float { return x * x }\n")
        self.good(CLI, "check", "--level", "3", self.case)

    def test_numeric(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.compare(self.good(CLI, "run", "--level", "2", *engine, FIXTURES / "inference.prpl"))

    def test_browser(self):
        self.compare(self.good("node", BROWSER))

    def test_sanitized(self):
        self.good(CLI, "build", "--level", "2", "--emit-c", FIXTURES / "inference.prpl", "-o", "main.c")
        self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                  "-no-pie", "main.c", "-lm", "-pthread", "-o", "main")
        self.compare(self.good("./main"))

    def test_repair(self):
        probe_template = asset_text("hooks/test_inference/expr_probe_template.prpl")
        for engine in ENGINES:
            for code, expressions in ERRORS.items():
                for expr in expressions:
                    with self.subTest(engine=engine, expr=expr):
                        self.case.write_text(probe_template.replace("__EXPR__", expr))
                        result = self.invoke(CLI, "run", "--level", "2", *engine, self.case)
                        self.assertRegex(result.stderr, code + ".*line 3")
                        self.assertEqual((result.returncode, result.stdout), (3 if code == "E005" else 2, ""))
            self.case.write_text("use `std/stats`\nprint(stats.normal_cdf(0.0))\n")
            self.assertEqual(self.good(CLI, "run", "--level", "2", *engine, self.case), ["0.5"])


if __name__ == "__main__":
    unittest.main()
