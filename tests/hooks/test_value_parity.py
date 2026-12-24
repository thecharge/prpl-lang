"""Independent expectations for repeated values, boundaries and rendering in B11."""
from pathlib import Path
import sys
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()

LAST = 9223372036854775807
FINAL = f"""for i in {LAST - 2}..={LAST} {{ print(i) }}
for i in {LAST}..={LAST} {{ print(i) }}
for i in {LAST}..={LAST - 1} {{ print(`empty`) }}
for i in {LAST}..{LAST} {{ print(`empty`) }}
for i in {LAST}..={LAST} {{ skip }}
for i in {LAST - 1}..={LAST} {{ print(i)
    stop
}}
print(`done`)
"""
FINAL_OUTPUT = "".join(f"{LAST - n}\n" for n in (2, 1, 0, 0, 1)) + "done\n"


class Ranges(engines.Engines):
    def test_limit(self):
        self.verify(FINAL, FINAL_OUTPUT)
        self.sanitize(FINAL, FINAL_OUTPUT)

    def test_collected(self):
        program = f"""fn last(n: int): int[] {{
    return for i in n - 2..=n {{ yield i }}
}}
fn suspended(n: int): yield int {{
    for i in n - 2..=n {{
        if i == n - 1 {{ skip }}
        yield i
    }}
}}
print(last({LAST}))
print(collect(suspended({LAST})))
let upper = {LAST}
print(for i in upper..=upper {{ yield i }})
print(for i in upper..=upper - 1 {{ yield i }})
print(for i in upper - 1..=upper {{ yield false }})
"""
        output = f"{list(range(LAST - 2, LAST + 1))}\n[{LAST - 2}, {LAST}]\n[{LAST}]\n[]\n[false, false]\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_cap(self):
        program = f"""let top = {LAST}
let a = for i in top - 4..=top cap 2 {{ yield i }}
let b = for i in top..=top cap 1 {{ yield i }}
let c = for i in top..=top - 1 cap 1 {{ yield i }}
let d = for i in top - 2..=top cap 1 {{
    if i == top - 1 {{ stop }}
    yield i
}}
print(a, b, c, d)
"""
        output = f"{list(range(LAST - 4, LAST + 1))} [{LAST}] [] [{LAST - 2}]\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_bound_order(self):
        self.verify("""fn bound(n: int): int {
    print(n)
    return n
}
for i in bound(2)..=bound(3) { print(i) }
for i in bound(4)..bound(6) { print(i) }
""", "2\n3\n2\n3\n4\n6\n4\n5\n")

    def test_large_span(self):
        # The number of values does not fit in i64. A break must not count them.
        self.verify(f"""for i in -{LAST}..={LAST} {{
    print(i)
    stop
}}
""", f"-{LAST}\n")


