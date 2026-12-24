"""Independent expectations for the December type review and its runtime paths."""
import unittest
from pathlib import Path
import sys
import test_engine_contracts as engines
from test_compiler_cycles import Packages
from mutable_arguments import Mutable

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Collectors(engines.Engines):
    def test_wave_exit(self):
        for cap in (1, 2, 4):
            for end in (0, 4, 5, 7):
                with self.subTest(cap=cap, end=end):
                    program = """let result = for i in 0..12 cap CAP {
    if i == END { stop }
    if i == 2 { skip }
    yield i
}
print(result)
""".replace("CAP", str(cap)).replace("END", str(end))
                    self.verify(program, str([i for i in range(end) if i != 2]) + "\n")

    def test_wave_cleanup(self):
        program = """let xs = for i in 0..8 cap 2 {
    defer print(`cleanup {i}`)
    if i == 1 { skip }
    if i == 3 { stop }
    for j in 0..4 {
        if j == 2 { stop }
        yield 10 * i + j
    }
}
print(xs)
"""
        wanted = "cleanup 0\ncleanup 1\ncleanup 2\ncleanup 3\n[0, 1, 20, 21]\n"
        self.verify(program, wanted)
        self.sanitize(program, wanted, ordered=True)
        self.verify(program + "print([0][2])\n", wanted, "F003", 11)

    def test_statement_yields(self):
        self.verify("""let result = for i in 0..2 {
    for j in 0..2 { yield i * 10 + j }
}
print(result)
let empty = for i in 0..0 {
    for j in [1, 2] { yield i + j }
}
print(empty)
let pairs = for i in [3, 5] {
    let own = for k in 0..2 { yield i + k }
    for x in own { yield x * 2 }
}
print(pairs)
""", "[0, 1, 10, 11]\n[]\n[6, 8, 10, 12]\n")

    def test_while_yields(self):
        self.verify("""let result = for i in 0..2 {
    let mut j = 0
    for j < 2 {
        yield i * 10 + j
        j += 1
    }
}
print(result)
""", "[0, 1, 10, 11]\n")

    def test_generator_isolation(self):
        self.verify("""fn numbers(): yield int {
    for i in 0..2 {
        let own = for j in 0..2 { yield i * 10 + j }
        for item in own { yield item + 1 }
    }
}
let result = for n in numbers() { yield n * 2 }
print(result)
""", "[2, 4, 22, 24]\n")


class Aliases(engines.Engines):
    def test_isolated_scalar(self):
        for ty, value, expected in (("int", "42", "42"), ("float", "2.5", "2.5"),
                                    ("text", "`key`", "key"), ("bool", "true", "true")):
            with self.subTest(ty=ty):
                program = f"""fn identity(v: Label): {ty} {{ return v }}
type Label = Alias
type Alias = {ty}
print(identity({value}))
"""
                self.verify(program, expected+"\n")

    def test_scalars(self):
        for declarations in (True, False):
            with self.subTest(declarations_first=declarations):
                types = """type UserId = int
type Count = UserId
type Price = float
type Label = text
type Choice = bool
"""
                functions = """fn next(x: Count): UserId { return x + 1 }
fn twice(x: Price): Price { return x * 2.0 }
fn hi(s: Label): Label { return `hi ` + s }
fn choose(x: Choice): Choice { return !x }
"""
                self.verify((types+functions if declarations else functions+types) + """
print(next(41))
print(twice(1.25))
print(hi(`Ada`))
print(choose(false))
""", "42\n2.5\nhi Ada\ntrue\n")

    def test_range(self):
        head = """type Count = Small
type Small = int(0, 9)
fn checked(x: Count): Count { return x }
fn number(x: int): int { return x }
"""
        self.verify(head + "print(checked(number(9)))\n", "9\n")
        self.verify(head + "print(checked(number(10)))\n", "", "F005:", 3)


