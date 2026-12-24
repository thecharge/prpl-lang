"""Independent host oracles for the typed array contract."""

from collections import Counter
import hashlib
from fractions import Fraction
from itertools import accumulate
import json
import math
import os
from pathlib import Path
import statistics
import struct
import subprocess
import sys
import tempfile
import unittest


CLI = Path(sys.argv.pop(1)).resolve()
FIXTURE = Path("tests/language/array_shapes.prpl").read_text()
VIEWS = Path("tests/language/array_views.prpl").read_text()
SELECTION = Path("tests/language/array_selection.prpl").read_text()
SEQUENCES = Path("tests/language/array_sequences.prpl").read_text()
WIDTHS = Path("tests/language/array_widths.prpl").read_text()
ARITHMETIC = Path("tests/language/array_arithmetic.prpl").read_text()
ORDER = Path("tests/language/array_order.prpl").read_text()
SQ8 = Path("tests/language/array_sq8.prpl").read_text()
PRODUCTS = Path("tests/language/array_products.prpl").read_text()
REDUCTIONS = Path("tests/language/array_reductions.prpl").read_text()
ODD = Path("tests/language/array_odd.prpl").read_text()
UNITS = Path("tests/language/array_units.prpl").read_text()
SIMULATION = Path("tests/language/simulation.prpl").read_text()
ENGINES = (["--vm"], [], ["--optimize"], ["--backend", "llvm"])


def mixed(seed, index):
    m = (1 << 64) - 1
    state = (seed + (1 + index) * 11400714819323198485) & m
    state = ((state ^ (state >> 30)) * 13787848793156543929) & m
    state = ((state ^ (state >> 27)) * 10723151780598845931) & m
    return state ^ (state >> 31)


def uniform(seed, index):
    return (mixed(seed, index) >> 11) / (1 << 53)


def normal(seed, index):
    u = uniform(seed, 2 * index)
    v = uniform(seed, 2 * index + 1)
    return math.sqrt(-2 * math.log(1 - u)) * math.cos(math.tau * v)


