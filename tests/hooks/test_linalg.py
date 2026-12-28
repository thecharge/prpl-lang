"""Independent NumPy checks for hosted dense linear algebra."""

from fractions import Fraction
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np

from prpl_assets import asset_text



CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language").resolve()
BROWSER = Path("web/test_linalg.mjs").resolve()
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])
ERRORS = json.loads((FIXTURES / "linalg.json").read_text())


EPS = np.finfo(float).eps
ONES = np.ones(8)
HILBERT = 1 / (1 + np.add.outer(np.arange(8), np.arange(8)))
TALL = np.array([[1., 1.], [2., 3.], [-4., 1.]])
RANK_ONE = np.array([[1., 2.], [2., 4.], [3., 6.]])
REPEATED = np.eye(3) * 2 + np.ones((3, 3))
EMPTY = np.zeros((2, 3))
BASE = np.array([[3., 0.], [4., -1.]])
ZERO_COLUMN = np.array([[0., 1.], [0., 2.], [0., -1.]])


def maxabs(x):
    return np.max(np.abs(x))


def check_solution_input(a, x, b):
    if a.ndim != 2 or b.shape != x.shape or b.shape != (len(a),) or a.shape[1] != len(x):
        raise ValueError("invalid solve dimensions")
    if not all(np.all(np.isfinite(v)) for v in (a, x, b)):
        raise ValueError("nonfinite solve output or input")


def qualify_solution(a, x, b):
    """Reject an out-of-contract result before comparing provider speeds."""
    check_solution_input(a, x, b)
    # Use exact binary fractions so tolerance arithmetic cannot overflow to infinity.
    matrix = [[Fraction(float(v)) for v in row] for row in a]
    solution = [Fraction(float(v)) for v in x]
    target = [Fraction(float(v)) for v in b]
    bound = max(sum(map(abs, row)) for row in matrix) * max(map(abs, solution)) + max(map(abs, target))
    residual = max(abs(sum(u*v for u, v in zip(row, solution, strict=True)) - y)
                   for row, y in zip(matrix, target, strict=True))
    if residual > Fraction(32, 2**52) * bound:
        raise ValueError("solve residual exceeds the binary64 bound")
    return float(residual / bound) if bound else 0.0