class Streams(engines.Engines):
    def test_source_fault(self):
        source = """fn values(): yield int {
    defer print(`close source`)
    for i in 0..3 {
        yield div(1,1-i)
    }
}
fn consume(): int {
    defer print(`done`)
    let iter = values()
    for n in iter { print(n) }
    return 0
}
print(consume())
"""
        result = "1\nclose source\ndone\n"
        self.verify(source, result, error="F004", line=4)
        self.providers(source, result, "F004: division by zero (line 4)\n")
        nested = """fn values(): yield int {
    defer print(`closed inner`)
    for i in 0..3 { yield i }
}
fn expanded(): yield int {
    defer print(`closed outer`)
    for x in values() { yield div(1,x) }
}
fn run(): int {
    defer print(`done`)
    print(collect(expanded()))
    return 0
}
print(run())
"""
        result = "closed inner\nclosed outer\ndone\n"
        self.verify(nested, result, error="F004", line=7)
        self.providers(nested, result, "F004: division by zero (line 7)\n")

    def test_source_stops_on_fault(self):
        template = """fn numbers(a: int, b: int): yield int {
    defer print(`close`)
    yield a
    let x = EXPR
    defer print(`too late`)
    yield x
}
fn display() {
    defer print(`done`)
    for k in numbers(A, B) { print(k) }
}
display()
"""
        overflow = "F002: whole-number overflow"
        division = "F004: division by zero"
        maximum = 9223372036854775807
        for expr, a, b, fault in (
            ("div(a, b)", 1, 0, division),
            ("a % b", 1, 0, division),
            ("a + b", maximum, 1, overflow),
            ("a - b", -maximum, 2, overflow),
            ("a * b", maximum, 2, overflow),
            ("[a][b]", 1, 3, "F003: index 3 out of bounds for length 1"),
        ):
            with self.subTest(expr=expr):
                source = template.replace("EXPR", expr).replace("A, B", f"{a}, {b}")
                result = f"{a}\nclose\ndone\n"
                self.verify(source, result, error=fault[:4], line=4)
                error = fault + " (line 4)\n"
                self.providers(source, result, error)
                if expr in ("div(a, b)", "a * b", "[a][b]"):
                    self.sanitize(source, result, error=error)

    def test_failing_cleanup(self):
        for suffix, invocation in (
            ("yield int", "for value in numbers(1, DIVISOR) { print(value) }"),
            ("int", "print(numbers(1, DIVISOR))"),
        ):
            step = "yield" if suffix == "yield int" else "return"
            template = f"""fn other(n: int) {{
    print(`other`)
    print([1][n])
}}
fn numbers(a: int, b: int): {suffix} {{
    defer print(`close`)
    defer other(2)
    {step} div(a,b)
}}
fn display() {{
    defer print(`done`)
    {invocation}
}}
display()
"""
            for divisor in (0, 1):
                with self.subTest(result=suffix, divisor=divisor):
                    source = template.replace("DIVISOR", str(divisor))
                    if divisor:
                        message = "F003: index 2 out of bounds for length 1"
                        line = 3
                    else:
                        message = "F004: division by zero"
                        line = 8
                    prefix = "1\n" if step == "yield" and divisor else ""
                    result = prefix + "other\nclose\ndone\n"
                    self.verify(source, result, error=message[:4], line=line)
                    error = f"{message} (line {line})\n"
                    self.providers(source, result, error)
                    self.sanitize(source, result, error=error)

    def test_local_defer_on_each_read(self):
        source = """fn values(): yield text {
    for i in 0..3 {
        let local = `item{i}`
        defer print(`closed {local}`)
        yield local
    }
}
let src = values()
print(collect(take(src,1)))
print(collect(src))
"""
        result = ('closed item0\n["item0"]\nclosed item0\nclosed item1\n'
                  'closed item2\n["item0", "item1", "item2"]\n')
        self.verify(source, result)
        self.sanitize(source, result)
        self.providers(source, result)

    def test_nested_cleanup(self):
        source = """fn inner(): yield int {
    defer print(`inner`)
    yield 1
    yield 2
}
fn outer(): yield int {
    defer print(`outer`)
    for i in inner() {
        defer print(`item {i}`)
        yield i
    }
}
print(collect(take(outer(), 1)))
"""
        result = "item 1\ninner\nouter\n[1]\n"
        self.verify(source, result)
        self.sanitize(source, result)
        self.providers(source, result)

    def test_generator_exits(self):
        self.verify("""fn values(): yield int {
    defer print(`finish`)
    for i in 0..5 {
        defer print(`outer {i}`)
        if i == 1 { defer print(`skip`)
            skip }
        if i == 3 { defer print(`stop`)
            stop }
        if i == 0 { defer print(`zero`)
            yield -1 }
        yield i
    }
}
print(collect(values()))
""", "zero\nouter 0\nskip\nouter 1\nouter 2\nstop\nouter 3\nfinish\n[-1, 0, 2]\n")
        self.verify("""fn values(): yield int {
    let mut i = 0
    for i < 3 {
        defer print(`end {i}`)
        i += 1
        yield i
    }
}
print(collect(values()))
""", "end 1\nend 2\nend 3\n[1, 2, 3]\n")

    def test_parameter_setup_on_first_pull(self):
        self.verify("""fn mark(): int {
    print(`default`)
    return 3
}
fn values(n: int = mark()): yield int {
    yield n
}
let src = values()
print(`saved`)
print(collect(src))
print(collect(src))
print(collect(values(4)))
""", "saved\ndefault\n[3]\ndefault\n[3]\n[4]\n")
        self.verify("""type Point = { x: int, y: int }
fn values({x,y}: Point, b: int = x+y): yield int {
    yield b
    yield x
    yield y
}
let src = values({x:1,y:2})
print(collect(src))
print(collect(src))
""", "[3, 1, 2]\n[3, 1, 2]\n")

    def test_shadowed_frame_values(self):
        source = """fn values(a: int): yield int {
    let b = a + 1
    defer print(`end {b}`)
    if a > 0 {
        let b = a + 2
        defer print(`inside {b}`)
        yield b
    }
    yield b
}
print(collect(values(1)))
"""
        result = "inside 3\nend 2\n[3, 2]\n"
        self.verify(source, result)
        self.sanitize(source, result)
        self.providers(source, result)
        self.verify("""fn points(): yield int {
    for i in 0..2 {
        defer print(`out {i}`)
        for i in 2..4 {
            yield i
        }
        yield i
    }
}
print(collect(points()))
""", "out 0\nout 1\n[2, 3, 0, 2, 3, 1]\n")
        self.verify("""fn points(i: int): yield int {
    if i == 1 {
        let i = i+1
        yield i
    }
    yield i
}
print(collect(points(1)))
""", "[2, 1]\n")
        self.verify("""fn values(a: int): yield int {
    let b = a + 1
    if a > 0 {
        let b = b + 1
        let vec = for b in 0..3 { yield b }
        yield b + vec.sum()
    }
    yield b
}
print(collect(values(1)))
""", "[6, 2]\n")

    def test_iteration_patterns(self):
        self.verify("""fn points(): yield int {
    for {x, y} in [{x: 1, y: 2}, {x: 3, y: 4}] {
        yield x + y
    }
}
print(collect(points()))
""", "[3, 7]\n")
        self.verify("""fn nums(): yield int {
    for [a,b] in [[1,2], [3,4]] { yield a + b }
}
print(collect(nums()))
""", "[3, 7]\n")
        self.verify("""let mut total = 0
for [a, b] in [[1,2], [3,4]] {
    total += a + b
}
print(total)
print(for {x,y} in [{x:2,y:3}, {x:4,y:5}] cap 2 { yield x + y })
""", "10\n[5, 9]\n")
        self.verify("""print(for [a,b] in [[1,2],[3,4]] cap 2 { yield a+b })
""", "[3, 7]\n")

    def test_saved_arguments(self):
        self.verify("""fn mark(): int {
    print(`default`)
    return 3
}
fn values(a: text(1,2), n: int = mark()): yield int {
    yield n
}
fn run(t: text) {
    let src = values(t)
    print(`saved`)
    print(collect(src))
}
run(`long`)
""", "saved\n", error="F005", line=5)
        self.verify("""fn numbers(first: int, ...xs: int[]): yield int {
    yield first
    for x in xs { yield x }
}
let src = numbers(1, 2, 3)
print(collect(src))
print(collect(src))
print(collect(numbers(4)))
print(collect(numbers(5, ...[6, 7])))
""", "[1, 2, 3]\n[1, 2, 3]\n[4]\n[5, 6, 7]\n")
        self.verify("""fn values(a: int[]): yield int {
    yield a[0]
}
let mut xs = [1,2]
let s = values(xs)
xs[0] = 9
print(collect(s))
print(collect(s))
print(xs)
""", "[1]\n[1]\n[9, 2]\n")

    def test_unused(self):
        self.verify("""fn values(): yield int {
    defer print(`close`)
    print(`start`)
    yield 42
}
let saved = values()
let unused = take(saved, 2)
print(`end`)
""", "end\n")

    def test_item_type(self):
        self.reject("""fn values(): yield int { yield 1 }
for n in values() { print(1 / n) }
""", "E009")

    def test_fault_cleanup(self):
        source = """fn values(): yield int {
    defer print(`closed`)
    for i in 0..3 { yield i }
}
fn consume(): int {
    defer print(`done`)
    let iter = values()
    %s
    return 0
}
print(consume())
"""
        for statement in (
            "for n in iter { print(div(1, n)) }",
            "print(collect(map(iter, n => div(1, n))))",
        ):
            with self.subTest(statement=statement):
                self.verify(source % statement, "closed\ndone\n", error="F004", line=8)

    def test_writers(self):
        program = """type Row = { id: int }
fn rows(): yield Row {
    defer print(`close`)
    for i in 1..3 {
        print(i)
        yield { id: i }
    }
}
let saved = rows()
write_csv(take(saved, 1), `one.csv`) or exit `CSV failed`
write_json(saved, `all.json`) or exit `JSON failed`
write_jsonl(saved, `all.jsonl`) or exit `JSONL failed`
write_tsv(saved, `all.tsv`) or exit `TSV failed`
write_psv(saved, `all.psv`) or exit `PSV failed`
print(collect(saved).len)
"""
        output = "1\nclose\n" + "1\n2\nclose\n" * 5 + "2\n"
        self.verify(program, output)
        self.sanitize(program, output)
        self.assertEqual((self.work / "one.csv").read_text().splitlines(), ["id", "1"])
        for suffix in ("tsv", "psv"):
            self.assertEqual((self.work / f"all.{suffix}").read_text().splitlines(), ["id", "1", "2"])

    def test_return(self):
        self.verify("""fn values(): yield int {
    defer print(`closed`)
    for i in 1..5 { yield i }
}
fn first(): int {
    let iter = values()
    for i in iter { return i }
    return -1
}
print(first())
""", "closed\n1\n")

    def test_consumers(self):
        program = """fn seq(): yield int {
    defer print(`close`)
    for i in 1..5 {
        print(`emit{i}`)
        yield i
    }
}
let s = seq()
print(`start`)
print(collect(take(s, 0)))
print(collect(take(s, 2)))
print(collect(s))
print(collect(s))
print(`end`)
"""
        full = "emit1\nemit2\nemit3\nemit4\nclose\n[1, 2, 3, 4]\n"
        output = "start\n[]\nemit1\nemit2\nclose\n[1, 2]\n" + full * 2 + "end\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_partial(self):
        program = """fn numbers(): yield int {
    defer print(`closed`)
    for i in 0..5 { yield i }
}
let s = numbers()
for item in s {
    print(item)
    if item == 1 { stop }
}
print(collect(s))
print(collect(s))
"""
        output = "0\n1\nclosed\n" + "closed\n[0, 1, 2, 3, 4]\n" * 2
        self.verify(program, output)
        self.sanitize(program, output)

    def test_derived(self):
        self.verify("""fn values(x: int): yield int {
    for i in 0..5 { yield i + x }
}
let s = values(2)
let a = s |> filter(n => n % 2 == 0) |> take(2)
let b = s |> map(n => n + 4)
print(collect(a))
print(collect(b))
print(collect(a))
print(collect(s))
""", "[2, 4]\n[6, 7, 8, 9, 10]\n[2, 4]\n[2, 3, 4, 5, 6]\n")

    def test_nested(self):
        program = """fn inner(n: int): yield int {
    defer print(`inner`)
    for i in 0..3 { yield n + i }
}
fn outer(n: int): yield int {
    defer print(`outer`)
    let s = inner(n)
    for i in s { yield i }
    for j in s { yield j }
}
let items = outer(10)
print(collect(take(items, 1)))
print(collect(items))
"""
        output = "inner\nouter\n[10]\ninner\ninner\nouter\n[10, 11, 12, 10, 11, 12]\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_exhaustion(self):
        self.verify("""fn none(): yield int {
    print(`empty`)
    for i in 2..2 { yield i }
}
let s = none()
print(collect(s))
print(collect(s))
""", "empty\n[]\n" * 2)


