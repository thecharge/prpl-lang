"""Reproduce the same construction loop and independently check every retained item."""

SIZES = (1000, 2000, 4000)
LISTS = {
    "int": ("int", "i", "v == j"),
    "float": ("float", "float(i) + 0.5", "v == float(j) + 0.5"),
    "record": ("Row", "{ id: i, left: i + 1, right: i + 2 }",
               "v.id == j && v.left == j + 1 && v.right == j + 2"),
    "text": ("text", "`k{i}`", "v == `k{j}`"),
}
CASES = (*LISTS, "map", "set")
METRICS = """let used = mem.used()
let peak = mem.peak()
let rss = mem.rss_bytes()
print(start, used, peak, rss)
"""


def program(case, n):
    if case == "set":
        return f"""use `std/mem`
use `std/set`
let mut seen = set.new()
let start = mem.used()
for i in 0..{n} {{
    seen = set.add(seen, i)
}}
{METRICS}let mut count = 0
for v in seen {{
    assert(v == count, `wrong set order`)
    count += 1
}}
print(set.len(seen), count)
"""
    if case in ("map", "board"):
        is_map = case == "map"
        decl = "let mut m = map.new()" if is_map else "let mut m: Board<int> = board.open()"
        write = "m = map.set(m, `k{i}`, i)" if is_map else "board.put(m, `k{i}`, i)"
        return f"""use `std/mem`
use `std/{case}`
{decl}
let start = mem.used()
for i in 0..{n} {{
    {write}
}}
{METRICS}let mut count = 0
for j in 0..{n} {{
    let v = {case}.get(m, `k{{j}}`) or -1
    assert(v == j, `wrong key`)
    count += 1
}}
print({case}.len(m), count)
"""
    ty, value, check = LISTS[case]
    definition = "type Row = { id: int, left: int, right: int }\n" if case == "record" else ""
    return f"""use `std/mem`
{definition}let mut xs: {ty}[] = []
let start = mem.used()
for i in 0..{n} {{
    xs = xs.push({value})
}}
{METRICS}let mut j = 0
for v in xs {{
    assert({check}, `wrong element`)
    j += 1
}}
print(len(xs), j)
"""
