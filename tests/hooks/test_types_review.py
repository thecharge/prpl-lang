"""Independent expectations for the December type review and its runtime paths."""
import unittest
from pathlib import Path
import sys
from prpl_assets import asset_text
import test_engine_contracts as engines
from test_compiler_cycles import Packages
from mutable_arguments import Mutable

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Collectors(engines.Engines):
    def test_wave_exit(self):
        template = asset_text("hooks/test_types_review/collectors_wave_exit.prpl")
        for cap in (1, 2, 4):
            for end in (0, 4, 5, 7):
                with self.subTest(cap=cap, end=end):
                    program = template.replace("CAP", str(cap)).replace("END", str(end))
                    self.verify(program, str([i for i in range(end) if i != 2]) + "\n")

    def test_wave_cleanup(self):
        program = asset_text("hooks/test_types_review/collectors_wave_cleanup.prpl")
        wanted = "cleanup 0\ncleanup 1\ncleanup 2\ncleanup 3\n[0, 1, 20, 21]\n"
        self.verify(program, wanted)
        self.sanitize(program, wanted, ordered=True)
        self.verify(program + "print([0][2])\n", wanted, "F003", 11)

    def test_statement_yields(self):
        self.verify(asset_text("hooks/test_types_review/collectors_statement_yields.prpl"), "[0, 1, 10, 11]\n[]\n[6, 8, 10, 12]\n")

    def test_while_yields(self):
        self.verify(asset_text("hooks/test_types_review/collectors_while_yields.prpl"), "[0, 1, 10, 11]\n")

    def test_generator_isolation(self):
        self.verify(asset_text("hooks/test_types_review/collectors_generator_isolation.prpl"), "[2, 4, 22, 24]\n")


class Aliases(engines.Engines):
    def test_isolated_scalar(self):
        template = asset_text("hooks/test_types_review/aliases_isolated_scalar.prpl")
        for ty, value, expected in (("int", "42", "42"), ("float", "2.5", "2.5"),
                                    ("text", "`key`", "key"), ("bool", "true", "true")):
            with self.subTest(ty=ty):
                program = template.replace("__TY__", ty).replace("__VALUE__", value)
                self.verify(program, expected+"\n")

    def test_scalars(self):
        types = asset_text("hooks/test_types_review/aliases_scalars_types.prpl")
        functions = asset_text("hooks/test_types_review/aliases_scalars_functions.prpl")
        tail = asset_text("hooks/test_types_review/aliases_scalars_tail.prpl")
        for declarations in (True, False):
            with self.subTest(declarations_first=declarations):
                self.verify((types+functions if declarations else functions+types) + tail, "42\n2.5\nhi Ada\ntrue\n")

    def test_range(self):
        head = asset_text("hooks/test_types_review/aliases_range_head.prpl")
        self.verify(head + "print(checked(number(9)))\n", "9\n")
        self.verify(head + "print(checked(number(10)))\n", "", "F005:", 3)


