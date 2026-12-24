"""Mutation, aliasing and evaluation order cases for the type review."""
import test_engine_contracts as engines
from test_compiler_cycles import Packages


class Mutable(Packages):
    def test_nested_argument_mutation(self):
        source = """fn bump(mut n: int): int {
    n += 1
    return n
}
fn add(mut n: int, b: int) { n += b }
fn late(b: int, mut n: int) { n += b }
fn display(a: int, b: int) { print(a, b) }
let mut n = 1
add(n, bump(n))
print(n)
n = 1
add(mut n, bump(mut n))
print(n)
n = 1
late(bump(n), n)
print(n)
n = 1
display(n, bump(n))
print(n)
print(bump(n), bump(n), n)
"""
        result = "4\n4\n4\n1 2\n2\n3 4 4\n"
        self.verify(source, result)
        self.providers(source, result)

    def test_argument_fault(self):
        source = """fn bump(mut n: int): int {
    n += 1
    return n
}
fn add(a: int, b: int): int { return a+b }
fn run(n: int) {
    let mut x = 1
    defer print(`after={x}`)
    print(add(div(1,n), bump(x)))
}
run(0)
"""
        self.verify(source, "after=1\n", error="F004", line=9)
        self.providers(source, "after=1\n", "F004: division by zero (line 9)\n")

    def test_piped_mutation(self):
        source = """fn bump(mut n: int): int {
    n += 1
    return n
}
fn add(b: int, mut n: int) { n += b }
let mut n = 1
print(n |> bump)
print(n)
2 |> add(mut n)
print(n)
3 |> add(n)
print(n)
"""
        result = "2\n2\n4\n7\n"
        self.verify(source, result)
        self.providers(source, result)
        self.reject("""fn both(mut n: int, mut m: int) { n += 1
    m += 2 }
let mut n = 1
n |> both(mut n)
""", "E003")
        self.reject("""fn bump(mut n: int) { n += 1 }
let n = 1
n |> bump
""", "E003")

    def test_ordered_snapshots(self):
        source = """fn bump(mut n: int): int {
    n += 1
    return n
}
fn update(mut n: int[]): int {
    n[0] += 1
    return n[0]
}
fn display(old: int[], fresh: int) { print(old, fresh) }
let mut n = 1
print(n - bump(n))
print(n)
let mut xs = [1]
display(xs, update(xs))
print(xs)
print(xs, update(xs))
print(xs)
print(xs.push(update(xs)))
print(xs)
"""
        result = "-1\n2\n[1] 2\n[2]\n[2] 3\n[3]\n[3, 4]\n[4]\n"
        self.verify(source, result)
        self.providers(source, result)
        self.sanitize(source, result)

    def test_self_update(self):
        source = """fn change(mut xs: int[]): int {
    xs[0] += 1
    return xs[0]
}
fn bump(mut n: int): int {
    n += 1
    return n
}
let mut n = 1
let mut xs = [1]
xs = xs.push(change(xs))
print(xs)
print(bump(n) - n)
print(n)
print([xs, [change(xs)]])
print({xs: xs, value: change(xs)})
print(xs)
"""
        result = "[1, 2]\n0\n2\n[[1, 2], [2]]\n{ xs: [2, 2], value: 3 }\n[3, 2]\n"
        self.verify(source, result)
        self.providers(source, result)
        self.sanitize(source, result)

    def test_spread_order(self):
        source = """fn bump(mut n: int[]): int {
    n[0] += 1
    return n[0]
}
let mut xs = [1]
print(...[xs], bump(xs))
print(...[], ...xs, ...[2, 3], ...[])
print(...[])
print(xs)
"""
        result = "[1] 2\n2 2 3\n\n[2]\n"
        self.verify(source, result)
        self.providers(source, result)
        self.sanitize(source, result)

    def test_generator_parameters(self):
        for call in ("", "let mut n = 0\nlet s = source(n)\n", "let mut n = 0\nprint(collect(source(mut n)))\n"):
            program = "fn source(mut x: int): yield int {\n    x += 2\n    yield x\n}\n" + call
            errors = self.check_error(program, "E003", ("main.prpl", 1))
            self.assertIn("generator", errors[0]["message"])
            self.assertIn("value parameter", errors[0]["fix"])
            self.assertIn("shared handle", errors[0]["fix"])
        self.verify("""fn source(x: int): yield int { yield x + 2 }
let mut n = 0
let s = source(n)
n = 8
print(collect(s))
print(collect(s))
print(n)
""", "[2]\n[2]\n8\n")

    def test_duplicate_writes(self):
        target = """fn change(mut x: int, mut y: int) {
    x += 2
    y += 3
}
"""
        local = target + "let mut n = 1\n"
        for first in ("n", "mut n"):
            for second in ("n", "mut n"):
                with self.subTest(first=first, second=second):
                    source = local + f"change({first}, {second})\n"
                    errors = self.check_error(source, "E003", ("main.prpl", 6))
                    self.assertIn("twice", errors[0]["message"])
        self.check_error(target + "fn forward(mut n: int) { change(n, mut n) }\n",
                         "E003", ("main.prpl", 5))
        self.verify(local + "let mut other = n\nchange(n, mut other)\nprint(n, other)\n", "3 4\n")

    def test_kernel_arguments(self):
        prefix = """use `std/gpu`
@gpu
@allow_mutation(`write the two outputs`)
fn scale(i: int, mut x: float[], mut y: float[]) {
    x[i] = 2.0
    y[i] = 3.0
}
@allow_mutation(`store the output`)
let mut y = [1.0]
"""
        for call in ["gpu.run(scale, 1, mut y, y)", "let result = gpu.dispatch(`auto`, scale, 1, y, mut y)"]:
            with self.subTest(call=call):
                self.source.write_text(prefix + call + "\n")
                result = self.invoke(engines.CLI, "check", "--level", "3", self.source, status=3)
                self.assertIn("E003", result.stderr)
                self.assertIn("twice", result.stderr)

    def test_snapshot(self):
        self.verify("""fn update(mut xs: int[], before: int[]) {
    xs[0] += 1
    print(before[0], xs[0])
}
let mut numbers = [1]
update(numbers, numbers)
print(numbers)
""", "1 2\n[2]\n")

    def test_marker_package(self):
        self.write("pkg.toml", self.manifest("app", {"counter": "./vendor/counter"}))
        self.write("vendor/counter/pkg.toml", self.manifest("counter"))
        self.write("vendor/counter/lib.prpl", "export fn inc(mut r: int) { r += 1 }\n")
        prefix = "use `counter`\n"
        self.reject(prefix + "let x = 1\ncounter.inc(x)\n", "E003")
        initial = prefix + "let mut x=1\ncounter.inc( mut x )\ncounter.inc(x)\nprint(x)\n"
        self.source.write_text(initial)
        self.invoke(engines.CLI, "fmt", self.source)
        formatted = self.source.read_text()
        self.assertIn("counter.inc(mut x)", formatted)
        self.invoke(engines.CLI, "fmt", "--check", self.source)
        self.assertEqual(self.source.read_text(), formatted)
        self.verify(formatted, "3\n")

    def test_invariant(self):
        source = """fn set(mut n: int) { n += 1 }
let mut x: int? = 0
if x != null { set(mut x) }
"""
        self.check_error(source, "E005", ("main.prpl", 3))
        self.verify(source.replace("mut n: int", "mut n: int?").replace("n += 1", "n = 2")
                    + "print(x)\n", "2\n")
        self.reject("""fn set(mut n: int) { n += 1 }
let mut x = 1
if true {
    let x = 2
    set(mut x)
}
""", "E003")

    def test_rest(self):
        self.verify("""fn add(mut n: int, ...xs: int[]) {
    for x in xs { n += x }
}
let mut n = 1
add(n)
add(mut n, 2, ...[3, 4], 5)
print(n)
""", "15\n")

    def test_effects(self):
        self.verify("""fn mark(n: int): int {
    print(n)
    return n + 1
}
fn add(mut n: int, step: int = mark(n), extra: int? = mark(step)) {
    n += step + (extra or 0)
}
let mut n = 1
add(n)
print(n)
add(mut n, 4, null)
print(n)
add(n, mark(2), mark(3))
print(n)
""", "1\n2\n6\n10\n2\n3\n17\n")

    def test_require_binding(self):
        for decl, argument in (
            ("let r = 1", "r"), ("let r = 1", "mut r"), ("", "1"),
            ("let mut r = 1", "r + 1"), ("let mut row = { n: 1 }", "row.n"),
            ("let mut xs = [1]", "xs[0]"), ("fn value(): int { return 1 }", "value()"),
        ):
            with self.subTest(argument=argument):
                self.reject(f"fn inc(mut n: int) {{ n += 1 }}\n{decl}\ninc({argument})\n", "E003")
        for arg in ("xs", "mut xs", "[1]"):
            with self.subTest(arg=arg):
                self.reject(f"fn f(mut ys: int[]) {{ ys[0] = 9 }}\nlet xs = [1]\nf({arg})\n", "E003")
        for expr in ("show(mut n)", "print(mut n)", "f(mut n)"):
            with self.subTest(expr=expr):
                self.reject(f"fn show(x: int) {{ print(x) }}\nlet f = a => a\nlet mut n = 1\n{expr}\n", "E003")
        for typ in ("int(0, 3)", "text"):
            initial = "`x`" if typ == "text" else "0"
            self.reject(f"fn set(mut n: int) {{ n = 9 }}\nlet mut r: {typ} = {initial}\nset(r)\n", "E005")

    def test_record(self):
        source = """type Counter = { n: int }
type Alias = Counter
fn set(mut row: Counter) { row.n = 99 }
fn bump(mut row: Counter) { row.n += 1 }
fn forward(mut item: Counter) {
    set(item)
    bump(item)
}
let mut row: Counter = { n: 2 }
let copy = row
forward(row)
print(row.n, copy.n)
let mut item: Alias = row
bump(item)
print(item.n, row.n)
"""
        self.verify(source, "100 2\n101 100\n")
        self.providers(source, "100 2\n101 100\n")
        self.sanitize(source, "100 2\n101 100\n")

    def test_nested_and_return(self):
        source = """type Row = { part: { n: int }, a: int[] }
fn bump(mut r: Row): int {
    r.part.n += 1
    r.a[0] += 5
    return r.part.n + r.a[0]
}
let mut row: Row = { part: { n: 1 }, a: [5, 6] }
let other = row
let sum = bump(row)
print(sum, row.part.n, row.a[0], other.part.n, other.a[0])
"""
        self.verify(source, "12 2 10 1 5\n")
        self.sanitize(source, "12 2 10 1 5\n")

    def test_marker_forwarding(self):
        source = """fn change(mut xs: int[], mut n: int) {
    xs[0] = n
    n += 1
}
fn outer(mut ys: int[], mut base: int) {
    change(mut ys, base)
    change(ys, mut base)
}
let mut xs = [0]
let alias = xs
let mut n = 7
outer(mut xs, mut n)
print(xs[0], alias[0], n)
"""
        self.verify(source, "8 0 9\n")
        self.providers(source, "8 0 9\n")

    def test_optional_tail(self):
        self.verify("""fn inc(mut n: int, step: int = 1) { n += step }
let mut n = 3
inc(n)
inc(n, 2)
print(n)
""", "6\n")

    def test_shadow(self):
        self.verify("""fn bump(mut n: int) {
    n += 1
    if true {
        let mut n = 8
        n += 1
        print(n)
    }
    n += 1
}
let mut n = 1
bump(n)
print(n)
""", "9\n3\n")
