"""Unit tests of the static type checker: each row is a program and the error codes it must give."""

from factories import type_codes, type_messages, warning_codes
from kit import case

HEAD = (
    'use "std/testing"\n'
    'use "std/mem"\n'
    "type P = { name: text, age: int }\n"
    "type Money<c: text> = { cents: int }\n"
    "enum Shape {\n    Dot\n    Circle(float)\n}\n"
    "enum Bad {\n    One(text)\n    Two(text)\n}\n"
    "fn may(n: int): int or Bad {\n    return n\n}\n"
    "fn id<T>(x: T): T {\n    return x\n}\n"
    "fn opt(n: int): int? {\n    return null\n}\n"
    'use "std/board"\n'
    'use "std/queue"\n'
    "type R = { t: float, v: float }\n"
)

# (name, body inside `fn t() { ... }`, expected codes)
ROWS = [
    ("int into int", "let a: int = 1", []),
    ("int into float", "let a: float = 1", ["E005"]),
    ("float into int", "let a: int = 1.5", ["E005"]),
    ("text into int", 'let a: int = "x"', ["E005"]),
    ("unit into same unit", "let a: float<m> = 2.0<m>", []),
    ("plain float into a unit", "let a: float<m> = 2.0", ["E005"]),
    ("other unit", "let a: float<m> = 2.0<s>", ["E012"]),
    ("unit math", "let v: float<m/s> = 2.0<m> / 1.0<s>", []),
    ("unit math wrong", "let v: float<m> = 2.0<m> * 1.0<s>", ["E012"]),
    ("unit power", "let a: float<m^2> = 2.0<m> ^ 2", []),
    ("unit add", "let a = 1.0<m> + 1.0<s>", ["E012"]),
    ("unit compare", "let a = 1.0<m> < 1.0<s>", ["E012"]),
    ("unit equal", "let a = 1.0<m> == 1.0<s>", ["E012"]),
    ("int plus float", "let a = 1 + 1.5", ["E010"]),
    ("int times int", "let a: int = 2 * 3", []),
    ("int divide", "let a = 7 / 2", ["E009"]),
    ("float divide", "let a: float = 7.0 / 2.0", []),
    ("int power", "let a: int = 2 ^ 3", []),
    ("float power int", "let a: float = 2.0 ^ 3", []),
    ("int power float", "let a = 2 ^ 1.5", ["E010"]),
    ("modulo", "let a: int = 7 % 3", []),
    ("text plus text", 'let a: text = "a" + "b"', []),
    ("text plus int", 'let a = "a" + 1', ["E005"]),
    ("compare text", 'let a: bool = "a" < "b"', []),
    ("compare bool", "let a = true < false", ["E005"]),
    ("equal int text", 'let a = 1 == "1"', ["E005"]),
    ("and needs bool", "let a = 1 && true", ["E005"]),
    ("or needs bool", "let a = true || 0", ["E005"]),
    ("not needs bool", "let a = !1", ["E005"]),
    ("minus needs number", 'let a = -"x"', ["E005"]),
    ("if needs bool", "if 1 {\n    print(1)\n}", ["E005"]),
    ("for test needs bool", "for 1 {\n    stop\n}", ["E005"]),
    ("null into optional", "let a: int? = null", []),
    ("null into int", "let a: int = null", ["E005"]),
    ("optional math", "let a = opt(1) + 1", ["E005"]),
    ("optional into int", "let a: int = opt(1)", ["E005"]),
    ("optional with or", "let a: int = opt(1) or 0", []),
    ("optional field", "let p: P? = null\nlet a = p.name", ["E005"]),
    ("result math", "let a = may(1) + 1", ["E006"]),
    ("result field", "let a = may(1).x", ["E006"]),
    ("result into int", "let a: int = may(1)", ["E006"]),
    ("result unused", "may(1)", ["E006"]),
    ("result with or", "let a: int = may(1) or 0", []),
    ("or default type", 'let a = may(1) or "zero"', ["E005"]),
    ("or exit", 'let a: int = may(1) or exit "no"', []),
    ("as gives a result", 'let a = "5" as int\nlet b = a + 1', ["E006"]),
    ("as with or", 'let a: int = "5" as int or 0', []),
    ("record ok", 'let p: P = { name: "A", age: 3 }', []),
    ("record wrong field", 'let p: P = { name: "A", age: "3" }', ["E005"]),
    ("record missing field", 'let p: P = { name: "A" }', ["E005"]),
    ("record unknown field read", 'let p: P = { name: "A", age: 3 }\nlet a = p.height', ["E005"]),
    ("record spread", 'let p: P = { name: "A", age: 3 }\nlet q: P = { ...p, age: 4 }', []),
    ("field of int", "let n = 1\nlet a = n.size", ["E005"]),
    ("value args same", 'let a: Money<"EUR"> = { cents: 1 }\nlet b: Money<"EUR"> = a', []),
    ("value args differ", 'let a: Money<"EUR"> = { cents: 1 }\nlet b: Money<"USD"> = a', ["E005"]),
    ("enum choice", "let s: Shape = Shape.Circle(1.0)", []),
    ("enum payload", 'let s = Shape.Circle("big")', ["E005"]),
    ("enum unknown choice", "let s = Shape.Square", ["E005"]),
    ("enum into other", "let s: Bad = Shape.Dot", ["E005"]),
    ("list ok", "let xs: int[] = [1, 2]", []),
    ("list mixed", 'let xs = [1, "a"]', ["E005"]),
    ("list int float", "let xs = [1, 2.0]", ["E010"]),
    ("list into wrong", "let xs: text[] = [1]", ["E005"]),
    ("index by text", 'let xs = [1]\nlet a = xs["a"]', ["E005"]),
    ("slice by float", "let xs = [1]\nlet a = xs[0.5:1]", ["E005"]),
    ("index gives elem", "let xs = [1]\nlet a: int = xs[0]", []),
    ("slice gives list", "let xs = [1]\nlet a: int[] = xs[0:1]", []),
    ("text index", 'let a: text = "abc"[0]', []),
    ("call arity", "let a = id(1, 2)", ["E005"]),
    ("call not a function", "let n = 1\nlet a = n()", ["E005"]),
    ("generic binds", "let a: int = id(1)", []),
    ("generic wrong", 'let a: int = id("x")', ["E005"]),
    ("map lambda", "let a: int[] = [1, 2] |> map(n => n * 2) |> collect()", []),
    ("map lambda wrong", "let a: text[] = [1, 2] |> map(n => n * 2) |> collect()", ["E005"]),
    ("filter needs bool", "let a = [1] |> filter(n => n + 1) |> collect()", ["E005"]),
    ("take needs int", "let a = [1] |> take(1.5) |> collect()", ["E005"]),
    ("first gives optional", "let a: int = [1] |> first()", ["E005"]),
    ("sum of ints", "let a: int = sum([1, 2])", []),
    ("div needs ints", "let a = div(7.0, 2)", ["E005"]),
    ("sqrt needs float", "let a = sqrt(4)", ["E010"]),
    ("range needs ints", "let a = range(0, 1.5)", ["E005"]),
    ("assert needs bool", 'assert(1, "no")', ["E005"]),
    ("env gives optional", 'let a: text = env("HOME")', ["E005"]),
    ("read gives a result", 'let a = read("x.json")\nlet b: P = a', ["E006"]),
    ("as passes an error on", 'let b: P = read("x.json") as P or exit "bad"', []),
    ("as result unchecked", 'let b: P = read("x.json") as P', ["E006"]),
    ("write unchecked", 'write("x.txt", "y")', ["E006"]),
    ("loop as value", "let xs: int[] = for i in 0..3 {\n    yield i\n}", []),
    ("loop as value wrong", "let xs: text[] = for i in 0..3 {\n    yield i\n}", ["E005"]),
    ("loop walks a result", "for x in may(1) {\n    print(x)\n}", ["E006"]),
    ("loop walks an optional", "let xs: int[]? = null\nfor x in xs {\n    print(x)\n}", ["E005"]),
    ("any outside a test", "let a: int = any()", ["E005"]),
    ("mock needs a body", 'testing.mock("https://x.test")', ["E005"]),
    ("mock status is int", 'testing.mock("https://x.test", "ok", "200")', ["E005"]),
    ("run options are typed", 'let r = testing.run("m.prpl", { args: [1] })', ["E005"]),
    ("run gives typed fields", 'let r = testing.run("m.prpl")\nlet c: text = r.exit', ["E005"]),
    ("run fields ok", 'let r = testing.run("m.prpl", { args: ["a"], stdin: "" })\nlet c: int = r.exit', []),
    ("unknown testing member", 'testing.snap("x")', ["E002"]),
    ("destructure gives field types", 'let p: P = { name: "A", age: 3 }\nlet { age } = p\nlet a: text = age', ["E005"]),
    ("destructure unknown field", 'let p: P = { name: "A", age: 3 }\nlet { height } = p', ["E005"]),
    ("list destructure", "let [a, b] = [1, 2]\nlet c: int = a + b", []),
    ("list destructure wrong", "let [a, b] = [1, 2]\nlet c: text = a", ["E005"]),
    ("generic list result", "let xs: text[] = id([1, 2])", ["E005"]),
    ("generic optional", "let a: int = id(opt(1))", ["E005"]),
    ("lambda returns a type", "let f = (n: int) => n * 2\nlet a: text = f(1)", ["E005"]),
    ("lambda input typed", 'let f = (n: int) => n * 2\nlet a = f("x")', ["E005"]),
    ("compound assign", "let mut n = 1\nn += 1.5", ["E010"]),
    ("assign wrong type", 'let mut n = 1\nn = "x"', ["E005"]),
    ("field assign wrong", 'let mut p: P = { name: "A", age: 3 }\np.age = "x"', ["E005"]),
    ("mem.limit gives a result", "let n: int = mem.limit(100, () => 1)", ["E006"]),
    ("mem.limit with or", "let n: int = mem.limit(100, () => 1) or 0", []),
    ("mem.limit bytes are int", 'let n = mem.limit("x", () => 1) or 0', ["E005"]),
    ("mem.limit result type", "let n: text = mem.limit(100, () => 1) or 0", ["E005"]),
    ("memory error payload", "let r = mem.limit(100, () => 1)\nif r is MemoryError.Full(a, b) {\n    let c: int = a + b\n}", []),
    ("memory error unknown choice", "let r = mem.limit(100, () => 1)\nif r is MemoryError.Empty(a) {\n    print(a)\n}", ["E005"]),
    ("memory error message", "let r = mem.limit(100, () => 1)\nif r is MemoryError {\n    let m: text = r.message\n}", []),
    ("only ValidationError has a path", "let r = mem.limit(100, () => 1)\nif r is MemoryError {\n    print(r.path)\n}", ["E005"]),
    ("array literal fits its shape", "let a: float[2, 2] = [[1.0, 2.0], [3.0, 4.0]]", []),
    ("array literal of a wrong shape", "let a: float[2, 2] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]", ["E005"]),
    ("array of a wrong element type", 'let a: float[2] = ["a", "b"]', ["E005"]),
    ("array math with a number", "let a: float[2, 2] = [[1.0, 2.0], [3.0, 4.0]]\nlet b: float[2, 2] = a * 2.0", []),
    ("array math with a wrong number type", "let a: float[2] = [1.0, 2.0]\nlet b = a * 2", ["E010"]),
    ("array shapes conflict", "let a: float[2] = [1.0, 2.0]\nlet b: float[3] = [1.0, 2.0, 3.0]\nlet c = a + b", ["E005"]),
    (
        "a row broadcasts",
        "let m: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nlet r: float[3] = [1.0, 2.0, 3.0]\nlet c: float[2, 3] = m + r",
        [],
    ),
    (
        "size 1 broadcasts",
        "let m: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nlet c: float[2, 1] = [[1.0], [2.0]]\nlet d: float[2, 3] = m * c",
        [],
    ),
    (
        "broadcast result shape",
        "let m: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nlet r: float[3] = [1.0, 2.0, 3.0]\nlet c: float[3] = m + r",
        ["E005"],
    ),
    ("unknown size is checked later", "let a: float[_] = [1.0, 2.0]\nlet b: float[3] = [1.0, 2.0, 3.0]\nlet c = a + b", []),
    ("array units", "let a: float<m>[2] = [1.0<m>, 2.0<m>]\nlet b: float<s>[2] = [1.0<s>, 2.0<s>]\nlet c = a + b", ["E012"]),
    ("one element", "let a: float[2, 2] = [[1.0, 2.0], [3.0, 4.0]]\nlet x: float = a[1, 0]", []),
    ("a row by slice", "let a: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nlet r: float[3] = a[0, :]", []),
    ("a column by slice", "let a: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nlet c: float[2] = a[:, 1]", []),
    ("a column of a wrong size", "let a: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nlet c: float[3] = a[:, 1]", ["E005"]),
    ("too many positions", "let a: float[2] = [1.0, 2.0]\nprint(a[0, 0])", ["E005"]),
    ("position outside an axis", "let a: float[2, 2] = [[1.0, 2.0], [3.0, 4.0]]\nprint(a[0, 2])", ["E005"]),
    (
        "matmul result shape",
        "let a: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nlet b: float[3, 1] = [[1.0], [2.0], [3.0]]\n"
        "let c: float[2, 1] = matmul(a, b)",
        [],
    ),
    ("matmul shapes do not fit", "let a: float[2, 3] = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]\nprint(matmul(a, a))", ["E005"]),
    ("matmul needs matrices", "let a: float[2] = [1.0, 2.0]\nprint(matmul(a, a))", ["E005"]),
    ("let mut list can grow", "let mut xs = [1, 2]\nxs = [1, 2, 3]", []),
    ("let list keeps its size", "let xs = [1, 2]\nlet ys = [1, 2, 3]\nprint(xs + ys)", ["E005"]),
    ("record rest has the other fields", 'let p: P = { name: "A", age: 3 }\nlet { name, ...rest } = p\nlet n: int = rest.age', []),
    ("record rest has no taken field", 'let p: P = { name: "A", age: 3 }\nlet { name, ...rest } = p\nprint(rest.name)', ["E005"]),
    ("typed board", 'let b: Board<int> = board.open("x")\nboard.put(b, "k", 1)', []),
    ("board needs its value type", 'let b = board.open("x")', ["E047"]),
    ("board value type is checked", 'let b: Board<int> = board.open("x")\nboard.put(b, "k", "one")', ["E005"]),
    ("board get is optional", 'let b: Board<int> = board.open("x")\nlet n: int = board.get(b, "k")', ["E005"]),
    ("board get with a default", 'let b: Board<int> = board.open("x")\nlet n: int = board.get(b, "k") or 0', []),
    ("board needs a handle", 'board.put("x", "k", 1)', ["E005"]),
    ("boards of other types differ", 'let b: Board<int> = board.open("x")\nlet c: Board<text> = b', ["E005"]),
    ("ring of records", "let r: Ring<R> = queue.ring(3)\nqueue.push(r, { t: 1.0, v: 2.0 })", []),
    ("ring needs its value type", "let r = queue.ring(3)", ["E047"]),
    ("ring of text cannot be", "let r: Ring<text> = queue.ring(3)", ["E048"]),
    ("ring of unsized lists cannot be", "let r: Ring<int[]> = queue.ring(3)", ["E048"]),
    ("ring of sized arrays", "let r: Ring<float[3]> = queue.ring(3)", []),
    ("ring push type", "let r: Ring<float> = queue.ring(3)\nqueue.push(r, 1)", ["E005"]),
    ("ring pop is optional", "let r: Ring<float> = queue.ring(3)\nlet x: float = queue.pop(r)", ["E005"]),
    ("ring items", "let r: Ring<float> = queue.ring(3)\nlet xs: float[] = queue.items(r)\nlet n: int = queue.len(r)", []),
    ("ring is not a board", 'let r: Ring<int> = queue.ring(3)\nboard.put(r, "k", 1)', ["E005"]),
    ("env gives an optional", 'let v: text = env("HOME")', ["E005"]),
    ("env name is checked", "let v = env(1 + true)", ["E005"]),
    ("map result type", "let xs = [1, 2] |> map(x => x * 2) |> collect()\nlet t: text[] = xs", ["E005"]),
    ("len of an optional list", "let xs: int[]? = null\nlet n: int = len(xs)", []),
    ("sum of an optional list", "let xs: int[]? = null\nprint(sum(xs))", ["E005"]),
    ("sum of several values", "let a: int = sum(1, 2, 3)", []),
    ("sum of several values has their type", "let a: text = sum(1, 2)", ["E005"]),
    ("an int power stays int", "let a: int = 2 ^ 3", []),
    ("a float power", "let a: float = 2.0 ^ 0.5", []),
    (
        "generic std call without a declared type",
        'let b: Board<int> = board.open("x")\nlet v = board.get_or_make(b, 1, () => 2)\nlet t: text = v',
        ["E005"],
    ),
]