class Records(engines.Engines):
    def test_text_keys(self):
        program = """let r = { a: 10, inner: { n: 7 }, b: `x` }
print(r[`a`], r[`missing`], r[`b`], r[`inner`][`n`])
let key = `b`
print([r][0][key])
print(r[``], r[`N`], r[`A`])
"""
        self.verify(program, "10 null x 7\nx\nnull null null\n")
        self.sanitize(program, "10 null x 7\nx\nnull null null\n")

    def test_index_error(self):
        self.verify("let a = [1]\nlet n = 2\nprint(a[n])\n", "", error="F003", line=3)


class Rendering(engines.Engines):
    def test_validation(self):
        self.verify("""print(`w` as int)
print(5.2 as float(1.0, 2.0))
print(`a` as bool)
""", "ValidationError(expected int)\nValidationError(must be from 1 to 2)\nValidationError(expected bool)\n")

    def test_plain_numbers(self):
        self.verify("""print(1e16)
print([0.1, 1.0, -0.0, 1.0000000000000002, 1e-8, -1.7e18])
""", "10000000000000000.0\n[0.1, 1.0, 0.0, 1.0000000000000002, 0.00000001, -1700000000000000000.0]\n")

    def test_json_numbers(self):
        program = """use `std/json`
print(json.format([0.1, 1.0, -0.0, 0.00001, 1e-6, -8e-7, 1e15, 1e16, -1.7e18]))
print(json.format([1.0000000000000002, 5e-324, 1.7976931348623157e308]))
"""
        result = ("[0.1,1.0,-0.0,0.00001,1e-6,-8e-7,1000000000000000.0,1e+16,-1.7e+18]\n"
                  "[1.0000000000000002,5e-324,1.7976931348623157e+308]\n")
        self.verify(program, result)
        self.sanitize(program, result)


