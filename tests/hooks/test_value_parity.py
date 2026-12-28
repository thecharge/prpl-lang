"""Independent expectations for repeated values, boundaries and rendering in B11."""
from pathlib import Path
import sys
import unittest

from prpl_assets import asset_text
import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()

LAST = 9223372036854775807
FINAL = (
    asset_text("hooks/test_value_parity/ranges_final.prpl")
    .replace("__LAST_MINUS_2__", str(LAST - 2))
    .replace("__LAST_MINUS_1__", str(LAST - 1))
    .replace("__LAST__", str(LAST))
)
FINAL_OUTPUT = "".join(f"{LAST - n}\n" for n in (2, 1, 0, 0, 1)) + "done\n"


class Ranges(engines.Engines):
    def test_limit(self):
        self.verify(FINAL, FINAL_OUTPUT)
        self.sanitize(FINAL, FINAL_OUTPUT)

    def test_collected(self):
        program = asset_text("hooks/test_value_parity/ranges_collected.prpl").replace("__LAST__", str(LAST))
        output = f"{list(range(LAST - 2, LAST + 1))}\n[{LAST - 2}, {LAST}]\n[{LAST}]\n[]\n[false, false]\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_cap(self):
        program = asset_text("hooks/test_value_parity/ranges_cap.prpl").replace("__LAST__", str(LAST))
        output = f"{list(range(LAST - 4, LAST + 1))} [{LAST}] [] [{LAST - 2}]\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_bound_order(self):
        self.verify(asset_text("hooks/test_value_parity/ranges_bound_order.prpl"), "2\n3\n2\n3\n4\n6\n4\n5\n")

    def test_large_span(self):
        # The number of values does not fit in i64. A break must not count them.
        self.verify(
            asset_text("hooks/test_value_parity/ranges_large_span.prpl").replace("__LAST__", str(LAST)),
            f"-{LAST}\n",
        )