NARROW = [
    ("text | null is optional", "fn f(x: text | null): text {\n    return x\n}", ["E005"]),
    ("rest inputs take the element type", 'fn total(...xs: int[]): int {\n    return sum(xs)\n}\nprint(total(1, "a"))', ["E005"]),
    ("rest inputs of the right type", "fn total(...xs: int[]): int {\n    return sum(xs)\n}\nprint(total(1, 2))", []),
    (
        "generic type args per use",
        "type Box<T> = { v: T }\nfn put<T>(b: Box<T>): Box<int> {\n    return b\n}\n"
        'fn t() {\n    let a: Box<int> = put({ v: 1 })\n    let b = put({ v: "x" })\n}',
        ["E005"],
    ),
    ("generic type args match", "type Box<T> = { v: T }\nfn put<T>(b: Box<T>): Box<T> {\n    return b\n}", []),
    ("union after is", 'fn f(x: int | text): text {\n    if x is int {\n        return "n"\n    }\n    return x\n}', []),
    ("union rest is not int", "fn f(x: int | text): int {\n    if x is int {\n        return x\n    }\n    return x\n}", ["E005"]),
    ("union inside is", "fn f(x: int | text): int {\n    if x is int {\n        return x + 1\n    }\n    return 0\n}", []),
    (
        "else-if chain leaves",
        "fn f(x: int?, y: bool): int {\n    if x is null {\n        return 0\n    } else if y {\n        return 1\n    }\n"
        "    return x + 1\n}",
        [],
    ),
    ("generator may not return a value", "fn g(): yield int {\n    yield 1\n    return\n}", []),
    ("void function returns nothing", "fn f() {\n    print(1)\n}\nfn t() {\n    let a: int = f()\n}", ["E005"]),
    ("null check then use", "fn f(x: int?): int {\n    if x is null {\n        return 0\n    }\n    return x + 1\n}", []),
    ("no null check", "fn f(x: int?): int {\n    return x + 1\n}", ["E005"]),
    ("null check without leaving", "fn f(x: int?): int {\n    if x is null {\n        print(0)\n    }\n    return x + 1\n}", ["E005"]),
    (
        "else branch is not null",
        "fn f(x: int?): int {\n    if x is null {\n        return 0\n    } else {\n        return x + 1\n    }\n}",
        [],
    ),
    ("error check then use", "fn f(): int {\n    let r = may(1)\n    if r is Bad {\n        return 0\n    }\n    return r + 1\n}", []),
    (
        "every choice handled",
        "fn f(): int {\n    let r = may(1)\n    if r is Bad.One(a) {\n        return 0\n    }\n"
        "    if r is Bad.Two(b) {\n        return 1\n    }\n    return r + 1\n}",
        [],
    ),
    (
        "one choice handled",
        "fn f(): int {\n    let r = may(1)\n    if r is Bad.One(a) {\n        return 0\n    }\n    return r + 1\n}",
        ["E006"],
    ),
    (
        "variant binds payload",
        "fn f(s: Shape): float {\n    if s is Shape.Circle(r) {\n        return r * 2.0\n    }\n    return 0.0\n}",
        [],
    ),
    ("variant payload type", "fn f(s: Shape): int {\n    if s is Shape.Circle(r) {\n        return r\n    }\n    return 0\n}", ["E005"]),
    (
        "return in a result function",
        'fn f(n: int): int or Bad {\n    if n < 0 {\n        return Bad.One("neg")\n    }\n    return n\n}',
        [],
    ),
    ("return of a wrong type", 'fn f(n: int): int or Bad {\n    return "no"\n}', ["E005"]),
    ("or return passes the error", 'fn f(n: int): int or Bad {\n    let a = may(n) or return Bad.Two("x")\n    return a\n}', []),
    ("generator yields its type", "fn g(): yield int {\n    yield 1\n}", []),
    ("generator yields a wrong type", 'fn g(): yield int {\n    yield "x"\n}', ["E005"]),
    ("generic body per use", 'fn neg<T>(x: T): T {\n    return -x\n}\nfn t() {\n    print(neg("a"))\n}', ["E005"]),
    (
        "overload picks a version",
        'fn sz(a: int): int {\n    return a\n}\nfn sz(a: text): int {\n    return 1\n}\nfn t() {\n    let a: int = sz("x") + sz(2)\n}',
        [],
    ),
    (
        "overload with no version",
        "fn sz(a: int): int {\n    return a\n}\nfn sz(a: text): int {\n    return 1\n}\nfn t() {\n    let a = sz(true)\n}",
        ["E005"],
    ),
    (
        "value-parameter generic",
        "fn add<c: text>(a: Money<c>, b: Money<c>): int {\n    return a.cents + b.cents\n}\nfn t() {\n"
        '    let e: Money<"EUR"> = { cents: 1 }\n    let u: Money<"USD"> = { cents: 2 }\n    print(add(e, e))\n    print(add(e, u))\n}',
        ["E005"],
    ),
]