class Tables(engines.Engines):
    def test_initial_mark(self):
        (self.work / "input.csv").write_bytes(
            "\ufeffname,id\r\nAda,1\r\nBo\ufeffb,2\r\n".encode())
        self.verify("""type Row = { id: int, name: text }
let rows = read(`input.csv`) as Row[] or exit `missing rows`
for r in rows { print(r.id, r.name) }
""", "1 Ada\n2 Bo\ufeffb\n")

    def test_quoted_header(self):
        (self.work / "input.csv").write_bytes(
            '\ufeff"id","name"\r\n12,"B, C"\r\n23,"D""E"\r\n'.encode())
        program = """type Row = { name: text, id: int }
let data = read(`input.csv`)
let rows = data as Row[] or exit `missing data`
print(rows[0].name, rows[1].name, rows[1].id)
"""
        self.verify(program, 'B, C D"E 23\n')
        self.sanitize(program, 'B, C D"E 23\n')

    def test_later_header(self):
        (self.work / "input.csv").write_text("id,\ufeffname\n1,Ada\n")
        self.verify("""type Row = { id: int, name: text }
let data = read(`input.csv`)
let rows = data as Row[]
print(rows is ValidationError)
""", "true\n")


class Expressions(engines.Engines):
    def test_depth(self):
        for command in [("check",), ("fmt",), ("fmt", "--check"), ("fmt", "--stdout")]:
            with self.subTest(command=command):
                source = "// long chain\nlet x=1" + "+1" * 20000 + "\n"
                self.source.write_text(source)
                proc = self.invoke(engines.CLI, *command, self.source, status=3)
                self.assertIn("E001", proc.stderr)
                self.assertIn("nesting depth", proc.stderr)
                self.assertIn("(line 2)", proc.stderr)
                self.assertEqual(self.source.read_text(), source)
                self.assertEqual(proc.stdout, "")

    def test_legal_chain(self):
        self.verify("print(1" + " + 1" * 64 + ")\n", "65\n")


