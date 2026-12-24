"""Exercise PRPL's type contract through both local execution engines."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from test_type_contract import CASES

CASES_BY_ID = {case["id"]: case for case in CASES}


def source(key):
    return "\n".join(CASES_BY_ID[key]["prpl"]) + "\n"


class Records(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name) / "record.prpl"

    def invoke(self, program, *args, status=0):
        self.path.write_text(program)
        result = subprocess.run([self.cli, *args, self.path], capture_output=True, text=True, cwd=self.path.parent)
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result

    def compare(self, program, output, failure=None, *, level=1):
        self.invoke(program, "check", "--level", str(level))
        for backend in [("--vm",), ()]:
            with self.subTest(backend=backend):
                run = self.invoke(program, "run", "--level", str(level), *backend, status=2 if failure else 0)
                self.assertEqual(run.stdout, output + "\n")
                if failure:
                    self.assertIn(failure, run.stderr)

    def test_write_paths_and_saved_values(self):
        body = """let mut a: Entry = { x: 1, plus: 1, y: { z: 1 }, items: [1,2] }
let old = a
a.x = 5
a.plus += 5
a.y.z = 5
a.items[index()] = 9
a.items[-1] += 3
print(a.x, a.plus, a.y.z, a.items[0], a.items[1])
print(old.x, old.plus, old.y.z, old.items[0], old.items[1])
"""
        prefix = """type Entry = { x: int, plus: int, y: { z: int }, items: int[] }
fn index(): int {
    print(`index`)
    return 0
}
"""
        for program in [body, body.replace(": Entry", "")]:
            for args in [("--vm",), (), ("--optimize",)]:
                with self.subTest(engine=args, program=program):
                    run = self.invoke(prefix + program, "run", "--level", "2", *args)
                    self.assertEqual(run.stdout, "index\n5 6 5 9 5\n1 1 1 1 2\n")
                    self.assertEqual(run.stderr, "")

    def test_write_limits_and_unsupported_targets(self):
        prefix = """type A = { x: int(0, 10) }
type B = { a: A }
let mut a: A = { x: 1 }
let mut b: B = { a: a }
let mut xs: int[] = [1,2]
fn temporary(): int[] { return [1,2] }
"""
        for target in ["a.x", "b.a.x", "b[`a`][`x`]", "a.unknown", "a[0]", "xs[`a`]",
                       "xs[0,1]", "xs[0..1]", "xs[0:1]", "temporary()[0]", "xs[0].x"]:
            with self.subTest(target=target):
                result = self.invoke(prefix + target + " = 50\n", "check", "--level", "2", status=3)
                self.assertIn("E005", result.stderr)
        self.compare(prefix + "b.a.x = 10\nprint(b.a.x, a.x)\n", "10 1", level=2)

    def test_mapped_and_mixed(self):
        mapped = source("mapped")
        self.compare(mapped, CASES_BY_ID["mapped"]["stdout"], level=2)
        self.compare(mapped.replace("{ waiting: 2 }", "{}"), "W 1", level=2)
        for bad in [mapped.replace(", failed: 0", ""), mapped.replace("failed: 0", "failed: 0, spare: 1"),
                    mapped.replace("waiting: 2", "waiting: null"), mapped.replace("label_waiting: `W`", "label_waiting: 2")]:
            self.assertIn("E005", self.invoke(bad, "check", "--level", "2", status=3).stderr)
        for bad in [source("mixed_members"), "type Bad = { [k in some text]: int }"]:
            err = self.invoke(bad, "check", status=3).stderr
            self.assertIn("[k: text]: int", err)
            self.assertIn("& { test: int }", err)
        self.compare("""type Combined = { [k in `a` | `b`]: int } & { test: int }
let row: Combined = { a: 2, b: 3, test: 4 }
print(row.a + row.b + row.test)
""", "9")
        self.compare("""type Counts = { [k: text]: int }
let row: Counts = { test: 2, tries: 3 }
print(row[`test`] or 0)
""", "2")

    def test_mapped_modifiers(self):
        src = """type State = { name: text, count: int }