class Streams(engines.Engines):
    def test_source_fault(self):
        source = asset_text("hooks/test_value_parity/streams_source_fault.prpl")
        result = "1\nclose source\ndone\n"
        self.verify(source, result, error="F004", line=4)
        self.providers(source, result, "F004: division by zero (line 4)\n")
        nested = asset_text("hooks/test_value_parity/streams_source_fault_nested.prpl")
        result = "closed inner\nclosed outer\ndone\n"
        self.verify(nested, result, error="F004", line=7)
        self.providers(nested, result, "F004: division by zero (line 7)\n")

    def test_source_stops_on_fault(self):
        template = asset_text("hooks/test_value_parity/streams_source_stops_on_fault.prpl")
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
        base = asset_text("hooks/test_value_parity/streams_failing_cleanup.prpl")
        for suffix, invocation in (
            ("yield int", "for value in numbers(1, DIVISOR) { print(value) }"),
            ("int", "print(numbers(1, DIVISOR))"),
        ):
            step = "yield" if suffix == "yield int" else "return"
            template = (
                base.replace("__SUFFIX__", suffix)
                .replace("__STEP__", step)
                .replace("__INVOCATION__", invocation)
            )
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
        source = asset_text("hooks/test_value_parity/streams_local_defer.prpl")
        result = ('closed item0\n["item0"]\nclosed item0\nclosed item1\n'
                  'closed item2\n["item0", "item1", "item2"]\n')
        self.verify(source, result)
        self.sanitize(source, result)
        self.providers(source, result)

    def test_nested_cleanup(self):
        source = asset_text("hooks/test_value_parity/streams_nested_cleanup.prpl")
        result = "item 1\ninner\nouter\n[1]\n"
        self.verify(source, result)
        self.sanitize(source, result)
        self.providers(source, result)

    def test_generator_exits(self):
        self.verify(
            asset_text("hooks/test_value_parity/streams_generator_exits_for.prpl"),
            "zero\nouter 0\nskip\nouter 1\nouter 2\nstop\nouter 3\nfinish\n[-1, 0, 2]\n",
        )
        self.verify(
            asset_text("hooks/test_value_parity/streams_generator_exits_while.prpl"),
            "end 1\nend 2\nend 3\n[1, 2, 3]\n",
        )

    def test_parameter_setup_on_first_pull(self):
        self.verify(
            asset_text("hooks/test_value_parity/streams_param_setup_default.prpl"),
            "saved\ndefault\n[3]\ndefault\n[3]\n[4]\n",
        )
        self.verify(
            asset_text("hooks/test_value_parity/streams_param_setup_point.prpl"),
            "[3, 1, 2]\n[3, 1, 2]\n",
        )

    def test_shadowed_frame_values(self):
        source = asset_text("hooks/test_value_parity/streams_shadowed_frame.prpl")
        result = "inside 3\nend 2\n[3, 2]\n"
        self.verify(source, result)
        self.sanitize(source, result)
        self.providers(source, result)
        self.verify(asset_text("hooks/test_value_parity/streams_shadowed_nested_loops.prpl"), "out 0\nout 1\n[2, 3, 0, 2, 3, 1]\n")
        self.verify(asset_text("hooks/test_value_parity/streams_shadowed_param.prpl"), "[2, 1]\n")
        self.verify(asset_text("hooks/test_value_parity/streams_shadowed_vec.prpl"), "[6, 2]\n")

    def test_iteration_patterns(self):
        self.verify(asset_text("hooks/test_value_parity/streams_iter_record_pattern.prpl"), "[3, 7]\n")
        self.verify(asset_text("hooks/test_value_parity/streams_iter_list_pattern.prpl"), "[3, 7]\n")
        self.verify(asset_text("hooks/test_value_parity/streams_iter_cap_pattern.prpl"), "10\n[5, 9]\n")
        self.verify("""print(for [a,b] in [[1,2],[3,4]] cap 2 { yield a+b })
""", "[3, 7]\n")

    def test_saved_arguments(self):
        self.verify(asset_text("hooks/test_value_parity/streams_saved_args_default.prpl"), "saved\n", error="F005", line=5)
        self.verify(asset_text("hooks/test_value_parity/streams_saved_args_rest.prpl"), "[1, 2, 3]\n[1, 2, 3]\n[4]\n[5, 6, 7]\n")
        self.verify(asset_text("hooks/test_value_parity/streams_saved_args_list_copy.prpl"), "[1]\n[1]\n[9, 2]\n")

    def test_unused(self):
        self.verify(asset_text("hooks/test_value_parity/streams_unused.prpl"), "end\n")

    def test_item_type(self):
        self.reject("""fn values(): yield int { yield 1 }
for n in values() { print(1 / n) }
""", "E009")

    def test_fault_cleanup(self):
        source = asset_text("hooks/test_value_parity/streams_fault_cleanup.prpl")
        for statement in (
            "for n in iter { print(div(1, n)) }",
            "print(collect(map(iter, n => div(1, n))))",
        ):
            with self.subTest(statement=statement):
                self.verify(source % statement, "closed\ndone\n", error="F004", line=8)

    def test_writers(self):
        program = asset_text("hooks/test_value_parity/streams_writers.prpl")
        output = "1\nclose\n" + "1\n2\nclose\n" * 5 + "2\n"
        self.verify(program, output)
        self.sanitize(program, output)
        self.assertEqual((self.work / "one.csv").read_text().splitlines(), ["id", "1"])
        for suffix in ("tsv", "psv"):
            self.assertEqual((self.work / f"all.{suffix}").read_text().splitlines(), ["id", "1", "2"])

    def test_return(self):
        self.verify(asset_text("hooks/test_value_parity/streams_return.prpl"), "closed\n1\n")

    def test_consumers(self):
        program = asset_text("hooks/test_value_parity/streams_consumers.prpl")
        full = "emit1\nemit2\nemit3\nemit4\nclose\n[1, 2, 3, 4]\n"
        output = "start\n[]\nemit1\nemit2\nclose\n[1, 2]\n" + full * 2 + "end\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_partial(self):
        program = asset_text("hooks/test_value_parity/streams_partial.prpl")
        output = "0\n1\nclosed\n" + "closed\n[0, 1, 2, 3, 4]\n" * 2
        self.verify(program, output)
        self.sanitize(program, output)

    def test_derived(self):
        self.verify(
            asset_text("hooks/test_value_parity/streams_derived.prpl"),
            "[2, 4]\n[6, 7, 8, 9, 10]\n[2, 4]\n[2, 3, 4, 5, 6]\n",
        )

    def test_nested(self):
        program = asset_text("hooks/test_value_parity/streams_nested.prpl")
        output = "inner\nouter\n[10]\ninner\ninner\nouter\n[10, 11, 12, 10, 11, 12]\n"
        self.verify(program, output)
        self.sanitize(program, output)

    def test_exhaustion(self):
        self.verify(asset_text("hooks/test_value_parity/streams_exhaustion.prpl"), "empty\n[]\n" * 2)