class ValueRules(engines.Engines):
    """Examples from the language decisions, with independent expected results."""

    def test_elementwise(self):
        for shape in ("int[]", "int[2]"):
            with self.subTest(shape=shape):
                self.verify(f"""let left: {shape} = [1, 2]
let right: {shape} = [3, 4]
print(left + right)
print(right - left)
print(left * right)
print([...left, ...right])
""", "[4, 6]\n[2, 2]\n[3, 8]\n[1, 2, 3, 4]\n")

    def test_present(self):
        head = """fn matches(x: int?): bool {
    return x != null && x == 1
}
"""
        self.verify(head + "print(matches(null))\nprint(matches(1))\nprint(matches(0))\n",
                    "false\ntrue\nfalse\n")
        for op in ("==", "!=", "<"):
            with self.subTest(op=op):
                self.reject(f"fn bad(x: int?): bool {{ return x {op} 1 }}\n", "E005")

    def test_context(self):
        self.reject("let xs = [1, true]\n", "E005")
        self.verify("""fn size(params: list<any>): int { return len(params) }
let xs: any[] = [1, true]
print(len(xs))
print(size([`id`, `namespace`, 42]))
""", "2\n3\n")

    def test_recovery(self):
        self.reject("let bad = write(`out`, `row`) or `rejected`\n", "E005")
        self.assertFalse((self.work / "out").exists())
        self.verify("""fn number(word: text): int { return word as int or -1 }
print(number(`42`))
print(number(`bad`))
""", "42\n-1\n")

    def test_marker(self):
        grammar = (engines.ROOT / "tests/grammar/SPEC.md").read_text()
        example = grammar.split("**S-VAL-5**", 1)[1].split("**S-VAL-6**", 1)[0]
        self.verify(example.split("```prpl\n", 1)[1].split("```", 1)[0], "5\n")
        head = "fn inc(mut x: int) { x += 1 }\nlet r = 3\n"
        for arg in ("r", "mut r", "3"):
            with self.subTest(arg=arg):
                self.reject(head + f"inc({arg})\n", "E003")


class DataRules(engines.Engines):
    def test_shadow_initializers(self):
        program = """let x = 1
if true {
  let x = x + 1
  print(x)
}
print(x)
fn f(a: int): int {
    let b = a + 1
    if a > 0 {
        let b = b + 1
        print(b)
    }
    return b
}
print(f(1))
"""
        result = "2\n1\n3\n2\n"
        self.verify(program, result)
        self.sanitize(program, result)
        self.verify("""fn f(a: int): int {
    let b = a + 1
    if a > 0 {
        let b = b + 1
        return b
    }
    return b
}
print(f(1))
""", "3\n")

    def test_scopes(self):
        self.reject("let a = 1\nlet a = 2\nprint(a)\n", "E014")
        self.verify("""let a = 1
if true {
    let a = 2
    print(a)
}
print(a)
""", "2\n1\n")