type View<T> = { readonly [k in keyof T]?: T[k] }
type Mutable<T> = { -readonly [k in keyof T]-?: T[k] }
type Frozen = View<State>
let mut view: Frozen = { count: 3 }
let mut copy: Mutable<Frozen> = { count: 3, name: `W` }
copy.count = 4
print(view.count or 0)
print(copy.count)
"""
        self.compare(src, "3\n4", level=2)
        for write in ["view.count = 5", "view[`count`] = 5"]:
            err = self.invoke(src + write, "check", "--level", "2", status=3).stderr
            self.assertIn("readonly", err)
        for bad in [src.replace(", name: `W`", ""), src.replace("copy.count = 4", "copy.count = true")]:
            self.assertIn("E005", self.invoke(bad, "check", "--level", "2", status=3).stderr)

    def test_mapped_domains(self):
        src = """enum Status {
    Ready
    Waiting
}
type Flags = { [k in Status]: bool }
type Numbers = { [k in text]: int }
type Box<T> = { value: T }
type Summary<T> = { [k in keyof T as `item_{k}`]: T[k] }
let flags: Flags = { Ready: true, Waiting: false }
let counts: Numbers = { seen: 42 }
let row: Summary<Box<int>> = { item_value: 2 }
print(flags.Ready)
print(flags.Waiting)
print(counts[`seen`] or 0)
print(counts[`missing`] or 0)
print(row.item_value)
"""
        self.compare(src, "true\nfalse\n42\n0\n2", level=2)
        for bad in [src.replace("Ready: true", "ready: true"), src.replace("seen: 42", "seen: true"),
                    src.replace("item_value: 2", "item_value: false"), src.replace("flags.Ready", "flags.ready")]:
            self.assertIn("E005", self.invoke(bad, "check", "--level", "2", status=3).stderr)

    def test_mapped_json(self):
        self.compare(r"""type Port = int(1, 65535)
type State = { port: Port, name: text }
type Patch<T> = { [k in keyof T]?: T[k] }
type Update = Patch<State>
let missing = `\{"name":"web"}` as Update or exit `bad`
let state = { port: 443, ...missing }
print(state.port)
let invalid = `\{"port":null}` as Update
if invalid is ValidationError { print(invalid.path) }
let outside = `\{"port":65536}` as Update
if outside is ValidationError { print(outside.path) }
let valid = `\{"port":65535}` as Update or exit `bad`
print(valid.port or 0)
""", "443\nport\nport\n65535", level=2)

    def test_dictionary_presence(self):
        guarded = """type Counters = { [k: text]: int }
fn replace(mut alias: Counters) { alias = {} }
fn get(mut row: Counters, key: text): int {
    if row[key] is null { return 0 }
    return row[key]
}
let mut counts: Counters = { retries: 5 }
print(get(counts, `retries`))
print(get(counts, `missing`))
"""
        self.compare(guarded, "5\n0", level=2)
        for edit in ["replace(row)", "row = {}", "row[key] = 8", "if true { replace(row) }",
                     "let key = `other`"]:
            bad = guarded.replace("return row[key]", edit + "\n    return row[key]")
            failure = self.invoke(bad, "check", "--level", "2", status=3)
            self.assertIn("int?", failure.stderr)
            self.invoke(bad.replace("return row[key]", "return row[key] or 0"), "check", "--level", "2")
        known = guarded.replace("if row[key] is null { return 0 }\n    return row[key]",
                                "if row[`retries`] != null { return row.retries }\n    return 0")
        self.compare(known, "5\n5", level=2)

    def test_strict_checks(self):
        for key, text in [("index_conflict", "outside the text index"), ("missing_key", "int?"),
                          ("known_write", "field assignment")]:
            result = self.invoke(source(key), "check", status=3)
            self.assertIn("E005", result.stderr)
            self.assertIn(text, result.stderr)
        bad_label = source("widened").replace("key_name: `value`", "key_name: `other`")
        self.assertIn("E005", self.invoke(bad_label, "check", status=3).stderr)

    def test_accepted_and_dynamic(self):
        for key in ["widened", "nested"]:
            self.compare(source(key), CASES_BY_ID[key]["stdout"])
        self.compare(source("dynamic_write"), "8", "F005: invalid value for record field: key_name (line 4)")
        self.compare(source("dynamic_write").replace("store(`key_name`)", "store(`more`)"), "8\n8")

    def test_quoted_fields_layout_and_copy(self):
        self.compare("""type Headers = { [`te` + `st`]: int, `x-rate-limit`: int, prpl_member_1: int }
let mut row: Headers = { test: 2, `x-rate-limit`: 9, prpl_member_1: 3 }
let saved = row
print(row.test)
print(row[`test`])
row[`x-rate-limit`] += 1
print(row[`x-rate-limit`])
print(saved[`x-rate-limit`])
print(row.prpl_member_1)
""", "2\n2\n10\n9\n3")

    def test_nested_tag_and_payload_paths(self):
        self.compare(r"""type Success = { kind: `ok`, count: int }
type Failure = { kind: `error`, problem: text }
type Reply = Success | Failure
type Batch = { replies: Reply[] }
let bad = `\{"replies":[\{"kind":"ok","count":1},\{"kind":"other","count":0}]}` as Batch
if bad is ValidationError { print(bad.path) }
let incomplete = `\{"replies":[\{"kind":"error"}]}` as Batch
if incomplete is ValidationError { print(incomplete.path) }
let valid = `\{"replies":[\{"kind":"ok","count":7}]}` as Batch or exit `invalid batch`
let one = valid.replies[0]
if one.kind == `ok` { print(one.count) }
""", "replies[1].kind\nreplies[0].problem\n7")

    def test_open_json_keeps_extra_fields(self):
        self.compare(r"""type Counters = { [k: text]: int | `value`, key_name: `value` }
