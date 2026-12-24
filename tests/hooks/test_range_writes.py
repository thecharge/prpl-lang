"""R2 ranges on construction, projection, aliases and updates across execution engines."""

import sys
import unittest
from pathlib import Path

import test_engine_contracts as engines


BYTE = "F005: int out of range"
SMALL = "F005: must be from 0 to 5"
LENGTH = "F005: must be from 1 to 2"
NESTED = """type Box = { rows: u8[] }
let mut b: Box = { rows: [1] }
defer print(b.rows)
let n: any = 256
b.rows[0] = n
"""


class Ranges(engines.Engines):
    def test_static_item_checks(self):
        for expr in ("a.push(300)", "a.concat([0,256])", "a.push(-1)"):
            self.reject(f"let a: u8[] = [1]\nlet b = {expr}\nprint(b)\n", "E005:")
        self.reject("let a: u8[] = [0,256]\nprint(a)\n", "E005:")
        self.verify("let a: int(0,5)[] = [0,5]\nprint(a.concat([1, 2]))\n", "[0, 5, 1, 2]\n")

    def test_guard_each_collection_result(self):
        for cap in ("", " cap 2"):
            self.verify("let a: u8[] = for i in 250..260" + cap + " { yield i }\nprint(a)\n",
                        "", BYTE, 1)
        self.verify("let a: int(0,5)[] = for i in 1..8 { yield i }\nprint(a)\n", "", SMALL, 1)
        self.verify("let a: int[](1,2) = [1,2,3]\nprint(a)\n", "", LENGTH, 1)

    def test_recoverable_conversions(self):
        self.verify("""type Counts = int[](1,2)
type Bag = { xs: Counts }
print(([1,2,3] as Counts) is ValidationError)
print(({xs:[1,2,3]} as Bag) is ValidationError)
print(([256] as u8[]) is ValidationError)
print([260] as u8[] or [5])
print(([1,2] as Counts) is ValidationError)
""", "true\ntrue\ntrue\n[5]\nfalse\n")

    def test_failed_updates_preserve_the_old_value(self):
        initial = "let mut a: u8[] = [1]\ndefer print(a)\nlet n: any = 256\n"
        for stmt in ("a = a.push(n)", "a[0] += n", "a[0] = n", "print(a.push(n))"):
            self.verify(initial + stmt + "\n", "[1]\n", BYTE, 4)
        self.verify(initial + "let more: any = [n]\nprint(a.concat(more))\n", "[1]\n", BYTE, 5)
        self.verify("let mut a: int[](1,2) = [1,2]\ndefer print(a)\na = a.push(3)\n",
                    "[1, 2]\n", LENGTH, 3)
        self.verify("let mut x: text(1,2)[] = [`OK`]\ndefer print(x[0])\nx = x.push(`abc`)\n",
                    "OK\n", LENGTH, 3)
        self.verify("let mut x: float(0.0,1.0)[] = [0.5]\ndefer print(x[0])\nx = x.push(1.5)\n",
                    "0.5\n", "F005: must be from 0 to 1", 3)

    def test_check_boundaries_and_transferred_contracts(self):
        self.verify("type Bytes = u8[]\nfn count(ns: Bytes): int { return ns.len }\n"
                    "let raw: any = [1,300]\nprint(count(raw))\n", "", BYTE, 2)
        self.verify("fn make(): u8[] {\nlet raw: any = [1,300]\nreturn raw\n}\nprint(make())\n",
                    "", BYTE, 3)
        for start in ("fn ok(): u8[] {return [1]}\nlet mut a = ok()",
                      "let mut a = [1] as u8[] or [2]",
                      "let x: u8[] = [1]\nlet mut a = x",
                      "type Box = { rows: u8[] }\nlet x: Box = {rows:[1]}\nlet mut a = x.rows"):
            self.verify(start + "\ndefer print(a)\nlet n: any = 256\na[0] = n\n",
                        "[1]\n", BYTE, start.count("\n") + 4)
        self.verify("fn put(mut xs: u8[], y: any) { xs[0] = y }\n"
                    "let mut a: u8[] = [1]\ndefer print(a)\nput(mut a, 256)\n", "[1]\n", BYTE, 1)

    def test_captured_alias(self):
        self.verify("""type Small = int(0,5)
type Item = {value: Small}
let a: Item = {value: 1}
let f = () => {
    let mut b = a
    defer print(b.value)
    let v: any = 9
    b.value = v
    return b.value
}
print(f())
""", "1\n", SMALL, 8)

    def test_nested_and_recursive_construction(self):
        self.verify(NESTED, "[1]\n", BYTE, 5)
        self.verify("""type Chain = { n: int(0,5), next: Chain? }
let raw: any = {n: 1, next: {n: 6, next: null}}
let one: Chain = raw
print(one.n)
""", "", SMALL, 3)
        self.verify("""type Pack = { ns: u8[] }
let base: Pack = {ns:[1]}
let mut copy: Pack = {...base}
copy.ns[0] = 2
print(base.ns)
print(copy.ns)
""", "[1]\n[2]\n")
        self.verify("""let raw: any = [[1,2],[3,4]]
let mut a: u8[][] = raw
defer print(a)
let n: any = 256
a[-1][-1] = n
""", "[[1, 2], [3, 4]]\n", BYTE, 5)

    def test_bounds_before_range(self):
        for ty, initial, target in (("u8[]", "[1]", "a[2]"), ("u8[][]", "[[1]]", "a[0][2]")):
            self.verify(f"let mut a: {ty} = {initial}\nlet n: any = 256\n{target} = n\nprint(a)\n",
                        "", "F003: index 2 out of bounds for length 1", 3)

    def test_fallback_and_projections(self):
        self.verify("let n: any = [300]\nlet mut a = [300] as u8[] or n\nprint(a)\n",
                    "", BYTE, 2)
        self.verify("""let a: u8[][] = [[1],[2,3]]
let mut [b,...rest] = a
defer print(b)
let n: any = 300
b[0] = n
print(rest)
""", "[1]\n", BYTE, 5)
        first = "type Wrap = { xs: u8[] }\nlet a: Wrap = {xs:[1]}\n"
        for bind, place in (("let mut {xs} = a", "xs"), ("let mut b = {...a}", "b.xs")):
            self.verify(first + f"{bind}\ndefer print({place})\nlet n: any = 300\n{place}[0] = n\n",
                        "[1]\n", BYTE, 6)
        self.verify("""let a: u8[] = [1]
let b: u8[] = [2]
let mut x = a.len == 1 ? a : b
defer print(x)
let n: any = 300
x[0] = n
""", "[1]\n", BYTE, 6)

    def test_range_requires_the_right_primitive(self):
        for ty, value in (("int(0,5)", "`2`"), ("text(1,2)", "2"), ("float(0.0,1.0)", "2")):
            program = f"type Bound = {ty}\nlet n: any = {value}\nlet x: Bound = n\nprint(x)\n"
            self.verify(program, "", "F005: value does not match the declared type", 3)

    def test_record_list_literals(self):
        start = "type Pack = { ns: u8[] }\nlet mut a: Pack[] = "
        for items in ("[{ns:[256]}]", "[{ns:[1]}, {ns:[256]}]", "[{ns:[-1]}, {ns:[2]}]"):
            self.reject(start + items + "\nprint(a)\n", "E005:")
        self.verify(start + "[{ns:[1]}, {ns:[0,255]}]\nprint(a[1].ns)\n", "[0, 255]\n")
        self.verify(start + "[{ns:[1]}]\nlet n:any=256\ndefer print(a[0].ns)\na[0].ns[0] = n\n",
                    "[1]\n", BYTE, 5)

    def test_loop_bindings(self):
        for cap in ("", " cap 2"):
            self.verify("""type Pack = { ns: u8[] }
let a: Pack[] = [{ns:[1]}]
let v:any=256
let res = for p in a""" + cap + """ {
    let mut t = p.ns
    t[0] = v
    yield t
}
print(res)
""", "", BYTE, 6)
        self.verify("""let xs: u8[][] = [[1],[2,3]]
let mut [a,...rest] = xs
let v:any = 256
defer print(rest)
rest[0][0] = v
""", "[[2, 3]]\n", BYTE, 5)

    def test_callback_parameters(self):
        self.verify("let v:any = [256]\nlet f = (p: u8[]) => p[0]\nprint(f(v))\n",
                    "", BYTE, 2)
        self.verify("let v:any=256\nlet x = [v].map((p:u8) => p)\nprint(x)\n", "", BYTE, 2)
        for param in ("(p: u8[])", "p"):
            self.verify("""let v:any=256
let a:u8[][] = [[1]]
let x = a.map(""" + param + """ => {
    let mut t = p
    t[0] = v
    return t
})
print(x)
""", "", BYTE, 5)
        self.verify("let f = (p:u8[]) => p[0]\nprint(f([255]))\n", "255\n")
        self.reject("let f = (p:u8[]) => p[0]\nprint(f([256]))\n", "E005:")

    def test_copying_structured_items(self):
        for result in ("for p in a {yield p}", "a.map(x => x)", "a.filter(x => true)", "[a[0]]"):
            self.verify("let n:any=256\nlet a:u8[][] = [[1]]\nlet b = " + result
                        + "\nlet mut t = b[0]\ndefer print(t)\nt[0] = n\n", "[1]\n", BYTE, 6)
        self.verify("""type Pack = { ns: u8[] }
let a: Pack = {ns:[1]}
let v:any=[256]
let b = [a]
let mut t = b[0]
defer print(t.ns)
t.ns = v
""", "[1]\n", BYTE, 7)

    def test_index_slice_and_pipeline_projections(self):
        for start, projection in (("type Pack = { ns: u8[] }\nlet a: Pack = {ns:[1]}", "a[`ns`]"),
                                  ("let a:u8[] = [1,2]", "a[0..1]")):
            self.verify(start + f"\nlet v:any = 256\nlet mut t = {projection}\ndefer print(t)\nt[0] = v\n",
                        "[1]\n", BYTE, start.count("\n") + 5)
        for expression in ("map(a, p => p)", "a |> filter(p => true)"):
            self.verify("let a:u8[][] = [[1]]\nlet v:any = 256\nlet b = " + expression
                        + "\nlet mut t = b[0]\ndefer print(t)\nt[0] = v\n", "[1]\n", BYTE, 6)
        for invoke, result in (("filter(a, ", "true"), ("a |> map(", "t")):
            self.verify("let a:u8[][] = [[1]]\nlet v:any = 256\nlet b = " + invoke
                        + "p => {\nlet mut t = p\nt[0] = v\nreturn " + result
                        + "\n})\nprint(b)\n", "", BYTE, 5)

    def test_record_spread_replacement(self):
        start = "type Pack = { ns: u8[] }\nlet a: Pack = {ns:[1]}\nlet v:any = [256]\n"
        for replacement in ("ns:v", "...{ns:v}"):
            record = "{...a," + replacement + "}"
            self.verify(start + "let b = " + record + "\nprint(b.ns)\n", "", BYTE, 4)
            self.verify(start + "print(" + record + ".ns)\n", "", BYTE, 4)
        self.verify(start + "let mut b = {...a,ns:[1]}\ndefer print(b.ns)\nb.ns = v\n",
                    "[1]\n", BYTE, 6)
        self.verify(start + "print({...a,ns:[255]}.ns)\n", "[255]\n")

    def test_parameter_defaults_and_branch_returns(self):
        self.verify("fn f(a: any, b:u8[] = a):int { return b.len }\nprint(f([256]))\n",
                    "", BYTE, 1)
        self.verify("""fn f(a: any, b?:u8[]):int {
    if b == null {return 1}
    return b.len
}
let raw:any = [256]
print(f(raw))
print(f(raw,raw))
""", "1\n", BYTE, 1)
        self.verify("""fn f(a:any):u8[] {
    if a == null {return [1]} else {
        return a
    }
}
print(f([256]))
""", "", BYTE, 3)

    def test_generator_bounds_follow_demand(self):
        self.verify("""fn f(a:any):yield u8[] {
    defer print(`cleanup`)
    yield [1]
    yield a
}
let xs = f([256])
print(collect(take(xs,1)))
print(collect(xs))
""", "cleanup\n[[1]]\ncleanup\n", BYTE, 4)
        self.verify("""fn f(a:any): yield u8 {
    let ys = for i in 0..3 { yield 1000+i }
    print(ys)
    for i in 0..3 {
        if i == 2 { yield a } else { yield 1 }
    }
}
print(collect(f(256)))
""", "[1000, 1001, 1002]\n", BYTE, 5)

    def test_providers_and_sanitizers(self):
        error = BYTE + " (line 5)\n"
        self.providers(NESTED, "[1]\n", error)
        self.sanitize(NESTED, "[1]\n", error=error)


if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()
    unittest.main()