class ValueRules(engines.Engines):
    """Examples from the language decisions, with independent expected results."""

    def test_elementwise(self):
        template = asset_text("hooks/test_types_review/value_rules_elementwise.prpl")
        for shape in ("int[]", "int[2]"):
            with self.subTest(shape=shape):
                self.verify(template.replace("__SHAPE__", shape), "[4, 6]\n[2, 2]\n[3, 8]\n[1, 2, 3, 4]\n")

    def test_present(self):
        head = asset_text("hooks/test_types_review/value_rules_present_head.prpl")
        self.verify(head + "print(matches(null))\nprint(matches(1))\nprint(matches(0))\n",
                    "false\ntrue\nfalse\n")
        for op in ("==", "!=", "<"):
            with self.subTest(op=op):
                self.reject(f"fn bad(x: int?): bool {{ return x {op} 1 }}\n", "E005")

    def test_context(self):
        self.reject("let xs = [1, true]\n", "E005")
        self.verify(asset_text("hooks/test_types_review/value_rules_context.prpl"), "2\n3\n")

    def test_recovery(self):
        self.reject("let bad = write(`out`, `row`) or `rejected`\n", "E005")
        self.assertFalse((self.work / "out").exists())
        self.verify(asset_text("hooks/test_types_review/value_rules_recovery.prpl"), "42\n-1\n")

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
        program = asset_text("hooks/test_types_review/data_rules_shadow_initializers.prpl")
        result = "2\n1\n3\n2\n"
        self.verify(program, result)
        self.sanitize(program, result)
        self.verify(asset_text("hooks/test_types_review/data_rules_shadow_return.prpl"), "3\n")

    def test_scopes(self):
        self.reject("let a = 1\nlet a = 2\nprint(a)\n", "E014")
        self.verify(asset_text("hooks/test_types_review/data_rules_scopes.prpl"), "2\n1\n")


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
        self.verify(asset_text("hooks/test_types_review/operands_incompatible_equality.prpl"), "true\nfalse\ntrue\ntrue\n")

    def test_text_numbers(self):
        for expr in ("s + 1", "1 + s"):
            for param, value in [("s: text", "s"), ("r: {s: text}", "r.s")]:
                with self.subTest(expr=expr, param=param):
                    body = expr.replace("s", value)
                    self.reject(f"fn bad({param}): text {{ return {body} }}\n", "E005")
        self.verify("let n = 1\nprint(`a` + `{n}`)\nprint(`{n}` + `a`)\n", "a1\n1a\n")

    def test_join(self):
        source = asset_text("hooks/test_types_review/operands_join.prpl")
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
        source = self.head + asset_text("hooks/test_types_review/map_reads_default_and_guards.prpl")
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
        self.verify(asset_text("hooks/test_types_review/return_values_integer_null.prpl"), "7\n-1\n")


class Totals(engines.Engines):
    def test_checked_boundaries(self):
        source = asset_text("hooks/test_types_review/totals_checked_boundaries.prpl")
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
        source = self.head + asset_text("hooks/test_types_review/callbacks_arguments_and_results.prpl")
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
        self.verify(call + asset_text("hooks/test_types_review/callbacks_generic_and_higher_order.prpl"), "2\nz!\n[2, 3]\n")

    def test_inference_order(self):
        head = "fn apply<T, U>(f: fn(T): U, x: T): U { return f(x) }\n"
        for expr in ("apply(n => n + `bad`, 2)", "apply(n => n + 1, `bad`)",
                     "apply(n => n + 1, true)"):
            with self.subTest(expr=expr):
                self.reject(head + f"print({expr})\n", "E005")
        self.reject("print(((x: int) => x + 1)(`bad`))\n", "E005")
        self.verify(head + asset_text("hooks/test_types_review/callbacks_inference_order.prpl"), "ok!\n3\n[2, 3]\n42 4\n")

    def test_methods(self):
        for expr in ("[1].some(x => x)", "[1].every((x: text) => true)",
                     "[1].find(x => 0)", "[1].reduce(0, x => x)",
                     "[1].reduce(0, (a, x) => `bad`)",
                     "[1].reduce(``, (a, x) => a + x)"):
            with self.subTest(expr=expr):
                self.reject(f"print({expr})\n", "E005")
        self.verify(asset_text("hooks/test_types_review/callbacks_methods.prpl"), "true true\n6\n3\n")

    def test_bound_and_lexical(self):
        for bad in ("let f: fn(int): int = n => n + `x`",
                    "let f = n => n + `x`\nprint(ap(f))",
                    "let f = n => n > 0 ? 1 : `x`\nprint(ap(f))",
                    "let f = n => { if n == 0 { return }\nreturn n }\nprint(ap(f))"):
            with self.subTest(bad=bad):
                self.reject(self.head + bad + "\n", "E005")
        self.verify(self.head + asset_text("hooks/test_types_review/callbacks_bound_and_lexical.prpl"), "5\n")

    def test_parameter_order_and_variance(self):
        header = "fn pair(f: fn(text, int): int): int { return f(`x`, 3) }\n"
        self.reject(header + "print(pair((s, i) => s + i))\n", "E005")
        self.reject(header + "print(pair((s, i) => s))\n", "E005")
        self.verify(header + asset_text("hooks/test_types_review/callbacks_parameter_order_and_variance.prpl"), "4\n5\n")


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
        self.verify(prelude + asset_text("hooks/test_types_review/callable_values_shadow.prpl"), "10\nouter\n")


