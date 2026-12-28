"""Exercise PRPL's type contract through both local execution engines."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from prpl_assets import asset_text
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
        body = asset_text("hooks/test_indexed_records/write_paths_body.prpl")
        prefix = asset_text("hooks/test_indexed_records/write_paths_prefix.prpl")
        for program in [body, body.replace(": Entry", "")]:
            for args in [("--vm",), (), ("--optimize",)]:
                with self.subTest(engine=args, program=program):
                    run = self.invoke(prefix + program, "run", "--level", "2", *args)
                    self.assertEqual(run.stdout, "index\n5 6 5 9 5\n1 1 1 1 2\n")
                    self.assertEqual(run.stderr, "")

    def test_write_limits_and_unsupported_targets(self):
        prefix = asset_text("hooks/test_indexed_records/write_limits_prefix.prpl")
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
        self.compare(asset_text("hooks/test_indexed_records/mapped_combined.prpl"), "9")
        self.compare(asset_text("hooks/test_indexed_records/mapped_counts.prpl"), "2")

    def test_mapped_modifiers(self):
        src = asset_text("hooks/test_indexed_records/mapped_modifiers.prpl")
        self.compare(src, "3\n4", level=2)
        for write in ["view.count = 5", "view[`count`] = 5"]:
            err = self.invoke(src + write, "check", "--level", "2", status=3).stderr
            self.assertIn("readonly", err)
        for bad in [src.replace(", name: `W`", ""), src.replace("copy.count = 4", "copy.count = true")]:
            self.assertIn("E005", self.invoke(bad, "check", "--level", "2", status=3).stderr)

    def test_mapped_domains(self):
        src = asset_text("hooks/test_indexed_records/mapped_domains.prpl")
        self.compare(src, "true\nfalse\n42\n0\n2", level=2)
        for bad in [src.replace("Ready: true", "ready: true"), src.replace("seen: 42", "seen: true"),
                    src.replace("item_value: 2", "item_value: false"), src.replace("flags.Ready", "flags.ready")]:
            self.assertIn("E005", self.invoke(bad, "check", "--level", "2", status=3).stderr)

    def test_mapped_json(self):
        self.compare(asset_text("hooks/test_indexed_records/mapped_json.prpl"), "443\nport\nport\n65535", level=2)

    def test_dictionary_presence(self):
        guarded = asset_text("hooks/test_indexed_records/dictionary_presence.prpl")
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
        self.compare(asset_text("hooks/test_indexed_records/quoted_fields_layout_and_copy.prpl"), "2\n2\n10\n9\n3")

    def test_nested_tag_and_payload_paths(self):
        self.compare(asset_text("hooks/test_indexed_records/nested_tag_and_payload_paths.prpl"), "replies[1].kind\nreplies[0].problem\n7")

    def test_open_json_keeps_extra_fields(self):
        self.compare(asset_text("hooks/test_indexed_records/open_json_keeps_extra_fields.prpl"), "data.key_name\ndata.extra\nvalue\n3")

    def test_intersection_and_spread_conflicts(self):
        program = asset_text("hooks/test_indexed_records/intersection_and_spread_conflicts.prpl")
        for damaged in [program.replace(" | `value`", ""), program.replace("retries: 8", "retries: true"),
                        program.replace("retries: 8", "key_name: 8")]:
            self.assertIn("E005", self.invoke(damaged, "check", status=3).stderr)
        self.compare(program, "value\n8\n3")
        self.compare(program.replace("Index & Name", "{ ...Name, ...Index }"), "value\n8\n3")

    def test_typed_files_across_regions(self):
        program = asset_text("hooks/test_indexed_records/typed_files_across_regions.prpl")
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
        program = (
            asset_text("hooks/test_indexed_records/large_projection_bounds.prpl")
            .replace("__FIELDS__", fields)
            .replace("__RAW__", raw)
        )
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
        self.compare(asset_text("hooks/test_indexed_records/optional_key_and_dictionary_spread.prpl"), "0\n8\n4\n3")


if __name__ == "__main__":
    Records.cli = Path(sys.argv.pop(1)).resolve()
    unittest.main()