class Records(engines.Engines):
    def test_text_keys(self):
        program = asset_text("hooks/test_value_parity/records_text_keys.prpl")
        self.verify(program, "10 null x 7\nx\nnull null null\n")
        self.sanitize(program, "10 null x 7\nx\nnull null null\n")

    def test_index_error(self):
        self.verify("let a = [1]\nlet n = 2\nprint(a[n])\n", "", error="F003", line=3)


class Rendering(engines.Engines):
    def test_validation(self):
        self.verify(
            asset_text("hooks/test_value_parity/rendering_validation.prpl"),
            "ValidationError(expected int)\nValidationError(must be from 1 to 2)\nValidationError(expected bool)\n",
        )

    def test_plain_numbers(self):
        self.verify("""print(1e16)
print([0.1, 1.0, -0.0, 1.0000000000000002, 1e-8, -1.7e18])
""", "10000000000000000.0\n[0.1, 1.0, 0.0, 1.0000000000000002, 0.00000001, -1700000000000000000.0]\n")

    def test_json_numbers(self):
        program = asset_text("hooks/test_value_parity/rendering_json_numbers.prpl")
        result = ("[0.1,1.0,-0.0,0.00001,1e-6,-8e-7,1000000000000000.0,1e+16,-1.7e+18]\n"
                  "[1.0000000000000002,5e-324,1.7976931348623157e+308]\n")
        self.verify(program, result)
        self.sanitize(program, result)


class Tables(engines.Engines):
    def test_initial_mark(self):
        (self.work / "input.csv").write_bytes(
            "\ufeffname,id\r\nAda,1\r\nBo\ufeffb,2\r\n".encode())
        self.verify(asset_text("hooks/test_value_parity/tables_initial_mark.prpl"), "1 Ada\n2 Bo\ufeffb\n")

    def test_quoted_header(self):
        (self.work / "input.csv").write_bytes(
            '\ufeff"id","name"\r\n12,"B, C"\r\n23,"D""E"\r\n'.encode())
        program = asset_text("hooks/test_value_parity/tables_quoted_header.prpl")
        self.verify(program, 'B, C D"E 23\n')
        self.sanitize(program, 'B, C D"E 23\n')

    def test_later_header(self):
        (self.work / "input.csv").write_text("id,\ufeffname\n1,Ada\n")
        self.verify(asset_text("hooks/test_value_parity/tables_later_header.prpl"), "true\n")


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
        program = asset_text("hooks/test_value_parity/repeat_exact_content.prpl")
        expected = "2000000\ntrue\n200002\ntrue\né🪴é🪴é🪴\n0\n0\n0\n"
        self.verify(program, expected)
        self.sanitize(program, expected)

    def test_charge_before_allocation_and_recover(self):
        program = asset_text("hooks/test_value_parity/repeat_charge_and_recover.prpl")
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
        program = asset_text("hooks/test_value_parity/budget_collection_size_and_unwind.prpl")
        output = "20000\n20000\n-1\n20000\n"
        self.verify(program, output)
        self.sanitize(program, output)


if __name__ == "__main__":
    unittest.main()