def run_rows(doc, rows, wrap):
    failures = []
    for name, body, want in rows:
        got = type_codes(HEAD + wrap(body) + "print(1)\n")
        ok = got == want
        doc.show(name, f"{'ok' if ok else 'WRONG'} {got or 'no errors'}")
        if not ok:
            failures.append(f"{name}: want {want}, got {got}")
    assert not failures, "; ".join(failures)


@case("01-unit/04-types/01-rules", "unit")
def type_rules_by_example(doc):
    """# Type rules, one row each
    Each row is a small program. The checker must give exactly the listed error codes, without running anything."""
    run_rows(doc, ROWS, lambda body: "fn t() {\n" + "\n".join("    " + ln for ln in body.split("\n")) + "\n}\n")


@case("01-unit/04-types/02-narrowing", "unit")
def narrowing_and_functions(doc):
    """# Narrowing, returns, generics, and overloads
    A check with `is` changes what a name can be in the code after it. Returns and generic bodies are checked too."""
    run_rows(doc, NARROW, lambda body: body + "\n")


@case("01-unit/04-types/03-messages", "unit")
def type_messages_name_both_types(doc):
    """# Messages name both types
    A type error says what was expected and what came. Units are written the way you write them."""
    msgs = type_messages("fn t() {\n    let v: float<m/s> = 2.0<m>\n    let w: float<m/s^2> = 1.0<s>\n}\nprint(1)\n")
    for m in msgs:
        doc.show("message", m)
    assert msgs == ["expected float<m/s>, got float<m>", "expected float<m/s^2>, got float<s>"], msgs