class Operands(engines.Engines):
    def test_other_disjoint_types(self):
        for pair in ("1 == true", "false != 0", "1 == [1]", "[false] != [1]",
                     "[1] == `1`", "{ n: 1 } != false", "true == 1d"):
            with self.subTest(expr=pair):
                self.reject(f"print({pair})\n", "E005")
        self.verify("print(true != false)\nprint([1] == [2])\nprint([1, 2] != [1])\n",
                    "true\nfalse\ntrue\n")

    def test_incompatible_equality(self):
        for number in ("1", "1.0", "1d", "false"):
            for op in ("==", "!="):
                for left, right in [(number, "`1`"), ("`1`", number)]:
                    with self.subTest(left=left, op=op, right=right):
                        self.reject(f"print({left} {op} {right})\n", "E005")
        self.reject("fn bad(x: int, y: text): bool { return x == y }\n", "E005")
        self.reject("fn bad(x: {s: text}): bool { return 1 != x.s }\n", "E005")
        self.verify("""fn same(x: text?): bool {
    if null == x { return false }
    return x == `1`
}
print(same(`1`))
print(same(null))
print(1 == (`1` as int or 0))
print(2 != (`1` as int or 0))
""", "true\nfalse\ntrue\ntrue\n")

    def test_text_numbers(self):
        for expr in ("s + 1", "1 + s"):
            for param, value in [("s: text", "s"), ("r: {s: text}", "r.s")]:
                with self.subTest(expr=expr, param=param):
                    body = expr.replace("s", value)
                    self.reject(f"fn bad({param}): text {{ return {body} }}\n", "E005")
        self.verify("let n = 1\nprint(`a` + `{n}`)\nprint(`{n}` + `a`)\n", "a1\n1a\n")

    def test_join(self):
        source = """fn join(a: text, b: text): text { return a + b }
print(`a` + `b`)
print(join(``, `é`))
print(join(`🪴`, ``))
print(join(`🪴`, `é`))
print(join(``, ``).len)
"""
        expected = "ab\né\n🪴\n🪴é\n0\n"
        self.verify(source, expected)
        self.providers(source, expected)
        self.sanitize(source, expected)


class MapReads(engines.Engines):
    head = """use `std/map`
let m = map.set(map.new(), `ok`, 12)
"""

    def test_unchecked(self):
        for expr in ("map.get(m, `missing`) + 1", "1 + map.get(m, `ok`)",
                     "map.get(m, `k`) == `x`", "map.get(m, `k`) != 0"):
            with self.subTest(expr=expr):
                self.reject(self.head + f"print({expr})\n", "E005")
        self.reject(self.head + "let x = map.get(m, `ok`)\nprint(x + 1)\n", "E005")

    def test_default_and_guards(self):
        source = self.head + """print((map.get(m, `ok`) or 0) + 1)
print((map.get(m, `missing`) or 2) + 1)
let n = map.get(m, `ok`)
if n != null { print(n + 1) }
print(map.get(m, `missing`) == null)
"""
        self.verify(source, "13\n3\n13\ntrue\n")

    def test_runtime_null(self):
        source = self.head + """fn dynamic(x: any): any { return x }
print(dynamic(map.get(m, `missing`)) + 1)
"""
        self.verify(source, "", "F003", 4)


class ReturnValues(engines.Engines):
    def test_returning_patterns(self):
        prefix = "enum E { A, B }\nfn choose(x: E): int {\n"
        def body(branches):
            return prefix + branches + "\n}\n"
        first = "if x is E.A { return 1 }"
        last = "if x is E.B { return 2 }"
        self.reject(body(first), "E008")
        self.reject(body(first + "\nif x is E.B { print(2) }"), "E007")
        for separator in ("\n", " else "):
            with self.subTest(separator=separator):
                source = body(first + separator + last) + "print(choose(E.A))\nprint(choose(E.B))\n"
                self.verify(source, "1\n2\n")

    def test_integer_null(self):
        for body in ("return null", "if ok { return 1 } else { return null }",
                     "return ok ? 1 : null"):
            with self.subTest(body=body):
                self.reject(f"fn bad(ok: bool): int {{ {body} }}\n", "E005")
        for body in ("", "if ok { return 1 }", "if x is int { return x }"):
            with self.subTest(body=body):
                self.reject(f"fn bad(ok: bool, x: int?): int {{ {body} }}\n", "E007")
        self.verify("""fn find(ok: bool): int? {
    if ok { return 7 }
    return null
}
print(find(true) or -1)
print(find(false) or -1)
""", "7\n-1\n")