class Parameters(engines.Engines):
    def test_parameter_setup_order(self):
        self.verify(asset_text("hooks/test_types_review/parameters_setup_order_text.prpl"), "", error="F005", line=5)
        self.verify(asset_text("hooks/test_types_review/parameters_setup_order_int.prpl"), "", error="F005", line=5)
        self.verify("""fn f(a: int, b: int = 2*a): int { return b }
print(f(11))
""", "22\n")
        self.verify(asset_text("hooks/test_types_review/parameters_setup_order_point.prpl"), "3\n")

    def test_invalid_argument_precedes_later_defaults(self):
        template = asset_text("hooks/test_types_review/parameters_invalid_arg_precedes_defaults.prpl")
        for result, body, use in (
            ("int", "return b", "f(t)"),
            ("yield int", "yield b", "collect(f(t))[0]"),
        ):
            with self.subTest(result=result):
                program = template.replace("__RESULT__", result).replace("__BODY__", body).replace("__USE__", use)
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
        self.verify(asset_text("hooks/test_types_review/parameters_spread_position.prpl"), "1\n10\n")

    def test_duplicates(self):
        for params in ("a: int, a: int", "a: int, a: text = `s`",
                       "a: int, [a]: int[]", "[a, a]: int[]",
                       "a: int, {v: a}: {v: int}", "[a, ...a]: int[]",
                       "{x: a, y: a}: {x: int, y: int}"):
            with self.subTest(params=params):
                self.reject(f"fn f({params}) {{}}\n", "E014")
        self.reject("let twice = (x, x) => x\n", "E014")

    def test_call_scope(self):
        source = asset_text("hooks/test_types_review/parameters_call_scope.prpl")
        self.verify(source, "default\n21\n8\n6\n")
        self.providers(source, "default\n21\n8\n6\n")

    def test_optional_tail(self):
        self.verify(asset_text("hooks/test_types_review/parameters_optional_tail_greet.prpl"), "anon!0\nAda!0\nB?3\n")
        self.verify(asset_text("hooks/test_types_review/parameters_optional_tail_value.prpl"), "10\n99\n4\n")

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
        self.verify(asset_text("hooks/test_types_review/parameters_names.prpl"), "10\n2\n")


class TextParameters(Packages):
    def test_endpoints(self):
        program = asset_text("hooks/test_types_review/text_parameters_endpoints.prpl")
        self.verify(program, "é é☀\n🤖🤖 é\n")
        self.providers(program, "é é☀\n🤖🤖 é\n")

    def test_guards(self):
        prefix = asset_text("hooks/test_types_review/text_parameters_guards_prefix.prpl")
        for ty, detail in [("text(1, 2)", "F005:"), ("Label", "F005: expected one or two")]:
            for value in ("", "é☀x"):
                with self.subTest(ty=ty, value=value):
                    body = f"fn use_text(t: {ty}) {{ print(`entered`, t) }}\n"
                    self.verify(prefix + body + f"use_text(get(`{value}`))\n", "", detail, 4)

    def test_defaults(self):
        self.verify(asset_text("hooks/test_types_review/text_parameters_defaults.prpl"), "ok\n", "F005:", 2)

    def test_omitted_and_discarded(self):
        self.verify(asset_text("hooks/test_types_review/text_parameters_omitted.prpl"), "missing\nmissing\né\n", "F005:", 2)
        self.verify("""fn emit(_: text(1, 2)) { print(`entered`) }
emit(`bad`)
""", "", "F005:", 1)

    def test_optional_annotation(self):
        self.verify(asset_text("hooks/test_types_review/text_parameters_optional_annotation.prpl"), "missing\né\n", "F005:", 2)

    def test_mutable_alias(self):
        self.check_error(asset_text("hooks/test_types_review/text_parameters_mutable_alias.prpl"), "E005", ("main.prpl", 4))

    def test_reassignment(self):
        self.verify(asset_text("hooks/test_types_review/text_parameters_reassignment.prpl"), "ok\n", "F005:", 6)


if __name__ == "__main__":
    unittest.main()
