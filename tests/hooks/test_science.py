"""One replay protocol for hosted numerical modules and their independent oracles."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np
from scipy.integrate import quad, solve_ivp
from scipy.interpolate import PchipInterpolator
from scipy.ndimage import gaussian_filter, generate_binary_structure, label
from scipy.spatial.distance import cdist
from scipy.optimize import brentq, curve_fit, least_squares, minimize, root, rosen, rosen_der
from scipy.sparse import diags
from scipy.sparse.linalg import cg


CLI = Path(sys.argv.pop(1)).resolve()
FIXTURES = Path("tests/language").resolve()
BROWSER = Path("web/test_science.mjs").resolve()
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])


class Replay:
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.case = self.root / "case.prpl"
        self.program = FIXTURES / (self.module + ".prpl")

    def invoke(self, *args):
        return subprocess.run(args, cwd=self.root, text=True, capture_output=True, timeout=100)

    def good(self, *args):
        result = self.invoke(*args)
        self.assertEqual((result.returncode, result.stderr), (0, ""), result.stderr[:400])
        return result.stdout.splitlines()

    def verify(self, lines):
        data = (json.loads(line) for line in lines)
        self.compare(data)
        self.assertEqual(list(data), [])

    def test_numeric(self):
        for engine in ENGINES:
            with self.subTest(engine=engine):
                self.verify(self.good(CLI, "run", "--level", "2", *engine, self.program))

    def test_browser(self):
        self.verify(self.good("node", BROWSER, self.module))

    def test_sanitized(self):
        self.good(CLI, "build", "--level", "2", "--emit-c", self.program, "-o", "main.c")
        self.good("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=address,undefined",
                  "-no-pie", "main.c", "-lm", "-pthread", "-o", "main")
        self.verify(self.good("./main"))

    def test_host_only(self):
        obj = self.root / "probe.o"
        lesson = FIXTURES / "modules" / self.program.name
        result = self.invoke(CLI, "build", "--mcu", "esp32c61", lesson, "-o", obj)
        self.assertIn("E015", result.stderr)
        self.assertIn("std/" + self.module, result.stderr)
        self.assertFalse(obj.exists())
        for expr in self.device:
            self.case.write_text(f"use `std/{self.module}` as api\n@gpu\nfn bad(x: float): float {{ return {expr} }}\n")
            result = self.invoke(CLI, "check", "--level", "3", self.case)
            self.assertIn("E022", result.stderr, expr)
        self.case.write_text("@gpu\nfn good(x: float): float { return x * x }\n")
        self.good(CLI, "check", "--level", "3", self.case)

    def test_repair(self):
        errors = json.loads(self.program.with_suffix(".json").read_text())
        prefix = f"use `std/{self.module}`\nuse `std/math`\n"
        for engine in ENGINES:
            for code, expressions in errors.items():
                for expr in expressions:
                    with self.subTest(engine=engine, expr=expr):
                        self.case.write_text(prefix + "print(" + expr + ")\n")
                        result = self.invoke(CLI, "run", "--level", "2", *engine, self.case)
                        self.assertRegex(result.stderr, code + ".*line 3")
                        self.assertEqual((result.returncode, result.stdout), (3 if code.startswith("E") else 2, ""))
            expr, answer = self.repair
            self.case.write_text(prefix + "print(" + expr + ")\n")
            self.assertEqual(self.good(CLI, "run", "--level", "2", *engine, self.case), [answer])


class Interpolation(Replay, unittest.TestCase):
    module = "interpolate"
    device = ("api.linear([0.0,1.0],[x,x],x)", "api.pchip([0.0,1.0],[x,x],x)")
    repair = ("interpolate.linear([0.0,2.0], [2.0,6.0],1.0)", "4.0")

    def sweep(self, data, x, y, q):
        linear, cubic, knots = next(data), next(data), next(data)
        np.testing.assert_array_equal(knots, y)
        bounds = 5e-13 * max(1, max(abs(value) for value in y))
        np.testing.assert_allclose(linear, np.interp(q, x, y), rtol=0, atol=bounds)
        np.testing.assert_allclose(cubic, PchipInterpolator(x, y)(q), rtol=0, atol=bounds)
        for i, t in enumerate(q):
            j = min(len(x)-1, max(1, np.searchsorted(x, t)))
            for result in (linear, cubic):
                self.assertLessEqual(min(y[j-1:j+1]), result[i])
                self.assertGreaterEqual(max(y[j-1:j+1]), result[i])
                if t in x:
                    self.assertEqual(result[i], y[x.index(t)])

    def compare(self, data):
        x = [0., .125, 1., 2., 4., 5.]
        q = np.arange(321)/64
        for y in ([0., 1., 2., 2., 4., 11.], [9., 3., 2., 2., -4., -7.],
                  [-7., -7., -6., 2., -4., 3.], [0.]*6):
            self.sweep(data, x, y, q)
        self.sweep(data, [0., 5.], [-4., 0.], [5., 0., 2.5, 2.5])
        self.sweep(data, [0., 1., 2.], [0., 2., 3.], [0., .25, .5, 1., 1.5, 2.])
        for answer in (4., 4.75, 0., [], x):
            self.assertEqual(next(data), answer)
        np.testing.assert_array_equal(next(data), q)


class Sparse(Replay, unittest.TestCase):
    module = "sparse"
    device = ("api.csr(1,1,[0],[0],[x]).data[0]",
              "api.matvec(api.csr(1,1,[0],[0],[x]),[x])[0]",
              "api.cg(api.csr(1,1,[0],[0],[x]),[x],0.1,1).solution[0]")
    repair = ("sparse.cg(sparse.csr(1,1,[0],[0],[2.0]),[4.0],0.1,1).solution[0]", "2.0")

    def compare(self, data):
        # Original order determines the last bit after summing repeated entries.
        for value in ([0, 2, 2, 2, 5], [1, 2, 0, 1, 2], [7, -2, 2, 1, 0], [13, 0, 0, 7], [0, 8],
                      [3, 0, 3, 0, 0, 3, 3, 3, 3], [2, 1, 0, 1, 2, 2, 1, 1, 1],
                      [5, 1, 2, 6, -2, -5, 1e16, -1e16, 1], [0, 0], 65537, 0, 1):
            self.assertEqual(next(data), value)
        band = diags([-1., 4., -1.], [-1, 0, 1], shape=(64, 64), format="csr")
        rhs = np.arange(1, 65)/7
        np.testing.assert_allclose(next(data), band @ rhs, rtol=5e-13, atol=5e-13)
        x, iterations, residual = np.asarray(next(data)), next(data), next(data)
        trace = []
        expected, status = cg(band, rhs, M=diags([.25], [0], shape=band.shape),
                              rtol=1e-12, maxiter=64, callback=trace.append)
        self.assertEqual(status, 0)
        self.assertEqual(iterations, len(trace))
        np.testing.assert_allclose(x, expected, rtol=1e-12, atol=1e-12)
        actual = np.linalg.norm(rhs - band @ x)
        self.assertLessEqual(actual, 1e-12*np.linalg.norm(rhs))
        self.assertAlmostEqual(residual, actual, delta=1e-15)
        for value in ([0.]*64, 0, 0.):
            self.assertEqual(next(data), value)


class Spatial(Replay, unittest.TestCase):
    module = "spatial"
    device = ("api.cdist([[x]],[[x]])[0][0]", "api.kdtree([[x]],[[x]]).distances[0]")
    repair = ("spatial.cdist([[0.0,0.0]],[[3.0,4.0]])[0][0]", "5.0")

    def sweep(self, data, points, queries):
        expected = cdist(points, queries)
        np.testing.assert_allclose(next(data), expected, rtol=5e-13, atol=5e-13)
        np.testing.assert_array_equal(next(data), np.argmin(expected, axis=0))
        np.testing.assert_allclose(next(data), expected.min(axis=0), rtol=5e-13, atol=5e-13)

    def compare(self, data):
        self.sweep(data, [[0.], [2.], [7.]], [[3.], [1.], [4.5]])
        self.sweep(data, [[1., 3.]]*4, [[1., 3.], [0., 0.]])
        self.sweep(data, [[0., 0.]], [[3., 4.]])
        for d in (2, 17, 64):
            points = [[(i*37 + j*j + i*j) % 97 / 8 for j in range(d)] for i in range(35)]
            queries = [[(i*11 + j*7 + i*i) % 89 / 8 for j in range(d)] for i in range(19)]
            self.sweep(data, points, queries)
            self.assertEqual(next(data), points[0])
            self.assertEqual(next(data), queries[0])
        np.testing.assert_allclose(next(data), [[5e200, 5e-200]], rtol=5e-13, atol=0)
        self.assertEqual(next(data), [0])
        self.assertEqual(next(data), [0.])


class Images(Replay, unittest.TestCase):
    module = "ndimage"
    device = ("api.gaussian_filter([[x]],1.0,`reflect`)[0][0]",
              "float(api.label([[x]],4).count)")
    repair = ("ndimage.label([[1.0,0.0],[0.0,1.0]],8).count", "1")

    def compare(self, data):
        impulse = np.zeros((13, 15))
        impulse[6, 7] = 1.
        for image in ([[1., 0., 0.], [0., 0., 0.]], [[1., 0., -2.]], [[3.]], [[3., 3.]]*2, impulse):
            for mode in ("reflect", "mirror", "nearest", "wrap", "constant"):
                target = gaussian_filter(image, 1.125, mode=mode)
                np.testing.assert_allclose(next(data), target, rtol=5e-13, atol=5e-13)
            np.testing.assert_array_equal(next(data), image)
        self.assertEqual(next(data), [[1., 2.]])
        islands = [[1, 0, 2, 0, 0], [1, 1, -2, 0, 3], [0, 0, 0, -1, 0]]
        for image in (np.eye(2), [[0., 0.]], islands):
            for connectivity in (1, 2):
                labels, count = label(image, generate_binary_structure(2, connectivity))
                np.testing.assert_array_equal(next(data), labels)
                self.assertEqual(next(data), count)
        self.assertEqual([next(data), next(data)], [1, 1])


class Integration(Replay, unittest.TestCase):
    module = "integrate"
    device = ("api.quad(z=>z,0.0,x,0.1,1).value",
              "api.solve_ivp((t,y)=>y,0.0,x,1.0,0.1,1).values[0]")
    repair = ("integrate.quad(x=>x,0.0,2.0,1.0e-10,32).value", "2.0")

    def area(self, data, f, a, b, expected, points=None):
        value, error, count, calls = (next(data) for _ in range(4))
        reference, _ = quad(f, a, b, points=points, epsabs=1e-12, epsrel=1e-12)
        self.assertAlmostEqual(value, reference, delta=1e-10)
        self.assertAlmostEqual(value, expected, delta=1e-10)
        self.assertGreaterEqual(error, abs(value-expected))
        self.assertLessEqual(error, 1e-11*max(1., abs(value)))
        self.assertEqual(calls, max(0, 30*count-15))
        self.assertEqual(count == 0, a == b)
        if points:
            self.assertGreater(count, 1)

    def trajectory(self, data, a, b, initial, factor):
        times, values = np.asarray(next(data)), np.asarray(next(data))
        steps, attempts, calls = next(data), next(data), next(data)
        self.assertEqual((steps, calls), (len(times)-1, attempts*7))
        self.assertEqual((times[0], times[-1], values[0]), (a, b, initial))
        self.assertTrue(np.all(np.diff(times)*np.sign(b-a) > 0))
        self.assertLessEqual(steps, attempts)
        self.assertLessEqual(attempts, 256)
        if factor:
            self.assertGreater(attempts, steps)
            exact = initial*np.exp(-factor*(times-a))
        else:
            exact = initial + times**2 - a**2
        np.testing.assert_allclose(values, exact, rtol=0, atol=1e-8)
        if a != b:
            ref = solve_ivp(lambda t, y: -factor*y if factor else 2*t, (a, b), [initial],
                            t_eval=times, rtol=1e-12, atol=1e-13)
            self.assertTrue(ref.success)
            np.testing.assert_allclose(values, ref.y[0], rtol=0, atol=1e-8)

    def compare(self, data):
        for a, b in ((0., 1.), (1., 0.), (2., 2.)):
            self.area(data, np.square, a, b, (b**3-a**3)/3)
        self.area(data, np.exp, -2., 3., np.exp(3.)-np.exp(-2.))
        self.area(data, lambda x: abs(x-.3), 0., 1., .29, [.3])
        for case in [(0., 1., 1., 1.), (1., 0., 1., 1.), (0., 3., .5, 0.),
                     (1., 1., 4., 0.), (0., 1., 1., 2.)]:
            self.trajectory(data, *case)


class Optimization(Replay, unittest.TestCase):
    module = "optimize"
    device = ("api.brentq(t=>t,0.0,x,0.1,1).root",
              "api.minimize(p=>p[0],p=>[1.0],[x],[0.0],[1.0],0.1,1).value",
              "api.least_squares(p=>p,[x],0.1,1).cost",
              "api.root(p=>p,[x],0.1,1).cost",
              "api.curve_fit((t,p)=>t,[x],[x],[x],0.1,1).cost")
    repair = ("optimize.brentq(x=>x-1.0,0.0,2.0,1.0e-9,16).root", "1.0")

    def bracket(self, data, f, lo, hi, exact):
        x, y, steps, calls = (next(data) for _ in range(4))
        self.assertAlmostEqual(x, exact, delta=1e-9)
        self.assertAlmostEqual(x, brentq(f, lo, hi, maxiter=256), delta=1e-9)
        self.assertAlmostEqual(y, f(x), delta=1e-14)
        self.assertEqual(calls, steps+2)
        self.assertLessEqual(steps, 128)

    def bounded(self, data, f, grad, initial, bounds, exact):
        x, g = np.asarray(next(data)), np.asarray(next(data))
        value, optimality, steps, calls = (next(data) for _ in range(4))
        reference = minimize(f, initial, method="L-BFGS-B", jac=grad, bounds=bounds,
                             options={"gtol": 1e-10, "ftol": 1e-15})
        self.assertTrue(reference.success)
        np.testing.assert_allclose(x, exact, atol=1e-6, rtol=0)
        np.testing.assert_allclose(x, reference.x, atol=1e-6, rtol=0)
        self.assertAlmostEqual(value, f(x), delta=1e-12)
        np.testing.assert_allclose(g, grad(x), atol=1e-12, rtol=0)
        lo, hi = np.asarray(bounds).T
        np.testing.assert_array_equal(x, np.clip(x, lo, hi))
        projected = np.max(np.abs(x - np.clip(x-g, lo, hi)))
        self.assertAlmostEqual(optimality, projected, delta=1e-14)
        self.assertLessEqual(optimality, 1e-8)
        self.assertLessEqual(steps, 256)
        self.assertGreaterEqual(calls, 2*(steps+1))
        self.assertEqual(calls % 2, 0)

    def fit(self, data, residual, expected, reference, zero=False, count=1):
        x, r = np.asarray(next(data)), np.asarray(next(data))
        cost, optimality, steps, calls = (next(data) for _ in range(4))
        np.testing.assert_allclose(x, expected, atol=1e-6, rtol=0)
        np.testing.assert_allclose(x, reference, atol=1e-6, rtol=0)
        np.testing.assert_allclose(r, residual(x), atol=1e-12, rtol=0)
        self.assertAlmostEqual(cost, r @ r / 2, delta=1e-13)
        self.assertLessEqual(optimality, 1e-9)
        if zero:
            self.assertLessEqual(np.max(np.abs(residual(x))), 1e-9)
        else:
            delta = np.eye(len(x))*1e-5
            jac = np.array([(np.asarray(residual(x+h))-residual(x-h))/2e-5 for h in delta])
            self.assertLessEqual(np.max(np.abs(jac @ r)), 1.01e-9)
        self.assertLessEqual(steps, 128)
        self.assertEqual(calls % count, 0)
        self.assertGreaterEqual(calls//count, 1+steps+2*len(x))
        self.assertLessEqual(calls//count, (steps+1)*(2*len(x)+1))

    def compare(self, data):
        self.bracket(data, lambda x: x*x-2, 1., 2., np.sqrt(2.))
        self.bracket(data, lambda x: x-1, 1., 2., 1.)
        self.bracket(data, lambda x: np.expm1(x)-1., 0., 3., np.log(2.))
        self.bracket(data, lambda x: (x-.2)**3, -1., 1., .2)
        self.bounded(data, lambda x: (x[0]-3)**2, lambda x: [2*(x[0]-3)], [1.], [(0., 2.)], [2.])
        hessian = np.array([[6., 2.], [2., 4.]])
        def grad(x):
            return hessian @ (x - np.array([1., -2.]))
        def bowl(x):
            return (x - np.array([1., -2.])) @ grad(x)/2
        self.bounded(data, bowl, grad, [4., 3.], [(-5., 5.)]*2, [1., -2.])
        self.bounded(data, bowl, grad, [4., 3.], [(0., 0.), (-5., 5.)], [0., -1.5])
        self.bounded(data, rosen, rosen_der, [-1.2, 1.], [(-2., 2.)]*2, [1., 1.])
        def deviation(x):
            return x[0]-np.array([1., 3.])
        self.fit(data, deviation, [2.], least_squares(deviation, [0.]).x)
        for f, initial in [(lambda p: [p[0]+p[1]-3, p[0]-p[1]-1], [0., 0.]),
                           (lambda p: [p[0]**2+p[1]-5, p[1]**2+p[0]-3], [1.5, .5])]:
            self.fit(data, f, [2., 1.], root(f, initial).x, zero=True)
        for model, t, exact, initial in [
                (lambda t, a, b: a*t+b, np.arange(3.), [2., 1.], [0., 0.]),
                (lambda t, a, b: a*np.exp(-b*t), np.array([0., .25, .5, 1., 1.5, 2.]), [2.5, .7], [1., .1])]:
            y = model(t, *exact)
            params, _ = curve_fit(model, t, y, p0=initial)
            self.fit(data, lambda p: model(t, *p)-y, exact, params, count=len(y))
        np.testing.assert_array_equal(next(data), t)
        np.testing.assert_allclose(next(data), y, rtol=1e-14, atol=0)


if __name__ == "__main__":
    unittest.main()
