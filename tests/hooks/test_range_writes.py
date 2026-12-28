"""R2 ranges on construction, projection, aliases and updates across execution engines."""

import sys
import unittest
from pathlib import Path

from prpl_assets import asset_text
import test_engine_contracts as engines


BYTE = "F005: int out of range"
SMALL = "F005: must be from 0 to 5"
LENGTH = "F005: must be from 1 to 2"
NESTED = asset_text("hooks/test_range_writes/nested_box.prpl")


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
        self.verify(asset_text("hooks/test_range_writes/recoverable_conversions.prpl"), "true\ntrue\ntrue\n[5]\nfalse\n")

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
        self.verify(asset_text("hooks/test_range_writes/captured_alias.prpl"), "1\n", SMALL, 8)

    def test_nested_and_recursive_construction(self):
        self.verify(NESTED, "[1]\n", BYTE, 5)
        self.verify(asset_text("hooks/test_range_writes/recursive_chain.prpl"), "", SMALL, 3)
        self.verify(asset_text("hooks/test_range_writes/pack_spread_copy.prpl"), "[1]\n[2]\n")
        self.verify(asset_text("hooks/test_range_writes/nested_list_negative_index.prpl"), "[[1, 2], [3, 4]]\n", BYTE, 5)

    def test_bounds_before_range(self):
        for ty, initial, target in (("u8[]", "[1]", "a[2]"), ("u8[][]", "[[1]]", "a[0][2]")):
            self.verify(f"let mut a: {ty} = {initial}\nlet n: any = 256\n{target} = n\nprint(a)\n",
                        "", "F003: index 2 out of bounds for length 1", 3)

    def test_fallback_and_projections(self):
        self.verify("let n: any = [300]\nlet mut a = [300] as u8[] or n\nprint(a)\n",
                    "", BYTE, 2)
        self.verify(asset_text("hooks/test_range_writes/fallback_list_destructure.prpl"), "[1]\n", BYTE, 5)
        first = "type Wrap = { xs: u8[] }\nlet a: Wrap = {xs:[1]}\n"
        for bind, place in (("let mut {xs} = a", "xs"), ("let mut b = {...a}", "b.xs")):
            self.verify(first + f"{bind}\ndefer print({place})\nlet n: any = 300\n{place}[0] = n\n",
                        "[1]\n", BYTE, 6)
        self.verify(asset_text("hooks/test_range_writes/fallback_ternary_projection.prpl"), "[1]\n", BYTE, 6)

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
        template = asset_text("hooks/test_range_writes/loop_bindings_pack.prpl")
        for cap in ("", " cap 2"):
            self.verify(template.replace("__CAP__", cap), "", BYTE, 6)
        self.verify(asset_text("hooks/test_range_writes/loop_bindings_rest.prpl"), "[[2, 3]]\n", BYTE, 5)

    def test_callback_parameters(self):
        self.verify("let v:any = [256]\nlet f = (p: u8[]) => p[0]\nprint(f(v))\n",
                    "", BYTE, 2)
        self.verify("let v:any=256\nlet x = [v].map((p:u8) => p)\nprint(x)\n", "", BYTE, 2)
        template = asset_text("hooks/test_range_writes/callback_map_param.prpl")
        for param in ("(p: u8[])", "p"):
            self.verify(template.replace("__PARAM__", param), "", BYTE, 5)
        self.verify("let f = (p:u8[]) => p[0]\nprint(f([255]))\n", "255\n")
        self.reject("let f = (p:u8[]) => p[0]\nprint(f([256]))\n", "E005:")

    def test_copying_structured_items(self):
        for result in ("for p in a {yield p}", "a.map(x => x)", "a.filter(x => true)", "[a[0]]"):
            self.verify("let n:any=256\nlet a:u8[][] = [[1]]\nlet b = " + result
                        + "\nlet mut t = b[0]\ndefer print(t)\nt[0] = n\n", "[1]\n", BYTE, 6)
        self.verify(asset_text("hooks/test_range_writes/copying_structured_pack.prpl"), "[1]\n", BYTE, 7)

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
        self.verify(asset_text("hooks/test_range_writes/optional_param_range.prpl"), "1\n", BYTE, 1)
        self.verify(asset_text("hooks/test_range_writes/branch_return_range.prpl"), "", BYTE, 3)

    def test_generator_bounds_follow_demand(self):
        self.verify(asset_text("hooks/test_range_writes/generator_bounds_list.prpl"), "cleanup\n[[1]]\ncleanup\n", BYTE, 4)
        self.verify(asset_text("hooks/test_range_writes/generator_bounds_scalar.prpl"), "[1000, 1001, 1002]\n", BYTE, 5)

    def test_providers_and_sanitizers(self):
        error = BYTE + " (line 5)\n"
        self.providers(NESTED, "[1]\n", error)
        self.sanitize(NESTED, "[1]\n", error=error)


if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()
    unittest.main()
