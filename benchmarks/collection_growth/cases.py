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


from pathlib import Path

ASSETS = Path(__file__).resolve().parents[2] / "assets/prpl/benchmarks/collection_growth"


def program(case, n):
    if case == "set":
        return (ASSETS / "set.prpl").read_text().replace("__N__", str(n)).replace("__METRICS__", METRICS)
    if case in ("map", "board"):
        is_map = case == "map"
        decl = "let mut m = map.new()" if is_map else "let mut m: Board<int> = board.open()"
        write = "m = map.set(m, `k{i}`, i)" if is_map else "board.put(m, `k{i}`, i)"
        return (
            (ASSETS / "map_board.prpl")
            .read_text()
            .replace("__CASE__", case)
            .replace("__DECL__", decl)
            .replace("__N__", str(n))
            .replace("__WRITE__", write)
            .replace("__METRICS__", METRICS)
        )
    ty, value, check = LISTS[case]
    definition = "type Row = { id: int, left: int, right: int }\n" if case == "record" else ""
    return (
        (ASSETS / "list.prpl")
        .read_text()
        .replace("__DEF__", definition)
        .replace("__TY__", ty)
        .replace("__N__", str(n))
        .replace("__VAL__", value)
        .replace("__METRICS__", METRICS)
        .replace("__CHECK__", check)
    )