type Batch = { data: Counters }
let bad = `\{"data":\{"key_name":"other","extra":3}}` as Batch
if bad is ValidationError { print(bad.path) }
let wrong = `\{"data":\{"key_name":"value","extra":true}}` as Batch
if wrong is ValidationError { print(wrong.path) }
let good = `\{"data":\{"key_name":"value","extra":3}}` as Batch or exit `invalid batch`
print(good.data[`key_name`])
print(good.data[`extra`])
""", "data.key_name\ndata.extra\nvalue\n3")

    def test_intersection_and_spread_conflicts(self):
        program = """type Index = { [key: text]: int | `value` }
type Name = { key_name: `value` }
type Row = Index & Name
let first: Row = { key_name: `value`, retries: 3 }
let second: Row = { ...first, retries: 8 }
print(second[`key_name`])
print(second[`retries`])
print(first[`retries`])
"""
        for damaged in [program.replace(" | `value`", ""), program.replace("retries: 8", "retries: true"),
                        program.replace("retries: 8", "key_name: 8")]:
            self.assertIn("E005", self.invoke(damaged, "check", status=3).stderr)
        self.compare(program, "value\n8\n3")
        self.compare(program.replace("Index & Name", "{ ...Name, ...Index }"), "value\n8\n3")

    def test_typed_files_across_regions(self):
        program = r"""use `std/data`
type Counter = { [key: text]: int | `value`, key_name: `value` }
type Batch = { rows: Counter[] }
let mut counter: Counter = { key_name: `value` }
for i in 1..=16 {
    let name = `attempt-{i}`
    counter[name] = i
}
let batch: Batch = { rows: [counter] }
let doc = data.format(batch, `json`) or exit `encode`
write(`batch.json`, doc) or exit `save`
let raw = read(`batch.json`) or exit `load`
let restored = data.parse(raw, `json`) or exit `parse`
let checked = restored as Batch or exit `check`
print(checked.rows[0][`key_name`])
print(checked.rows[0][`attempt-1`])
print(checked.rows[0][`attempt-16`])
let invalid = read(`bad.json`) or exit `load bad sample`
let result = invalid as Batch
if result is ValidationError { print(result.path) }
"""
        (self.path.parent / "bad.json").write_text('{"rows":[{"key_name":"value","attempt":true}]}')
        self.invoke(program, "check")
        for backend in [("--vm",), ("--mem-engine", "tree"), ("--mem-engine", "slab")]:
            with self.subTest(backend=backend):
                result = self.invoke(program, "run", *backend)
                self.assertEqual(result.stdout, "value\n1\n16\nrows[0].attempt\n")
                saved = json.loads((self.path.parent / "batch.json").read_text())
                counters = {f"attempt-{i}": i for i in range(1, 17)}
                self.assertEqual(saved, {"rows": [{"key_name": "value", **counters}]})

    def test_large_projection_bounds(self):
        names = [f"field{i:04}" for i in reversed(range(128))]
        fields = ", ".join(f"{key}: int" for key in names)
        data = {key: int(key[5:]) for key in sorted(names)}
        data["field"] = False
        data["field0001x"] = 42
        raw = json.dumps(data).replace("{", "\\{")
        program = f"""type Source = {{ {fields} }}
type View<T> = {{ [k in keyof T]: T[k] }}
type Full = View<Source>
let row = `{raw}` as Full or exit `invalid`
print(row.field0000, row.field0063, row.field0127)
"""
        self.compare(program, "0 63 127", level=2)
        work = self.path.parent
        self.invoke(program, "build", "--level", "2", "--emit-c", "-o", str(work / "main.c"))
        probe = Path(__file__).with_name("record_index.c").resolve()
        subprocess.run(["gcc", "-O1", "-g", "-std=c11", "-fno-builtin", "-no-pie",
                        "-fsanitize=address,undefined", "-fno-sanitize-recover=all",
                        "-Wl,--wrap=strcmp,--wrap=memcmp", "-I", work, probe,
                        "-lm", "-pthread", "-o", work / "probe"], check=True, cwd=work)
        result = subprocess.check_output([work / "probe"], text=True, cwd=work)
        self.assertEqual(result, "width=4096 maximum=14\n")

    def test_optional_key_and_dictionary_spread(self):
        self.compare("""type Counts = { [k: text]: int, retries?: int }
let first: Counts = { attempts: 3 }
let mut next: Counts = { ...first, attempts: 4 }
print(next[`retries`] or 0)
next[`retries`] = 8
print(next[`retries`])
print(next[`attempts`])
print(first[`attempts`])
""", "0\n8\n4\n3")


if __name__ == "__main__":
    Records.cli = Path(sys.argv.pop(1)).resolve()
    unittest.main()