class Repeat(engines.Engines):
    def test_providers(self):
        self.providers("print(`é🪴`.repeat(3))\nprint(`x`.repeat(100_001).len)\n",
                       "é🪴é🪴é🪴\n100001\n")
        self.providers("let n = 9223372036854775807\nprint(`ab`.repeat(n).len)\n",
                       "", "F008: string buffer overflow (line 2)\n")

    def test_exact_content(self):
        program = """let ascii = `ab`.repeat(1_000_000)
let unicode = `é🪴`.repeat(100_001)
print(ascii.len)
print(ascii.ends_with(`abab`))
print(unicode.len)
print(unicode.ends_with(`é🪴é🪴`))
print(`é🪴`.repeat(3))
print(`ab`.repeat(0).len)
print(`ab`.repeat(-1).len)
print(``.repeat(9223372036854775807).len)
"""
        expected = "2000000\ntrue\n200002\ntrue\né🪴é🪴é🪴\n0\n0\n0\n"
        self.verify(program, expected)
        self.sanitize(program, expected)

    def test_charge_before_allocation_and_recover(self):
        program = """use `std/mem`
let small = mem.limit(8<KB>) { return `ab`.repeat(1_000_000).len } or -1
let large = mem.limit(3<MB>) { return `ab`.repeat(1_000_000).len } or -1
let bytes = mem.limit(8<KB>) { return `🪴`.repeat(3000).len } or -1
let again = mem.limit(8<KB>) { return `é`.repeat(100).len } or -1
print(small)
print(large)
print(bytes)
print(again)
"""
        expected = "-1\n2000000\n-1\n100\n"
        self.verify(program, expected)
        self.sanitize(program, expected)

    def test_overflow_before_allocation(self):
        for count in (1 << 31, LAST):
            self.verify(
                f"let n = {count}\nprint(`ab`.repeat(n).len)\n", "", "F008", 2,
            )


class Budget(engines.Engines):
    def test_collection_size_and_unwind(self):
        program = """use `std/mem`
let size = mem.limit(1<MB>) {
    let mut xs: int[] = []
    for i in 0..20000 { xs = xs.push(i) }
    return xs.len
} or -1
print(size)
let second = mem.limit(1<MB>) {
    let xs = for i in 0..20000 { yield i * 3 }
    return xs.len
} or -1
print(second)
let fail = mem.limit(1<KB>) {
    let mut xs: int[] = []
    for i in 0..20000 { xs = xs.push(i) }
    return xs.len
} or -1
print(fail)
let again = mem.limit(1<MB>) {
    let xs = for i in 0..20000 { yield i }
    return xs.len
} or -1
print(again)
"""
        output = "20000\n20000\n-1\n20000\n"
        self.verify(program, output)
        self.sanitize(program, output)


if __name__ == "__main__":
    unittest.main()