def reference():
    yield [x + y for x, y in zip([1, 2], [3, 4])]
    yield [1, 2] + [3, 4]
    yield []
    yield [[], []]
    yield [[], []]
    row = [1, 2, 3]
    yield [[(scale + 1) * x for x in row] for scale in [2, 3]]
    yield [[10 - scale * x for x in row] for scale in [2, 3]]
    yield [18 // x for x in row]
    yield [2 * x for x in row]
    yield [[[x * y for x in pair] for y in [11, 13, 17]] for pair in [[2, 3], [5, 7]]]
    yield [1, 2]


def view_results():
    rows = [[1, 2, 3], [4, 5, 6]]
    flat = sum(rows, [])
    updated = flat.copy()
    updated[::3], updated[2::3] = [7, 9], [8, 10]
    flipped = [v for col in reversed(list(zip(*rows))) for v in col]
    return "\n".join(["i64 [2, 3] [24, 8] copied", "16 [3, 2] [-8, 24] shared",
                      str(flipped), f"{updated} copied", str(rows), str(flat),
                      f"[0, 8] {[1.5, 2.5] * 3}", "[0, 2] []", ""])


def selection_results():
    rows = [[1, 2, 3], [4, 5, 6]]
    square = [[1, 2], [3, 4]]
    cols = [v for col in zip(*square) for v in col]
    alternating = [x for row in rows for x in row[::-2]]
    positions = [alternating[i] for i in [-1, 1, 2, 1]]
    flags = [True, False, False, True]
    keep = [x for x, flag in zip(alternating, flags) if flag]
    return "\n".join([f"[2, 3] [24, 8] shared {sum(rows, [])}", f"[4] copied {cols}",
                      f"[-8] shared {[2, 3, 5][::-1]}", f"24 shared {rows[1]}",
                      f"[24, -16] {alternating}", f"[4] copied {positions}", f"[2] copied {keep}",
                      f"[0] shared {[5] * 4}", "[2, 0] shared []", "[0] i64 []",
                      f"[3, 2] copied {sum(rows[::-1], [])}", "f64 [0.75, 0.25, 0.75]", ""])


def diagonal_results(x):
    up = [x[i] if j == i + 1 else 0 for i in range(3) for j in range(3)]
    down = [x[::-1][j] if i == j + 1 else 0 for i in range(3) for j in range(3)]
    return up, down


def sequence_results():
    x, y = [4, 5], [0.0, 3.0, 6.0]
    xy = [(i, j) for j in y for i in x]
    ij = [(i, j) for i in x for j in y]
    high = (1 << 63) - 1
    up, down = diagonal_results(x)
    eye = [float(i == j) for i in range(2) for j in range(3)]
    return "\n".join(["[2, 0] [0, 8] f64 []", f"i64 {list(range(5, 0, -2))}", "[]",
                      str(list(range(-high, high, high))), str(list(range(high, -high, -high))),
                      f"{y} {[float(i) for i in range(0, 6, 2)]}", "[3.0] []",
                      "[3, 2] [0, 8] [8, 0] shared shared",
                      f"{[i for i, j in xy]} {[j for i, j in xy]}",
                      "[2, 3] [8, 0] [0, 8] i64 f64", f"{[i for i, j in ij]} {[j for i, j in ij]}",
                      f"[3, 3] {up}", str(down), f"[2, 3] {eye}", f"8 [0, -8] {x[::-1] * 3}",
                      "[0.0, 0.0]", ""])


def width_results():
    rows = [[1, 2, 3], [4, 5, 6]]
    transposed = [v for col in zip(*rows) for v in col]
    stride = struct.calcsize("<i")
    return "\n".join([f"i32 [3, 2] [{stride}, {3 * stride}] {transposed}", "i32 shared [1, 2]",
                      "u8 [2] [1] [1, 1]", "i8 [-128, -128]", "[2] [-32768, 32767]",
                      "[2] [65535]", "[4] 4294967295 [4294967295]", "f32 [2] [4] [0.0, 0.0]",
                      "4 [-4] [8.0, 7.0]", "[3.5, 2.5] [7.0, 8.0]", f"i32 [4] copied {transposed}",
                      "[1, 6]", "[-128]", "[0, 3] [3, 1] []", "[0, 0, 0, 1, 0, 0, 0, 1, 0]",
                      "[1.0, 1.0]", "[-32768, 32767]", "[7.0, 8.0]", ""])


def arithmetic_results():
    x = list(map(float, range(7)))
    squares = [2 * a + a*a + 1 for a in x]
    roots = [math.sqrt(v) for v in squares]
    table = [i*j for i in [2, 3] for j in [4, 5]]
    row = [1, 2, 3]
    paired = [list(pair) for pair in zip(row, reversed(row))]
    return [str(squares), str(roots), f"f32 {roots}", f"[2, 2] {table}",
            str([n-3 for n in row]), str([n**3 for n in row]), str([abs(n-2) for n in row]),
            str([n/2 for n in [3, 5]]), str([min(5, max(2, n)) for n in [1, 3, 7]]),
            "[2] [7, 9]", f"[3, 2] {sum(paired, [])}", f"[3, 4] {sum([p*2 for p in paired], [])}",
            "[4, 10, 4, 15]", "[0.0, 1.0]", "[1.0, -1.0]", None, "[0.0, 1.0]",
            "[true, false, false, false]", "[false, false, true, true]", "[true, false]",
            "[true, false, false]", "[]", "[true]", None, "[0.0, 2.0, 3.0]", "[true, true]",
            "[1.0, 0.0, 0.0, 1.0]", "[]", str(table), "[1, -1]"]


def reduction_results():
    rows = [[1, 2], [3, 4]]
    offset = [1000001.0, 1000003.0]
    lows, highs = [3, 1, 1], [3, 3, 1]
    columns = [list(range(start, start + 6, 2)) for start in (0, 1, 6, 7)]
    scans = [list(accumulate(col)) for col in columns]
    prefixes = [scans[i + j][k] for i in (0, 2) for k in range(3) for j in range(2)]
    results = [
        f"[2] i64 {list(map(sum, zip(*rows)))}",
        f"[2, 2] {[v for row in rows for v in accumulate(row)]}",
        str(rows[1] + list(map(sum, zip(*rows)))),
        f"[] f64 {[statistics.mean([126, 127])]}",
        f"[{126 + 127}] {list(accumulate([126, 127]))}",
        f"{[statistics.pvariance(offset)]} {[statistics.variance(offset)]}",
        str([float(statistics.pstdev([1, 3]))]),
        f"[{lows.index(min(lows))}] [{highs.index(max(highs))}]",
        f"[{min(lows)}] [{max([-4, -2])}]",
        "[0.0, 0.0, 0.0]", "[2.0]", "[1, 1] [0, 0]", "[3.5, 3.5] [0.0, 0.0]",
        "[true] [true]", "[1] [1]", "[false] [true]",
        f"{list(map(sum, columns))} {prefixes}", str(list(map(sum, rows)))]
    return "".join(row + "\n" for row in results)


def ordering_results():
    def indices(seq):
        return sorted(range(len(seq)), key=seq.__getitem__)

    def flatten(rows):
        return [v for row in rows for v in row]

    def by_column(rows, function):
        return flatten(zip(*map(function, zip(*rows))))

    orders = [9, 2, 5]
    tagged = [[3, 5, 1], [1, 5, 2], [1, 0, 3]]
    counts = Counter(flatten(tagged) * 2)
    q1 = [statistics.quantiles(col, n=4, method="inclusive")[0] for col in zip(*tagged)]
    q3 = [statistics.quantiles(row, n=4, method="inclusive")[-1] for row in tagged]
    lines = [
        f"{indices(orders)} {sorted(orders)}", str(orders),
        f"{by_column(tagged, sorted)} {by_column(tagged, indices)}",
        f"{flatten(map(sorted, reversed(tagged)))} {flatten(map(indices, reversed(tagged)))}",
        str([statistics.median([3, 1, 1, 3])]), f"{q1} {q3}", "[0.0]", "[2.0] [9.0]",
        "u8 [2, 4] i64 [1, 2]", f"{sorted(counts)} {[counts[i] for i in sorted(counts)]}",
        "[3, 1, 0, 2] [false, false, true, true]", "[true] [1, 1, 2]", "[3, 0] [] []",
        str(sorted([2**53 + 1, 2**53]))]
    return "".join(row + "\n" for row in lines)


def product_results():
    def dot(left, right):
        return sum(x * y for x, y in zip(left, right, strict=True))

    def square(start):
        return [list(range(i, i + 2)) for i in (start, start + 2)]

    batches = [dot(row, col) for a in (1, 5) for b in (0, 4, 8)
               for row in square(a) for col in zip(*square(b))]
    rows = [[1, 2, 3], [4, 5, 6]]
    results = [
        f"[] i64 {[dot([2, 3], [4, 5])]}", f"[2, 2, 2] {list(range(1, 9))}",
        f"[2, 3, 2, 2] {batches}", str([dot(x, y) for x in rows for y in rows]),
        str([dot(x[::-1], y) for x in rows for y in rows]),
        f"i64 {[2 * 127**2]}", f"f64 {[1.5**2 + 2.5**2]}", str([0.0] * 6),
        "[0, 2, 3]", "[2.0]", "[0.0]"]
    return "".join(row + "\n" for row in results)


class Arrays(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.source = self.root / "main.prpl"

    def invoke(self, *args):
        return subprocess.run(args, cwd=self.root, text=True, capture_output=True,
                              env=dict(os.environ, PRPL_NO_CACHE="1", UBSAN_OPTIONS="halt_on_error=1"),
                              timeout=120)

    def verify(self, source, expected):
        self.source.write_text(source)
        for engine in ENGINES:
            with self.subTest(engine=engine, source=source[:60]):
                r = self.invoke(CLI, "run", *engine, self.source)
                self.assertEqual((r.returncode, r.stdout, r.stderr), (0, expected, ""))

    def test_trailing_axes(self):
        self.verify(FIXTURE, "".join(f"{row}\n" for row in reference()))

    def test_seeded_simulation(self):
        self.source.write_text(SIMULATION)
        expected = [mixed(17, i) >> 32 for i in range(64)]
        digest = hashlib.sha256(struct.pack("<64I", *expected)).hexdigest()
        self.assertEqual(digest, "456a8cd3cb99b89ddf25ef12f7a7a27270ab008b4ca34ea3b992245f02569e22")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                result = self.invoke(CLI, "run", *engine, self.source)
                self.assertEqual(result.returncode, 0, result.stderr)
                words, unit, z, again, tail, head, negative, zero, empty, samples = map(
                    json.loads, result.stdout.splitlines())
                self.assertEqual(words, expected)
                self.assertEqual(head + tail, words)
                self.assertEqual(negative, [mixed(-1, i) >> 32 for i in range(3)])
                self.assertEqual(unit, [uniform(17, i) for i in range(1024)])
                self.assertTrue(all(0 <= v < 1 for v in unit))
                self.assertEqual(zero, [0.0])
                self.assertEqual(empty, [])
                self.assertEqual(len(z), 64)
                self.assertEqual(struct.pack("<64d", *z), struct.pack("<64d", *again))
                self.assertEqual(len(samples), 1024)
                self.assertEqual(samples[:64], z)
                ref = [normal(17, i) for i in range(1024)]
                for sample, expected_sample in zip(samples, ref):
                    self.assertAlmostEqual(sample, expected_sample, delta=2e-14)
                for moment in statistics.fmean, statistics.pvariance:
                    self.assertAlmostEqual(moment(samples), moment(ref), delta=5e-14)

    def test_module_diagnostics(self):
        for module, alias in [("array", ""), ("num", " as num")]:
            prefix = f"use `std/array`{alias}\nlet rng = {module}.default_rng(17)\n"
            for call in ["oops(7)", "default_rng(`bad`)", "uniform(17,0,9)",
                         "normal(rng, 0, true)", "words(rng,1)", "array([`hello`])"]:
                with self.subTest(module=module, call=call):
                    self.source.write_text(prefix + f"print({module}.{call})\n")
                    result = self.invoke(CLI, "check", self.source)
                    self.assertEqual(result.returncode, 3, result.stderr)
                    self.assertIn("E002" if call == "oops(7)" else "E005", result.stderr)
                    self.assertIn("(line 3)", result.stderr)

    def test_sample_range_recovery(self):
        prefix = "use `std/array` as num\nlet rng = num.default_rng(17)\n"
        for bad in ["-1, 3", "0, -1", "9223372036854775807, 1"]:
            self.source.write_text(prefix + f"print(num.uniform(rng, {bad}))\n")
            for engine in ENGINES:
                with self.subTest(engine=engine, bounds=bad):
                    r = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual(r.returncode, 2, r.stderr)
                    self.assertIn("F009", r.stderr)
                    self.assertIn("(line 3)", r.stderr)
        self.verify(prefix + "print(num.words(rng, 1, 2))\n", "[1681194850, 1410165815]\n")

    def test_sanitized_c(self):
        blocks = [VIEWS.split("\n", 1)[1], SELECTION.split("\n", 1)[1],
                  SEQUENCES.split("\n", 1)[1], WIDTHS.split("\n", 1)[1]]
        self.source.write_text("use `std/array` as num\n" + FIXTURE
                               + "".join(f"if true {{\n{b}\n}}\n" for b in blocks))
        for cmd in ([CLI, "build", "--emit-c", self.source, "-o", "main.c"],
                    ["gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=undefined,address",
                     "-no-pie", "main.c", "-lm", "-pthread", "-o", "checked"]):
            result = self.invoke(*cmd)
            self.assertEqual(result.returncode, 0, result.stderr)
        result = self.invoke("./checked")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        self.assertEqual(result.stdout, "".join(f"{row}\n" for row in reference())
                         + view_results() + selection_results() + sequence_results() + width_results())
        probe = Path(__file__).with_name("array_owner.c").resolve()
        build = self.invoke("gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=undefined,address",
                            "-I.", "-no-pie", probe, "-lm", "-pthread", "-o", "owner")
        self.assertEqual(build.returncode, 0, build.stderr)
        run = self.invoke("./owner")
        self.assertEqual((run.returncode, run.stderr), (0, ""))

    def test_selection(self):
        self.verify(SELECTION, selection_results())

    def test_grid_constructors(self):
        self.verify(SEQUENCES, sequence_results())

    def check_arithmetic(self, text):
        rows = text.splitlines()
        expected = arithmetic_results()
        self.assertEqual(len(rows), len(expected))
        for i, line in enumerate(expected):
            if line is not None:
                self.assertEqual(rows[i], line, f"output {i+1}")
        near = math.nextafter(1.0, 0.0), math.nextafter(1.0, 2.0)
        for i, ref in [(15, [1.0, math.e]), (23, list(map(math.log, near)))]:
            values = json.loads(rows[i])
            self.assertEqual(len(values), len(ref))
            for value, reference_value in zip(values, ref):
                self.assertAlmostEqual(value, reference_value, delta=2*math.ulp(reference_value))

    def test_arithmetic(self):
        self.source.write_text(ARITHMETIC)
        for engine in ENGINES:
            with self.subTest(engine=engine):
                result = self.invoke(CLI, "run", *engine, self.source)
                self.assertEqual((result.returncode, result.stderr), (0, ""))
                self.check_arithmetic(result.stdout)
        self.source.write_text(ARITHMETIC + "".join(f.split("\n", 1)[1]
                                                   for f in (REDUCTIONS, ORDER, PRODUCTS)))
        for cmd in ([CLI, "build", "--emit-c", self.source, "-o", "main.c"],
                    ["gcc", "-O1", "-fno-omit-frame-pointer", "-fsanitize=undefined,address",
                     "-no-pie", "main.c", "-lm", "-pthread", "-o", "checked"]):
            result = self.invoke(*cmd)
            self.assertEqual(result.returncode, 0, result.stderr)
        result = self.invoke("./checked")
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        suffix = reduction_results() + ordering_results() + product_results()
        self.assertTrue(result.stdout.endswith(suffix), result.stdout)
        self.check_arithmetic(result.stdout.removesuffix(suffix))

    def test_reductions(self):
        self.verify(REDUCTIONS, reduction_results())

    def test_reduction_rejections(self):
        prefix = "use `std/array` as num\nlet a = num.array([1,2])\n"
        for call, code in [
            ("num.min(num.zeros([0]),0)", "F009"),
            ("num.max(num.zeros([1,0]),1)", "F009"),
            ("num.mean(num.zeros([0]),0)", "F009"),
            ("num.argmin(num.zeros([0]),0)", "F009"),
            ("num.argmax(num.zeros([0]),0)", "F009"),
            ("num.var(a,0,-1)", "F009"),
            ("num.std(a,0,2)", "F009"),
            ("num.sum(a,1)", "F009"),
            ("num.cumsum(a,-1)", "F009"),
            ("num.sum(num.array([9223372036854775807,1]),0)", "F002"),
            ("num.cumsum(num.array([9223372036854775807,1]),0)", "F002"),
            ("num.mean(num.array([9007199254740993]),0)", "F009"),
            ("num.std(a,0,true)", "E005"),
            ("num.mean(a)", "E005"),
        ]:
            self.source.write_text(prefix + f"print({call})\n")
            for engine in ENGINES:
                with self.subTest(call=call, engine=engine):
                    result = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual((result.returncode, result.stdout),
                                     (3 if code.startswith("E") else 2, ""), result.stderr)
                    self.assertIn(code, result.stderr)
                    self.assertIn("(line 3)", result.stderr)
        self.verify(prefix + "print(num.values(num.sum(a,0)))\n", "[3]\n")

    def test_integer_permutations(self):
        source = ["use `std/array` as num"]
        expected = []
        patterns = [[4] * 128, [i % 7 for i in range(129)],
                    [(i % 3) << 40 for i in range(132)],
                    [((i * 13) % 29) - 14 for i in range(127)],
                    [-(1 << 63), (1 << 63) - 1, 0, -1, 256, 255] * 31,
                    [(mixed(41, i) >> 1) - (1 << 62) for i in range(259)]]
        for i, pattern in enumerate(patterns):
            name = f"keys{i}"
            data = f"num.array({pattern})"
            if i == 1:
                data = f"num.astype({data}, `u8`)"
            source.extend([f"let {name} = num.reverse({data}, 0)",
                           f"print(num.values(num.argsort({name},0)), num.values(num.sort({name},0)))",
                           f"let unique{i} = num.unique({name})",
                           f"print(num.values(unique{i}.values), num.values(unique{i}.counts))"])
            keys = pattern[::-1]
            indices = sorted(range(len(keys)), key=keys.__getitem__)
            counts = Counter(keys)
            expected.extend([f"{indices} {sorted(keys)}", f"{sorted(counts)} {[counts[k] for k in sorted(counts)]}"])
        self.verify("\n".join(source) + "\n", "\n".join(expected) + "\n")

    def test_order_and_products(self):
        self.verify(ORDER, ordering_results())
        self.verify(PRODUCTS, product_results())

    def test_order_and_product_errors(self):
        prefix = "use `std/array` as num\nlet a = num.array([1,2])\n"
        for call, code in [
            ("num.quantile(a,-0.01,0)", "F009"),
            ("num.quantile(a,1.1,0)", "F009"),
            ("num.quantile(num.zeros([0]),0.5,0)", "F009"),
            ("num.quantile(num.array([9007199254740993]),0.5,0)", "F009"),
            ("num.sort(a,-1)", "F009"),
            ("num.argsort(a,1)", "F009"),
            ("num.unique(true)", "E005"),
            ("num.quantile(a,true,0)", "E005"),
            ("num.sort(a,true)", "E005"),
            ("num.argsort(a)", "E005"),
            ("num.dot(a,num.array([1]))", "F009"),
            ("num.dot(a,num.array([[1,2]]))", "F009"),
            ("num.dot(a,num.astype(a,`i8`))", "F009"),
            ("num.dot(a,num.array([1,9223372036854775807]))", "F002"),
            ("num.dot(a,num.array([9223372036854775807,1]))", "F002"),
            ("num.matmul(a,a)", "F009"),
            ("num.matmul(num.zeros([1,3]),num.zeros([2,4]))", "F009"),
            ("num.matmul(num.zeros([2,2,2]),num.zeros([3,2,2]))", "F009"),
            ("num.matmul(num.array([[9223372036854775807]]),num.array([[2]]))", "F002"),
            ("num.matmul(a,true)", "E005"),
            ("num.dot(a)", "E005"),
        ]:
            self.source.write_text(prefix + f"print({call})\n")
            for engine in ENGINES:
                with self.subTest(call=call, engine=engine):
                    result = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual((result.returncode, result.stdout),
                                     (3 if code.startswith("E") else 2, ""), result.stderr)
                    self.assertIn(code, result.stderr)
                    self.assertIn("(line 3)", result.stderr)
        self.verify(prefix + "print(num.values(num.dot(a,a)))\n", "[5]\n")

    def test_quantity_reductions(self):
        prefix = "let xs = [1.0<m>, 2.0<m>]\n"
        for invalid in [
            "let distance: float<s> = sum(xs)",
            "let duration: float<s> = mean(xs)",
            "let seconds: float<s> = xs.sum()",
            "print(sum(xs) + 1.0<s>)",
            "print(mean(xs) + 1.0<s>)",
        ]:
            self.source.write_text(prefix + invalid + "\n")
            result = self.invoke(CLI, "check", "--level", "2", self.source)
            self.assertEqual(result.returncode, 3, result.stderr)
            self.assertIn("E012", result.stderr)
            self.assertIn("(line 2)", result.stderr)
        self.source.write_text(UNITS)
        for engine in ENGINES:
            with self.subTest(engine=engine):
                result = self.invoke(CLI, "run", "--level", "2", *engine, self.source)
                self.assertEqual((result.returncode, result.stderr), (0, ""))
                self.assertEqual(result.stdout, "3.0 m 1.5 m 3.0 m\n1.5 s 0.5 s\n2.0\n"
                                 "6.0 m/s 3.0 m/s\n0\n2.0 2.0\n")

    def test_odd_math(self):
        self.source.write_text(ODD)
        for engine in ENGINES:
            with self.subTest(engine=engine):
                result = self.invoke(CLI, "run", "--level", "2", *engine, self.source)
                self.assertEqual((result.returncode, result.stderr), (0, ""))
                self.assertEqual(result.stdout, "true\n" * 14)

    def test_arithmetic_rejection(self):
        prefix = "use `std/array` as num\nlet a = num.array([1,2])\n"
        for call, code in [
            ("num.add(num.full([1],127,`i8`),1)", "F002"),
            ("num.subtract(num.full([1],-128,`i8`),1)", "F002"),
            ("num.power(num.full([1],2,`i8`),7)", "F002"),
            ("num.abs(num.full([1],-128,`i8`))", "F002"),
            ("num.power(a,-1)", "F002"),
            ("num.multiply(a,9223372036854775807)", "F002"),
            ("num.divide(a,0.0)", "F004"),
            ("num.divide(num.array([9007199254740993]),1)", "F009"),
            ("num.add(a,num.ones([2],`u8`))", "F009"),
            ("num.clip(a,5,2)", "F009"),
            ("num.stack(a,num.array([1]),0)", "F009"),
            ("num.concatenate(a,num.array([[1,2]]),0)", "F009"),
            ("num.where([true,false,true],a,0)", "F009"),
            ("num.add(a,1.0)", "E009"),
            ("num.isnan(null)", "E005"),
            ("num.isfinite(num.array([null]))", "E005"),
            ("num.multiply(num.ones([0],`u8`),256)", "F009"),
        ]:
            self.source.write_text(prefix + f"print({call})\n")
            for engine in ENGINES:
                with self.subTest(call=call, engine=engine):
                    result = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual((result.returncode, result.stdout),
                                     (3 if code.startswith("E") else 2, ""), result.stderr)
                    self.assertIn(code, result.stderr)
                    self.assertIn("(line 3)", result.stderr)
        self.verify(prefix + "print(num.values(num.add(a,1)))\n", "[2, 3]\n")

    def test_explicit_widths(self):
        prefix = "use `std/array` as num\n"
        for expression in [
            "num.full([2],128,`i8`)",
            "num.full([0],-129,`i8`)",
            "num.ones([1],`bogus`)",
            "num.astype(num.array([-1]),`u8`)",
            "num.full([2],256,`u8`)",
            "num.full([2],65536,`u16`)",
            "num.full([1],-32769,`i16`)",
            "num.full([1],-2147483649,`i32`)",
            "num.full([1],4294967296,`u32`)",
            "num.astype(num.array([0.1]),`f32`)",
            "num.full([1],1e308,`f32`)",
            "num.assign(num.ones([1],`u8`),[256])",
            "num.view(num.ones([3],`i32`),2,[1],[4])",
            "num.astype(num.zeros([0]),`i32`)",
        ]:
            self.source.write_text(prefix + f"print({expression})\n")
            for engine in ENGINES:
                with self.subTest(engine=engine, expression=expression):
                    result = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual((result.returncode, result.stdout), (2, ""), result.stderr)
                    self.assertIn("F009", result.stderr)
                    self.assertIn("(line 2)", result.stderr)
        self.verify(WIDTHS, width_results())

    def test_interpolation(self):
        cases = [(0.0, 1.0, 7, True), (1.0, -0.5, 31, False), (-1e308, 1e308, 9, True),
                 (1e-310, 2e-310, 3, True), (0.25, 0.75, 2, False)]
        lines = [f"print(num.values(num.linspace({a},{b},{n},{str(end).lower()})))"
                 for a, b, n, end in cases]
        self.source.write_text("use `std/array` as num\n" + "\n".join(lines) + "\n")
        for engine in ENGINES:
            with self.subTest(engine=engine):
                result = self.invoke(CLI, "run", *engine, self.source)
                self.assertEqual(result.returncode, 0, result.stderr)
                rows = result.stdout.splitlines()
                self.assertEqual(len(rows), len(cases))
                for (a, b, n, end), row in zip(cases, rows):
                    values = json.loads(row)
                    self.assertEqual(len(values), n)
                    self.assertEqual(values[0], a)
                    if end:
                        self.assertEqual(values[-1], b)
                    budget = 8 * sys.float_info.epsilon * max(abs(a), abs(b)) + 2 * math.ulp(0.0)
                    for i, value in enumerate(values):
                        t = Fraction(i, n - int(end))
                        exact = Fraction(a) * (1 - t) + Fraction(b) * t
                        self.assertLessEqual(abs(Fraction(value) - exact), Fraction(budget))

    def test_bad_constructor_then_recover(self):
        start = "use `std/array` as num\nuse `std/math`\nlet a = num.array([1,2])\n"
        for expression in [
            "num.arange(1,2,0)",
            "num.arange(-9223372036854775807,9223372036854775807,1)",
            "num.linspace(0.0,5.0,-1,false)",
            "num.meshgrid(a,a,`zz`)",
            "num.meshgrid(num.eye(2,2),a,`xy`)",
            "num.diag(num.eye(2,2),1)",
            "num.diag(a,9223372036854775807)",
            "num.eye(-1,2)",
            "num.zeros([9223372036854775807,2])",
            "num.linspace(0.0, math.exp(1000.0),2,true)",
        ]:
            self.source.write_text(start + f"print({expression})\n")
            for engine in ENGINES:
                with self.subTest(engine=engine, expression=expression):
                    result = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual((result.returncode, result.stdout), (2, ""), result.stderr)
                    self.assertIn("F009", result.stderr)
                    self.assertIn("(line 4)", result.stderr)
        self.verify(start + "print(num.values(num.arange(2, 6, 2)))\n", "[2, 4]\n")

    def test_numeric_views(self):
        self.verify(VIEWS, view_results())
        self.verify("use `std/array` as num\nlet a = num.array([[],[]])\nprint(a.shape, num.values(a))\n",
                    "[2, 0] []\n")

    def test_view_checks_precede_writes(self):
        start = "use `std/array` as num\nlet a = num.array([2,3,5])\n"
        for expression, message in [
            ("num.array([[1],[2,3]])", "shape mismatch"),
            ("num.reshape(a,[2,-1])", "shape mismatch"),
            ("num.reshape(a,[-1,-1])", "shape mismatch"),
            ("num.reshape(num.array([]),[0,-1])", "shape mismatch"),
            ("num.slice(a,0,2,-1,0)", "array view exceeds"),
            ("num.slice(a,0,0,2,9223372036854775807)", "array view exceeds"),
            ("num.slice(a,1,1,2,1)", "array view exceeds"),
            ("num.take(num.array([3,4]),[2])", "array view exceeds"),
            ("num.take(a,[0,-4])", "array view exceeds"),
            ("num.mask(num.array([1,2]),[true])", "shape mismatch"),
            ("num.assign(num.broadcast_to(num.array([5]),[4]),[1,2,3,4])", "may overlap"),
            ("num.array([[1,2],[3]])", "shape mismatch"),
            ("num.view(a, 8, [3], [-8])", "array view exceeds"),
            ("num.view(a, 24, [3], [-8])", "array view exceeds"),
            ("num.view(a, 1, [1], [8])", "array view exceeds"),
            ("num.view(a, 0, [3], [9223372036854775800])", "array view exceeds"),
            ("num.view(a, 0, [9223372036854775807,2], [0,0])", "array view exceeds"),
            ("num.assign(num.view(a, 0, [2,2], [8,8]), [1,2,3,4])", "may overlap"),
            ("num.assign(num.broadcast_to(a,[2,3]),[1,2,3,4,5,6])", "may overlap"),
        ]:
            self.source.write_text(start + f"print({expression})\n")
            for engine in ENGINES:
                with self.subTest(expression=expression, engine=engine):
                    r = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual((r.returncode, r.stdout), (2, ""), r.stderr)
                    self.assertIn("F009", r.stderr)
                    self.assertIn(message, r.stderr)
                    self.assertIn("(line 3)", r.stderr)
        self.verify(start + "print(num.values(num.view(a,16,[3],[-8])))\n", "[5, 3, 2]\n")

    def test_hosted_views_reject_device_compilation(self):
        obj = self.root / "array.o"
        for source in VIEWS, SIMULATION, SELECTION, SEQUENCES, WIDTHS, ARITHMETIC, REDUCTIONS, ORDER, PRODUCTS, SQ8:
            self.source.write_text(source)
            result = self.invoke(CLI, "build", "--mcu", "esp32c61", self.source, "-o", obj)
            self.assertIn("E015", result.stderr)
            self.assertIn("std/array", result.stderr)
            self.assertFalse(obj.exists())
        for expr in ["num.array([x]).offset", "num.default_rng(x).seed",
                     "num.add(num.array([x]),1).offset",
                     "num.subtract(num.array([x]),1).offset",
                     "num.multiply(num.array([x]),1).offset",
                     "num.divide(num.array([x]),1).offset",
                     "num.power(num.array([x]),1).offset",
                     "num.sum(num.array([x]),0).offset",
                     "num.mean(num.array([x]),0).offset",
                     "num.var(num.array([x]),0,0).offset",
                     "num.std(num.array([x]),0,0).offset",
                     "num.min(num.array([x]),0).offset",
                     "num.max(num.array([x]),0).offset",
                     "num.argmin(num.array([x]),0).offset",
                     "num.argmax(num.array([x]),0).offset",
                     "num.cumsum(num.array([x]),0).offset",
                     "num.quantile(num.array([x]),0.5,0).offset",
                     "num.sort(num.array([x]),0).offset",
                     "num.argsort(num.array([x]),0).offset",
                     "num.unique(num.array([x])).counts.offset",
                     "len(num.quantize_sq8([float(x)],0.0,1.0))",
                     "num.dot(num.array([x]),num.array([x])).offset",
                     "num.matmul(num.array([[x]]),num.array([[x]])).offset",
                     "num.sqrt(num.array([x])).offset",
                     "num.abs(num.array([x])).offset",
                     "num.cos(num.array([x])).offset",
                     "num.sin(num.array([x])).offset",
                     "num.exp(num.array([x])).offset",
                     "num.log(num.array([x])).offset",
                     "num.clip(num.array([x]),0,1).offset",
                     "num.where([true],x,x).offset",
                     "num.stack(num.array([x]),num.array([x]),0).offset",
                     "num.concatenate(num.array([x]),num.array([x]),0).offset",
                     "len(num.isnan(num.array([x])))",
                     "len(num.isfinite(num.array([x])))",
                     "num.ones([x],`u8`).offset", "num.full([1],x,`i8`).offset",
                     "num.astype(num.array([x]),`i32`).offset", "num.zeros_like(num.array([x])).offset",
                     "num.asarray(num.array([x])).offset", "num.transpose(num.array([[x]])).offset",
                     "num.zeros([x]).offset", "num.arange(0,x,1).offset", "num.eye(1,x).offset",
                     "num.diag(num.array([x]),0).offset", "num.linspace(0.0,1.0,x,false).offset",
                     "num.meshgrid(num.array([x]),num.array([x]),`ij`).x.offset",
                     "num.ravel(num.array([x])).offset", "num.reshape(num.array([x]),[1]).offset",
                     "num.take(num.array([x]),[0]).offset", "num.mask(num.array([x]),[true]).offset",
                     "num.slice(num.array([x]),0,0,1,1).offset", "num.broadcast_to(num.array([x]),[3]).offset",
                     "num.words({seed: x}, 0, 1)[0]", "int(num.uniform({seed: x}, 0, 1)[0])",
                     "int(num.normal({seed: x}, 0, 1)[0])"]:
            with self.subTest(expr=expr):
                self.source.write_text("use `std/array` as num\n@gpu\nfn bad(x: int): int { return " + expr + " }\n")
                result = self.invoke(CLI, "check", "--level", "3", self.source)
                self.assertIn("E022", result.stderr)

    def test_reject_then_recover(self):
        for source, code, reason in [
            ("let x: int[2,2] = [[1,2],[3]]", "E005", "Row 2"),
            ("let x: int[N,N] = [[1,2,3],[4,5,6]]", "E005", "Axis 1"),
            ("let x: int[1] = [`bad`]", "E005", "elements of type int"),
            ("let x: int[18446744073709551616] = []", "E001", "too large"),
            ("fn f(x: int[N]): int[N] { return [1,2] }", "E005", "requires N"),
            ("let mut x: int[2] = [1,2]\nx = [1]", "E005", "Axis 0"),
            ("let x: int[2] = [1,2]\nlet y: float[2] = [1.0,2.0]\nprint(x+y)",
             "E005", "common numeric type"),
            ("let x: float<m>[1] = [1.0<m>]\nlet y: float<s>[1] = [1.0<s>]\nprint(x+y)",
             "E012", "physical units"),
        ]:
            with self.subTest(source=source):
                self.source.write_text(source + "\n")
                result = self.invoke(CLI, "check", self.source)
                self.assertEqual(result.returncode, 3, result.stderr)
                self.assertIn(code, result.stderr)
                self.assertIn(reason, result.stderr)
        self.verify("let a: int[N] = [1,2]\nlet b: int[0x2] = a\nprint(b+a)\n", "[2, 4]\n")

    def test_dynamic_faults(self):
        dynamic = ("fn pair(x: int[N], y: int[N]): int { return 7 }\n"
                   "let xs: int[] = [1,2]\nlet ys: int[] = [3]\n"
                   "let x: int[N] = xs\nlet y: int[N] = ys\nprint(pair(x,y))\n")
        for source, code, line in [
            ("let xs: int[] = [1,2]\nlet x: int[3] = xs\n", "F009", 2),
            (dynamic, "F009", 1),
            ("let x: int[1] = [9223372036854775807]\nprint(x+1)\n", "F002", 2),
            ("let x: int[2] = [1,2]\nprint(x/0)\n", "F004", 2),
        ]:
            self.source.write_text(source)
            for engine in ENGINES:
                with self.subTest(engine=engine, source=source[:40]):
                    result = self.invoke(CLI, "run", *engine, self.source)
                    self.assertEqual(result.returncode, 2, result.stderr)
                    self.assertEqual(result.stdout, "")
                    self.assertIn(code, result.stderr)
                    self.assertIn(f"(line {line})", result.stderr)
        self.verify(dynamic.replace("[3]", "[3,4]"), "7\n")


if __name__ == "__main__":
    unittest.main()