class Totals(engines.Engines):
    def test_checked_boundaries(self):
        source = """let top = 9223372036854775807
let bottom = -9223372036854775807 - 1
print(sum([top, -1, 1]))
print([bottom, 1, -1].sum())
let packed = for i in 0..4 { yield i }
print(sum(packed))
print(packed.sum())
"""
        expected = "9223372036854775807\n-9223372036854775808\n6\n6\n"
        self.verify(source, expected)
        self.providers(source, expected)
        self.sanitize(source, expected)

    def test_first_overflow(self):
        for expr in ("[9223372036854775807, 1]", "[-9223372036854775807 - 1, -1]",
                     "for i in 0..2 { yield 9223372036854775807 - i }"):
            for call in ("sum(xs)", "xs.sum()"):
                with self.subTest(expr=expr, call=call):
                    program = f"let xs = {expr}\nprint(`start`)\nprint({call})\nprint(`after`)\n"
                    self.verify(program, "start\n", "F002", 3)


class Callbacks(engines.Engines):
    head = "fn ap(f: fn(int): int): int { return f(4) }\n"

    def test_bad_result(self):
        for call in ("ap(x => `s`)", "ap(x => { return `s` })", "ap(x => null)",
                     "ap(x => { if x == 0 { return x }\nreturn `s` })",
                     "ap(x => { if x > 0 { return x } })", "ap(x => { print(x) })"):
            with self.subTest(call=call):
                self.reject(self.head + f"print({call})\n", "E005")
        for value in ("fn bad(n: int): text { return `oops` }", "let bad = x => `s`",
                      "let bad: fn(int): int = x => `s`", "let bad = x => { return `s` }"):
            with self.subTest(value=value):
                self.reject(self.head + value + "\nprint(ap(bad))\n", "E005")

    def test_bad_inputs(self):
        for expr in ("ap(() => 1)", "ap((x, y) => 1)", "ap((x: text) => 1)",
                     "ap(x => x + `oops`)", "ap(x => { return `oops` + x })",
                     "ap(x => x as int)", "ap(1)"):
            with self.subTest(expr=expr):
                self.reject(self.head + f"print({expr})\n", "E005")
        for declaration in (
            "fn bad(x: text): int { return 1 }",
            "fn bad(x: int(0, 3)): int { return x }",
            "fn bad(mut n: int): int { n += 1\nreturn n }",
            "fn bad(n: int): int or ValidationError { return `x` as int }",
        ):
            with self.subTest(declaration=declaration):
                self.reject(self.head + declaration + "\nprint(ap(bad))\n", "E005")

    def test_arguments_and_results(self):
        source = self.head + """fn twice(x: int): int { return 2 * x }
let bump: fn(int): int = x => x + 1
print(ap(x => x - 1))
print(ap(x => { return x * 3 }))
print(ap(twice))
print(ap(bump))
"""
        self.verify(source, "3\n12\n8\n5\n")
        self.providers(source, "3\n12\n8\n5\n")

    def test_generic_and_higher_order(self):
        call = "fn apply<T, U>(x: T, f: fn(T): U): U { return f(x) }\n"
        for expr in ("apply(2, (s: text) => 1)", "apply(2, x => x + `!`)",
                     "[1].map((s: text) => s)", "[1].map((x, y) => x)",
                     "[1].filter(x => x + 1)", "[1].map(x => x + `!`)",
                     "map([1], (s: text) => s)", "map([1], () => 1)"):
            with self.subTest(expr=expr):
                self.reject(call + f"print({expr})\n", "E005")
        self.verify(call + """print(apply(1, x => x + 1))
print(apply(`z`, s => s + `!`))
print([1, 2].map(x => x + 1))
""", "2\nz!\n[2, 3]\n")

    def test_inference_order(self):
        head = "fn apply<T, U>(f: fn(T): U, x: T): U { return f(x) }\n"
        for expr in ("apply(n => n + `bad`, 2)", "apply(n => n + 1, `bad`)",
                     "apply(n => n + 1, true)"):
            with self.subTest(expr=expr):
                self.reject(head + f"print({expr})\n", "E005")
        self.reject("print(((x: int) => x + 1)(`bad`))\n", "E005")
        self.verify(head + """fn add(x: int): int { return x + 1 }
let f = x => x + 1
let r = { f: (y: int) => y+1 }
print(apply(s => s + `!`, `ok`))
print(apply(n => n + 1, 2))
print([1, 2].map(add))
print(f(41), r.f(3))
""", "ok!\n3\n[2, 3]\n42 4\n")

    def test_methods(self):
        for expr in ("[1].some(x => x)", "[1].every((x: text) => true)",
                     "[1].find(x => 0)", "[1].reduce(0, x => x)",
                     "[1].reduce(0, (a, x) => `bad`)",
                     "[1].reduce(``, (a, x) => a + x)"):
            with self.subTest(expr=expr):
                self.reject(f"print({expr})\n", "E005")
        self.verify("""let xs = [1, 2, 3]
print(xs.some(x => x == 1), xs.every(x => x > 0))
print(xs.reduce(0, (total, x) => total + x))
print(xs.find(x => x > 2) or 0)
""", "true true\n6\n3\n")

    def test_bound_and_lexical(self):
        for bad in ("let f: fn(int): int = n => n + `x`",
                    "let f = n => n + `x`\nprint(ap(f))",
                    "let f = n => n > 0 ? 1 : `x`\nprint(ap(f))",
                    "let f = n => { if n == 0 { return }\nreturn n }\nprint(ap(f))"):
            with self.subTest(bad=bad):
                self.reject(self.head + bad + "\n", "E005")
        self.verify(self.head + """let a = 1
let f = n => n + a
let g = f
if true {
    let a = `other`
    print(ap(g))
}
""", "5\n")

    def test_parameter_order_and_variance(self):
        header = "fn pair(f: fn(text, int): int): int { return f(`x`, 3) }\n"
        self.reject(header + "print(pair((s, i) => s + i))\n", "E005")
        self.reject(header + "print(pair((s, i) => s))\n", "E005")
        self.verify(header + """fn wide(i: int): int { return i }
fn call(f: fn(int(1, 9)): int): int { return f(5) }
print(pair((s, i) => i + s.len))
print(call(wide))
""", "4\n5\n")