GROWS = [
    ("a record replaced in a loop", "let mut s: R = { t: 0.0, v: 0.0 }\nfor i in 0..3 {\n    s = { t: s.t, v: s.v + 1.0 }\n}", ["W003"]),
    ("a list grown in a loop", "let mut xs: int[] = []\nfor i in 0..3 {\n    xs = [...xs, i]\n}", ["W003"]),
    ("a number in a loop", "let mut n = 0\nfor i in 0..3 {\n    n = n + i\n}", []),
    ("made inside the loop", "for i in 0..3 {\n    let mut xs: int[] = []\n    xs = [i]\n}", []),
    ("outside any loop", "let mut xs: int[] = []\nxs = [1]", []),
    ("a ring instead", "let r: Ring<R> = queue.ring(2)\nfor i in 0..3 {\n    queue.push(r, { t: 0.0, v: 1.0 })\n}", []),
]


@case("01-unit/04-types/04-growing-loops", "unit")
def values_that_pile_up_in_a_loop(doc):
    """# Values that pile up in a loop

    Warning W003: a loop gives a `let mut` from outside it a new list or record each round.
    The region keeps every old value until its block ends. A ring keeps memory flat."""
    failures = []
    for name, body, want in GROWS:
        got = warning_codes(HEAD + "fn t() {\n" + "\n".join("    " + line for line in body.split("\n")) + "\n}\nprint(1)\n")
        ok = got == want
        doc.show(name, f"{'ok' if ok else 'WRONG'} {got or 'no warnings'}")
        if not ok:
            failures.append(f"{name}: want {want}, got {got}")
    assert not failures, "; ".join(failures)