class Linear(unittest.TestCase):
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

    def solve(self, a, x, b):
        qualify_solution(a, x, b)

    def test_accelerated_candidate(self):
        # Exercise the same gate used by every execution engine on the real LAPACK output.
        a = np.array([[0., 2.], [3., 1.]])
        b = np.array([4., 7.])
        single = np.linalg.solve(a.astype(np.float32), b.astype(np.float32))
        self.assertEqual(single.dtype, np.float32)
        with self.assertRaisesRegex(ValueError, "residual"):
            qualify_solution(a, single.astype(float), b)
        with self.assertRaisesRegex(ValueError, "nonfinite"):
            qualify_solution(a, np.array([np.nan, 2.]), b)
        with self.assertRaisesRegex(ValueError, "residual"):
            qualify_solution(np.eye(2)*1e308, np.array([2., 2.]), np.full(2, 1e308))
        self.assertEqual(qualify_solution(a, np.zeros(2), np.zeros(2)), 0.)
        print("binary64 relative residual", qualify_solution(a, np.linalg.solve(a, b), b))

    def check_qr(self, a, q, r):
        eps = 128 * EPS * max(a.shape)
        k = min(a.shape)
        self.assertEqual(q.shape, (len(a), k))
        self.assertEqual(r.shape, (k, a.shape[1]))
        np.testing.assert_array_equal(np.tril(r, -1), 0)
        self.assertLessEqual(maxabs(q @ r - a), eps * maxabs(a))
        self.assertLessEqual(maxabs(q.T @ q - np.eye(k)), eps)

    def compare(self, lines):
        data = (np.asarray(json.loads(line), dtype=float) for line in lines)
        x, a, b = next(data), next(data), next(data)
        np.testing.assert_array_equal(a, [[0., 2.], [1., 3.]])
        np.testing.assert_array_equal(b, [4., 7.])
        np.testing.assert_array_equal(x, [1., 2.])
        self.solve(a, x, b)
        self.solve(HILBERT, next(data), ONES)
        for expected in (-1., -10., 0., 1.):
            np.testing.assert_allclose(next(data), expected, atol=0, rtol=2e-12)
        for expected in (0., 5e150, 5e-300, 5e-324):
            np.testing.assert_allclose(next(data), expected, atol=1e-323, rtol=2e-14)
        for a in (np.array([[4., 2.], [2., 2.]]), HILBERT):
            lower = next(data)
            self.assertEqual(lower.shape, a.shape)
            self.assertTrue(np.all(np.diag(lower) > 0))
            np.testing.assert_array_equal(np.triu(lower, 1), 0)
            self.assertLessEqual(maxabs(lower @ lower.T - a), 64 * EPS * len(a) * maxabs(a))
        for a in (np.triu(np.ones((2, 2))), TALL, TALL.T, ZERO_COLUMN, RANK_ONE,
                  HILBERT, np.zeros((1, 1))):
            self.check_qr(a, next(data), next(data))
        for a in (np.diag([3., -2.]), TALL, TALL.T, RANK_ONE, REPEATED, HILBERT,
                  EMPTY, np.array([[-5.]]), BASE*1e180, BASE*1e-180, np.diag([1., 1e-18])):
            self.check_svd(a, data)
        for a, b in ((np.ones((1, 2)), [2.]), (TALL, [1., -2., 3.]), (TALL.T, [1., -2.]),
                     (RANK_ONE, [1., -2., 3.]), (EMPTY, [1., -2.])):
            self.check_fit(a, np.array(b), data)
        for a in (np.eye(2), REPEATED, HILBERT, np.array([[0., -2.], [-2., 0.]]),
                  np.zeros((1, 1)), np.array([[-5.]])):
            self.check_eigen(a, data)
        np.testing.assert_array_equal(next(data), TALL)
        np.testing.assert_array_equal(next(data), REPEATED)
        self.assertIsNone(next(data, None))

    def sweeps(self, data):
        count = next(data).item()
        self.assertTrue(count.is_integer() and 1 <= count <= 64)

    def check_svd(self, a, data):
        u, s, vt = next(data), next(data), next(data)
        k = min(a.shape)
        self.assertEqual(u.shape, (a.shape[0], k))
        self.assertEqual(s.shape, (k,))
        self.assertEqual(vt.shape, (k, a.shape[1]))
        self.assertTrue(np.all(s >= 0) and np.all(np.diff(s) <= 0))
        values = np.linalg.svd(a, compute_uv=False)
        rank = np.count_nonzero(values > values[0] * EPS * max(a.shape))
        self.assertEqual(next(data), rank)
        self.assertEqual(np.count_nonzero(s), rank)
        self.sweeps(data)
        eps = 256 * EPS * max(a.shape)
        self.assertLessEqual(maxabs(u.T @ u - np.eye(k)), eps)
        self.assertLessEqual(maxabs(vt @ vt.T - np.eye(k)), eps)
        self.assertLessEqual(maxabs(s - values), eps * values[0])
        self.assertLessEqual(maxabs((u * s) @ vt - a), eps * values[0])

    def check_fit(self, a, b, data):
        x, residual, rank = next(data), next(data), next(data)
        self.sweeps(data)
        ref, _, keep, _ = np.linalg.lstsq(a, b, rcond=EPS * max(a.shape))
        self.assertEqual(keep, rank)
        np.testing.assert_allclose(x, ref, rtol=2e-11, atol=2e-11)
        np.testing.assert_allclose(residual, np.linalg.norm(a @ ref - b), rtol=2e-11, atol=2e-11)
        null_rows = np.linalg.svd(a, full_matrices=True)[2][keep:]
        np.testing.assert_allclose(null_rows @ x, 0, atol=2e-11)

    def check_eigen(self, a, data):
        values, vectors = next(data), next(data)
        self.sweeps(data)
        self.assertTrue(np.all(np.diff(values) >= 0))
        reference, basis = np.linalg.eigh(a)
        eps = 256 * EPS * len(a)
        self.assertLessEqual(maxabs(values - reference), eps * maxabs(reference))
        self.assertLessEqual(maxabs(vectors.T @ vectors - np.eye(len(a))), eps)
        self.assertLessEqual(maxabs((vectors * values) @ vectors.T - a), eps * maxabs(reference))
        for value in reference:
            group = np.abs(reference - value) < 1e-13
            if np.count_nonzero(group) > 1:
                projection = vectors[:, group] @ vectors[:, group].T
                target = basis[:, group] @ basis[:, group].T
                self.assertLessEqual(maxabs(projection - target), 2e-12)

    def test_numeric(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.compare(self.good(CLI, "run", "--level", "2", *engine, FIXTURES / "linalg.prpl"))

    def test_browser(self):
        self.compare(self.good("node", BROWSER))

    def test_sanitized(self):
        self.good(CLI, "build", "--level", "2", "--emit-c", FIXTURES / "linalg.prpl", "-o", "main.c")
        self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                  "-no-pie", "main.c", "-lm", "-pthread", "-o", "main")
        self.compare(self.good("./main"))

    def test_host_only(self):
        obj = self.root / "dense.o"
        result = self.invoke(CLI, "build", "--mcu", "esp32c61", FIXTURES / "modules/linalg.prpl", "-o", obj)
        self.assertIn("E015", result.stderr)
        self.assertIn("std/linalg", result.stderr)
        self.assertFalse(obj.exists())
        gpu_template = asset_text("hooks/test_linalg/gpu_reject_template.prpl")
        for expr in ("la.svd([[x]]).s[0]", "la.qr([[x]]).r[0][0]", "la.norm([x])",
                     "la.solve([[x]], [x])[0]", "la.det([[x]])", "la.cholesky([[x]])[0][0]",
                     "la.eigh([[x]]).values[0]", "la.lstsq([[x]], [x]).residual"):
            self.case.write_text(gpu_template.replace("__EXPR__", expr))
            result = self.invoke(CLI, "check", "--level", "3", self.case)
            self.assertIn("E022", result.stderr, expr)
        self.case.write_text("@gpu\nfn good(x: float): float { return x * x }\n")
        self.good(CLI, "check", "--level", "3", self.case)

    def test_repair(self):
        probe_template = asset_text("hooks/test_linalg/expr_probe_template.prpl")
        for engine in ENGINES:
            for code, expressions in ERRORS.items():
                for expr in expressions:
                    with self.subTest(engine=engine, expr=expr):
                        self.case.write_text(probe_template.replace("__EXPR__", expr))
                        result = self.invoke(CLI, "run", "--level", "2", *engine, self.case)
                        self.assertRegex(result.stderr, code + ".*line 3")
                        self.assertEqual((result.returncode, result.stdout), (3 if code == "E005" else 2, ""))
            self.case.write_text("use `std/linalg`\nprint(linalg.solve([[2.0]], [2.0]))\n")
            self.assertEqual(self.good(CLI, "run", "--level", "2", *engine, self.case), ["[1.0]"])


if __name__ == "__main__":
    unittest.main()