class CallableValues(engines.Engines):
    def test_calls(self):
        for body in ("x + 1", "{ return x + 1 }"):
            head = f"let f = (x: int) => {body}\n"
            for args in ("", "1, 2", "`bad`", "...[1]", "...[`bad`]"):
                with self.subTest(body=body, args=args):
                    self.reject(head + f"print(f({args}))\n", "E005")
            self.verify(head + "print(f(41))\n", "42\n")
        for expr in ("let f = x => x + 1\nprint(f())",
                     "let f = x => { return x }\nprint(f(1, 2))",
                     "let f = x => x + 1\nprint(f(`bad`))",
                     "let r = { f: (x: int) => x }\nprint(r.f(false))"):
            with self.subTest(expr=expr):
                self.reject(expr + "\n", "E005")

    def test_shadow(self):
        prelude = "fn f(s: text): text { return `outer` }\n"
        for body in ("let f = 1", "let f = [2]", "let f = `x`.len", "let f = 1 < 3"):
            with self.subTest(body=body):
                self.reject(prelude + f"if true {{\n{body}\nprint(f(1))\n}}\n", "E005")
        self.verify(prelude + """if true {
    let f = (x: int) => x * 2
    print(f(5))
}
print(f(`x`))
""", "10\nouter\n")


class Parameters(engines.Engines):
    def test_parameter_setup_order(self):
        self.verify("""fn make(): int {
    print(`default`)
    return 1
}
fn f(a: text(1,2), b: int = make()): int { return b }
fn run(t: text): int { return f(t) }
print(run(`toolong`))
""", "", error="F005", line=5)
        self.verify("""fn make(): int {
    print(`default`)
    return 1
}
fn f(a: int(1,2), b: int = make()): int { return b }
fn run(t: int): int { return f(t) }
print(run(42))
""", "", error="F005", line=5)
        self.verify("""fn f(a: int, b: int = 2*a): int { return b }
print(f(11))
""", "22\n")
        self.verify("""type Point = { x: int, y: int }
fn f({x,y}: Point, b: int = x+y): int { return b }
print(f({x:1,y:2}))
""", "3\n")

    def test_invalid_argument_precedes_later_defaults(self):
        for result, body, use in (
            ("int", "return b", "f(t)"),
            ("yield int", "yield b", "collect(f(t))[0]"),
        ):
            with self.subTest(result=result):
                program = f"""fn make(): int {{
    print(`default`)
    return 1
}}
fn f(a: text(1,2), b: int = make()): {result} {{ {body} }}
fn run(t: text): int {{
    defer print(`done`)
    return {use}
}}
print(run(`toolong`))
"""
                self.verify(program, "done\n", error="F005", line=5)
                self.providers(program, "done\n", "F005: must be from 1 to 2 (line 5)\n")

    def test_bad_defaults(self):
        for params in ("x: int = `bad`", "x: int(0, 3) = 4", "x: bool = 1",
                       "x: text = 1", "x: int[] = [`bad`]",
                       "x: fn(int): int = n => `x`", "x: int = null",
                       "s: text, x: int = s"):
            with self.subTest(params=params):
                self.reject(f"fn f({params}) {{}}\n", "E005")
        self.reject("fn f(x: int = `1` as int) {}\n", "E006")
        for params in ("x: int = y, y: int = 0", "x: int = missing",
                       "x: int = x", "x: int = bogus()"):
            with self.subTest(params=params):
                self.reject(f"fn f({params}) {{}}\n", "E002")

    def test_order(self):
        for params in ("a: int = 1, b: int", "a?: int, b: int",
                       "...a: int[], b: int", "...a: int[], ...b: int[]",
                       "...a: int[] = [1]", "...a: int"):
            with self.subTest(params=params):
                self.reject(f"fn f({params}) {{}}\n", "E005")

    def test_spread_position(self):
        for call in ("join(...[1, 2])", "join(...[1], 2)", "join(1, ...2)"):
            with self.subTest(call=call):
                self.reject(f"fn join(first: int, ...rest: int[]) {{}}\n{call}\n", "E005")
        self.verify("""fn total(first: int, ...tail: int[]): int { return first + tail.sum() }
print(total(1))
print(total(1, 2, ...[3, 4]))
""", "1\n10\n")

    def test_duplicates(self):
        for params in ("a: int, a: int", "a: int, a: text = `s`",
                       "a: int, [a]: int[]", "[a, a]: int[]",
                       "a: int, {v: a}: {v: int}", "[a, ...a]: int[]",
                       "{x: a, y: a}: {x: int, y: int}"):
            with self.subTest(params=params):
                self.reject(f"fn f({params}) {{}}\n", "E014")
        self.reject("let twice = (x, x) => x\n", "E014")

    def test_call_scope(self):
        source = """fn twice(x: int): int {
    print(`default`)
    return 2 * x
}
fn number(x: int, next: int = twice(x), last: int = next + 1): int {
    return x + next + last
}
print(number(4))
print(number(1, 3))
print(number(1, 2, 3))
"""
        self.verify(source, "default\n21\n8\n6\n")
        self.providers(source, "default\n21\n8\n6\n")

    def test_optional_tail(self):
        self.verify("""fn greet(name: text = `anon`, mark?: text, ...tail: int[]): text {
    let end = mark or `!`
    return `{name}{end}{tail.len}`
}
print(greet())
print(greet(`Ada`))
print(greet(`B`, `?`, 1, 2, 3))
""", "anon!0\nAda!0\nB?3\n")
        self.verify("""fn value(n: int? = 10): int {
    return n or 99
}
print(value())
print(value(null))
print(value(4))
""", "10\n99\n4\n")

    def test_parameter_patterns(self):
        for source in (
            "fn total([a, b]: int[]): int { return a + b }\nprint(total([2, 4]))\n",
            "fn total({x: a, y}: {x: int, y: int}): int { return a + y }\nprint(total({x: 2, y: 4}))\n",
            "let total = ([a, b]) => a + b\nprint(total([2, 4]))\n",
            "let total = ({x: a, y}) => a + y\nprint(total({x: 2, y: 4}))\n",
            "let total = (_, value, _) => value\nprint(total(1, 6, 2))\n",
            "fn total(_: int, __discard0: int): int { return __discard0 }\nprint(total(1, 6))\n",
            "fn total(_: int, __arg0: int): int { return __arg0 }\nprint(total(1, 6))\n",
        ):
            with self.subTest(source=source):
                self.verify(source, "6\n")

    def test_optional_inputs(self):
        source = """fn f(a?: int): int { return a or 7 }
print(f(), f(1), f(null))
"""
        self.verify(source, "7 1 7\n")
        self.reject("fn f(a?: int): int { return a + 1 }\n", "E005")
        self.reject("fn f(a?: int) {}\nf(`bad`)\n", "E005")

    def test_names(self):
        self.verify("""fn keep(_: int, value: int, _: int): int {
    if true {
        let value = 10
        print(value)
    }
    return value
}
print(keep(1, 2, 3))
""", "10\n2\n")


