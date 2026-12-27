"""Exercise whole-body switches, constructor errors and strict diagnostic attribution."""

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import mutation_schemata as schema

SOURCE = Path("crates/prpl-backend-c11/src/test_bundle.rs")


def one_line(line, text, part):
    start = text.index(part) + 1
    return dict(start=dict(line=line, column=start), end=dict(line=line, column=start + len(part)))


class SwitchTests(unittest.TestCase):
    def test_opaque_iterator_replacements_match_standalone_rustc(self):
        body = "values.iter()"
        function = "fn read(values: &[u8]) -> impl Iterator<Item = &u8> { " + body + " }"
        source = function + "\n#[test] fn rows() { assert_eq!(read(&[1, 2]).count(), 2); }\n"
        signature = dict(return_type="-> impl Iterator<Item = &u8>", span=one_line(1, function, function))
        replacements = {"empty": "::std::iter::empty()", "one": "::std::iter::once(&values[0])",
                        "wrong": "::std::iter::once(Box::leak(Box::new(1u8)))"}
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            path = root / "probe.rs"
            rows = []
            for name, replacement in replacements.items():
                path.write_text(source.replace(body, replacement))
                result = subprocess.run(["rustc", "--edition=2024", "--test", "--emit=metadata",
                                         path, "-o", root / "probe.rmeta"], capture_output=True, timeout=30)
                self.assertEqual(result.returncode, int(name == "wrong"), result.stderr)
                if name == "wrong":
                    self.assertIn(b"E0271", result.stderr)
                rows.append(dict(name=name, file=str(path), replacement=replacement,
                                 function=signature, span=one_line(1, function, body)))
            path.write_text(source)
            report = schema.replay(path, rows, root)
            self.assertEqual(report["compiler_errors"], {"wrong": "E0271"})
            self.assertEqual(report["caught"], {"empty": ["rows"], "one": ["rows"]})
            unsupported = dict(signature, return_type="-> impl Clone")
            with self.assertRaisesRegex(ValueError, "opaque"):
                schema.render(source, {1: dict(rows[0], function=unsupported)})

    def test_nested_function_and_constant_switch_independently(self):
        flag = "    pub const BIT: u16 = 1 << 4;"
        local = "fn local() -> u16 { 3 }"
        outer = "fn total() -> u16 { " + local + " Flags::BIT + local() }"
        source = "\n".join(["struct Flags;", "impl Flags {", flag, "}", outer,
                            "#[test] fn total_is_nineteen() { assert_eq!(total(), 19); }"])
        rows = [
            dict(name="shift", span=one_line(3, flag, "<<"), replacement=">>", function=None),
            dict(name="local", span=one_line(5, outer, "3"), replacement="6",
                 function=dict(span=one_line(5, outer, local))),
            dict(name="sum", span=one_line(5, outer, "+"), replacement="-",
                 function=dict(span=one_line(5, outer, outer))),
            dict(name="type", span=one_line(5, outer, "3"), replacement="false",
                 function=dict(span=one_line(5, outer, local))),
        ]
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "probe.rs"
            path.write_text(source)
            result = schema.replay(path, [dict(r, file=str(path)) for r in rows], Path(work))
        self.assertEqual(result["compiler_errors"], {"type": "E0308"})
        self.assertEqual(result["caught"], {key: ["total_is_nineteen"] for key in ["local", "sum", "shift"]})
        self.assertEqual(result["compiler_invocations"], 2)

    def test_reference_only_module_and_sparse_retry(self):
        constant = "pub const MASK: u8 = 1 << 2;"
        row = dict(name="shift", file="flag.rs", span=one_line(1, constant, "<<"),
                   replacement=">>", function=None)
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / "flag.rs").write_text(constant)
            caller = root / "caller.rs"
            caller.write_text("fn value() -> u8 { Alias::MASK }")
            rendered = schema.render_inventory({37: row}, root)
            self.assertEqual(rendered["flag.rs"].names, {37: "shift"})
            self.assertIn("Alias::__prpl_case_mask()", rendered["caller.rs"].text)
            self.assertEqual(rendered["caller.rs"].arms, {})
            caller.write_text("fn value() -> u8 { MASK }")
            with self.assertRaisesRegex(ValueError, "Unqualified"):
                schema.render_inventory([row], root)
            with self.assertRaisesRegex(ValueError, "Invalid source path"):
                schema.render_inventory([dict(row, file="../outside.rs")], root)

    def test_cargo_cannot_attribute_errors_from_another_file_or_the_baseline(self):
        variants = {"lib.rs": schema.Schema("answer = 4;\n" * 20, {4: range(11, 14), 8: range(19, 20)}, {},
                                             {4: ((12, 10), (12, 11)), 8: ((19, 10), (19, 11))})}

        def error(*locations):
            spans = [dict(is_primary=True, file_name=path, line_start=line, line_end=line,
                          column_start=10, column_end=11, text=[dict(text="answer = 4;")])
                     for path, line in locations]
            note = dict(code=dict(code="E0308"), level="error", spans=spans, message="mismatched types")
            return json.dumps(dict(reason="compiler-message", message=note))

        valid = error(("lib.rs", 12))
        self.assertEqual(schema.rejected_inventory(variants, valid, ROOT), {4: "E0308"})
        for invalid in [error(("lib.rs", 14)), error(("other.rs", 12)), error(("lib.rs", 11)),
                        error(("lib.rs", 12), ("lib.rs", 19))]:
            with self.assertRaises(ValueError):
                schema.rejected_inventory(variants, valid + "\n" + invalid, ROOT)

    def test_exact_cargo_inventory_and_recovery(self):
        rows = json.loads(subprocess.check_output(
            ["cargo", "mutants", "--list", "--json", "--file", str(SOURCE)], cwd=ROOT))
        self.assertGreaterEqual(len(rows), 10)
        started = time.monotonic()
        with tempfile.TemporaryDirectory() as work:
            result = schema.replay(SOURCE, rows, Path(work))
        self.assertEqual(len(result["caught"]) + len(result["compiler_errors"]), len(rows))
        self.assertGreaterEqual(len(result["caught"]), 8)
        self.assertEqual(result["compiler_invocations"], 2)
        self.assertTrue(all(value == "E0277" for value in result["compiler_errors"].values()))
        self.assertTrue(all("Default::default()" in name for name in result["compiler_errors"]))
        for row in rows:
            if row["function"]["function_name"] == "parts":
                self.assertIn(row["name"], result["caught"])
        print(json.dumps({**result, "seconds": time.monotonic() - started}))

    def test_invalid_span_or_compiler_failure_cannot_count(self):
        with self.assertRaises(ValueError):
            schema.offsets("abc", dict(start=dict(line=1, column=1), end=dict(line=1, column=8)))
        with self.assertRaises(ValueError):
            schema.rejected(schema.Schema("", {}, {}), '{"level":"error","message":"disk full","spans":[]}')
        with self.assertRaises(ValueError):
            schema.body("", dict(name="constant", function=None))

    def test_documentation_braces_do_not_capture_the_function_body(self):
        doc = "/// Example loop {"
        function = "fn yes() -> bool { true }"
        text = doc + "\n" + function + "\n"
        row = dict(name="documented", replacement="false", span=one_line(2, function, "true"),
                   function=dict(span=dict(start=dict(line=1, column=1), end=dict(line=2, column=len(function)+1))))
        result = schema.render(text, {1: row})
        self.assertTrue(result.text.startswith(doc + "\nfn yes() -> bool {\nmatch "))
        self.assertEqual(result.text.count("///"), 1)
        self.assertEqual(result.text.count("PRPL_RUST_ACTIVATION"), 1)

    def test_diagnostic_labels_are_narrow(self):
        for label in ["E0308", schema.LET_CHAIN, "arithmetic_overflow"]:
            self.assertTrue(schema.valid_rejection(label))
        for label in ["error", "E030", "E03088", "overflow", "E0308 compiler", None]:
            self.assertFalse(schema.valid_rejection(label))

    def test_passing_mutation_cannot_count(self):
        source = "fn yes() -> bool { true }\n#[test] fn check() { assert!(yes()); }\n"
        start = dict(line=1, column=20)
        row = dict(name="equivalent", function=dict(span=dict(
            start=dict(line=1, column=1), end=dict(line=1, column=26))),
            span=dict(start=start, end=dict(line=1, column=24)), replacement="true")
        with tempfile.TemporaryDirectory() as work:
            path = Path(work) / "probe.rs"
            path.write_text(source)
            mutation = dict(row, file=path.as_posix())
            other = dict(mutation, name="opposite", replacement="false")
            with self.assertRaisesRegex(ValueError, "Missing detection for equivalent"):
                schema.replay(path, [other, mutation], Path(work))


if __name__ == "__main__":
    unittest.main()
