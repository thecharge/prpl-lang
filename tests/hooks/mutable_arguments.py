"""Mutation, aliasing and evaluation order cases for the type review."""
from prpl_assets import asset_text
import test_engine_contracts as engines
from test_compiler_cycles import Packages


class Mutable(Packages):
    def test_nested_argument_mutation(self):
        source = asset_text("hooks/mutable_arguments/nested_argument_mutation.prpl")
        result = "4\n4\n4\n1 2\n2\n3 4 4\n"
        self.verify(source, result)
        self.providers(source, result)

    def test_argument_fault(self):
        source = asset_text("hooks/mutable_arguments/argument_fault.prpl")
        self.verify(source, "after=1\n", error="F004", line=9)
        self.providers(source, "after=1\n", "F004: division by zero (line 9)\n")

    def test_piped_mutation(self):
        source = asset_text("hooks/mutable_arguments/piped_mutation.prpl")
        result = "2\n2\n4\n7\n"
        self.verify(source, result)
        self.providers(source, result)
        self.reject(asset_text("hooks/mutable_arguments/piped_mutation_both_reject.prpl"), "E003")
        self.reject(asset_text("hooks/mutable_arguments/piped_mutation_immutable_reject.prpl"), "E003")

    def test_ordered_snapshots(self):
        source = asset_text("hooks/mutable_arguments/ordered_snapshots.prpl")
        result = "-1\n2\n[1] 2\n[2]\n[2] 3\n[3]\n[3, 4]\n[4]\n"
        self.verify(source, result)
        self.providers(source, result)
        self.sanitize(source, result)

    def test_self_update(self):
        source = asset_text("hooks/mutable_arguments/self_update.prpl")
        result = "[1, 2]\n0\n2\n[[1, 2], [2]]\n{ xs: [2, 2], value: 3 }\n[3, 2]\n"
        self.verify(source, result)
        self.providers(source, result)
        self.sanitize(source, result)

    def test_spread_order(self):
        source = asset_text("hooks/mutable_arguments/spread_order.prpl")
        result = "[1] 2\n2 2 3\n\n[2]\n"
        self.verify(source, result)
        self.providers(source, result)
        self.sanitize(source, result)

    def test_generator_parameters(self):
        for call in ("", "let mut n = 0\nlet s = source(n)\n", "let mut n = 0\nprint(collect(source(mut n)))\n"):
            program = asset_text("hooks/mutable_arguments/generator_mut_param.prpl") + call
            errors = self.check_error(program, "E003", ("main.prpl", 1))
            self.assertIn("generator", errors[0]["message"])
            self.assertIn("value parameter", errors[0]["fix"])
            self.assertIn("shared handle", errors[0]["fix"])
        self.verify(asset_text("hooks/mutable_arguments/generator_value_param.prpl"), "[2]\n[2]\n8\n")

    def test_duplicate_writes(self):
        target = asset_text("hooks/mutable_arguments/duplicate_writes_target.prpl")
        local = target + "let mut n = 1\n"
        for first in ("n", "mut n"):
            for second in ("n", "mut n"):
                with self.subTest(first=first, second=second):
                    source = local + f"change({first}, {second})\n"
                    errors = self.check_error(source, "E003", ("main.prpl", 6))
                    self.assertIn("twice", errors[0]["message"])
        self.check_error(target + "fn forward(mut n: int) { change(n, mut n) }\n",
                         "E003", ("main.prpl", 5))
        self.verify(local + "let mut other = n\nchange(n, mut other)\nprint(n, other)\n", "3 4\n")

    def test_kernel_arguments(self):
        prefix = asset_text("hooks/mutable_arguments/kernel_arguments_prefix.prpl")
        for call in ["gpu.run(scale, 1, mut y, y)", "let result = gpu.dispatch(`auto`, scale, 1, y, mut y)"]:
            with self.subTest(call=call):
                self.source.write_text(prefix + call + "\n")
                result = self.invoke(engines.CLI, "check", "--level", "3", self.source, status=3)
                self.assertIn("E003", result.stderr)
                self.assertIn("twice", result.stderr)

    def test_snapshot(self):
        self.verify(asset_text("hooks/mutable_arguments/snapshot.prpl"), "1 2\n[2]\n")

    def test_marker_package(self):
        self.write("pkg.toml", self.manifest("app", {"counter": "./vendor/counter"}))
        self.write("vendor/counter/pkg.toml", self.manifest("counter"))
        self.write("vendor/counter/lib.prpl", "export fn inc(mut r: int) { r += 1 }\n")
        prefix = "use `counter`\n"
        self.reject(prefix + "let x = 1\ncounter.inc(x)\n", "E003")
        initial = prefix + "let mut x=1\ncounter.inc( mut x )\ncounter.inc(x)\nprint(x)\n"
        self.source.write_text(initial)
        self.invoke(engines.CLI, "fmt", self.source)
        formatted = self.source.read_text()
        self.assertIn("counter.inc(mut x)", formatted)
        self.invoke(engines.CLI, "fmt", "--check", self.source)
        self.assertEqual(self.source.read_text(), formatted)
        self.verify(formatted, "3\n")

    def test_invariant(self):
        source = asset_text("hooks/mutable_arguments/invariant.prpl")
        self.check_error(source, "E005", ("main.prpl", 3))
        self.verify(source.replace("mut n: int", "mut n: int?").replace("n += 1", "n = 2")
                    + "print(x)\n", "2\n")
        self.reject(asset_text("hooks/mutable_arguments/invariant_shadow_reject.prpl"), "E003")

    def test_rest(self):
        self.verify(asset_text("hooks/mutable_arguments/rest.prpl"), "15\n")

    def test_effects(self):
        self.verify(asset_text("hooks/mutable_arguments/effects.prpl"), "1\n2\n6\n10\n2\n3\n17\n")

    def test_require_binding(self):
        for decl, argument in (
            ("let r = 1", "r"), ("let r = 1", "mut r"), ("", "1"),
            ("let mut r = 1", "r + 1"), ("let mut row = { n: 1 }", "row.n"),
            ("let mut xs = [1]", "xs[0]"), ("fn value(): int { return 1 }", "value()"),
        ):
            with self.subTest(argument=argument):
                self.reject(f"fn inc(mut n: int) {{ n += 1 }}\n{decl}\ninc({argument})\n", "E003")
        for arg in ("xs", "mut xs", "[1]"):
            with self.subTest(arg=arg):
                self.reject(f"fn f(mut ys: int[]) {{ ys[0] = 9 }}\nlet xs = [1]\nf({arg})\n", "E003")
        for expr in ("show(mut n)", "print(mut n)", "f(mut n)"):
            with self.subTest(expr=expr):
                self.reject(f"fn show(x: int) {{ print(x) }}\nlet f = a => a\nlet mut n = 1\n{expr}\n", "E003")
        for typ in ("int(0, 3)", "text"):
            initial = "`x`" if typ == "text" else "0"
            self.reject(f"fn set(mut n: int) {{ n = 9 }}\nlet mut r: {typ} = {initial}\nset(r)\n", "E005")

    def test_record(self):
        source = asset_text("hooks/mutable_arguments/record.prpl")
        self.verify(source, "100 2\n101 100\n")
        self.providers(source, "100 2\n101 100\n")
        self.sanitize(source, "100 2\n101 100\n")

    def test_nested_and_return(self):
        source = asset_text("hooks/mutable_arguments/nested_and_return.prpl")
        self.verify(source, "12 2 10 1 5\n")
        self.sanitize(source, "12 2 10 1 5\n")

    def test_marker_forwarding(self):
        source = asset_text("hooks/mutable_arguments/marker_forwarding.prpl")
        self.verify(source, "8 0 9\n")
        self.providers(source, "8 0 9\n")

    def test_optional_tail(self):
        self.verify(asset_text("hooks/mutable_arguments/optional_tail.prpl"), "6\n")

    def test_shadow(self):
        self.verify(asset_text("hooks/mutable_arguments/shadow.prpl"), "9\n3\n")