class TextParameters(Packages):
    def test_endpoints(self):
        program = """type Word = text(1, 2)
type Label = Word
fn inline(t: text(1, 2)): text { return t }
fn alias(t: Label): text { return t }
fn get(t: text): text { return t }
print(inline(get(`é`)), alias(get(`é☀`)))
print(inline(get(`🤖🤖`)), alias(get(`é`)))
"""
        self.verify(program, "é é☀\n🤖🤖 é\n")
        self.providers(program, "é é☀\n🤖🤖 é\n")

    def test_guards(self):
        prefix = """type Word = text(1, 2, `expected one or two`)
type Label = Word
fn get(t: text): text { return t }
"""
        for ty, detail in [("text(1, 2)", "F005:"), ("Label", "F005: expected one or two")]:
            for value in ("", "é☀x"):
                with self.subTest(ty=ty, value=value):
                    body = f"fn use_text(t: {ty}) {{ print(`entered`, t) }}\n"
                    self.verify(prefix + body + f"use_text(get(`{value}`))\n", "", detail, 4)

    def test_defaults(self):
        self.verify("""fn bad(): text { return `bad` }
fn emit(t: text(1, 2) = bad()) { print(t) }
emit(`ok`)
emit()
""", "ok\n", "F005:", 2)

    def test_omitted_and_discarded(self):
        self.verify("""type Label = text(1, 2)
fn emit(t?: Label) { print(t or `missing`) }
emit()
emit(null)
emit(`é`)
emit(`bad`)
""", "missing\nmissing\né\n", "F005:", 2)
        self.verify("""fn emit(_: text(1, 2)) { print(`entered`) }
emit(`bad`)
""", "", "F005:", 1)

    def test_optional_annotation(self):
        self.verify("""type Label = text(1, 2)
fn emit(t: Label?) { print(t or `missing`) }
emit(null)
emit(`é`)
emit(`bad`)
""", "missing\né\n", "F005:", 2)

    def test_mutable_alias(self):
        self.check_error("""type Label = text(1, 2)
fn change(mut t: text) { t = `long` }
let mut x: Label = `x`
change(mut x)
""", "E005", ("main.prpl", 4))

    def test_reassignment(self):
        self.verify("""type Label = text(1, 2)
fn get(t: text): text { return t }
fn emit(mut t: Label) {
    t = get(`ok`)
    print(t)
    t = get(`bad`)
    print(t)
}
let mut x: Label = `x`
emit(x)
""", "ok\n", "F005:", 6)


if __name__ == "__main__":
    unittest.main()
