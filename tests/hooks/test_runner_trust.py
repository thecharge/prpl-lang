"""Compare the released runner with the same cases in both alpha.8 engines."""
import json
import re
import unittest

from prpl_assets import asset_text
from trust import Paired

FILE = "main_test.prpl"
ENGINES = ((), ("--vm",))
MANIFEST = """[package]
name = "math"
version = "1.0.0"
level = 2
"""
LIBRARY = asset_text("hooks/test_runner_trust/library.prpl")


class Runner(Paired):
    def write(self, code, name=FILE):
        (self.work / name).write_text(code.rstrip() + "\n", encoding="utf-8")

    def policy(self, key, value):
        self.write(f"{MANIFEST}[compliance]\n{key} = {value}", "pkg.toml")

    def released(self, *args, status=0, limit=60):
        return "".join(self.invoke(self.previous, "test", *args, FILE, status=status, limit=limit))

    def both(self, *args, status=0, path=FILE):
        for engine in ENGINES:
            streams = self.invoke(self.cli, "test", *engine, *args, path, status=status)
            yield "".join(streams)

    def test_native_group_preserves_isolated_failure_and_filter(self):
        source = asset_text("hooks/test_runner_trust/native_group_isolated_failure.prpl")
        self.write(source)
        def run(*args, status):
            output, _ = self.invoke(self.cli, "test", "--ci", "--json", *args, FILE, status=status)
            return json.loads(output)
        suite = run(status=1)
        self.assertEqual(suite["executions"], {"c11": {"slab": 3, "tree": 3}})
        self.assertEqual([row["passed"] for row in suite["cases"]], [True, False, True])
        self.assertEqual(suite["cases"][1]["error"], "F001: two")
        self.assertEqual(suite["drift"], [])
        single = run("--filter", "middle", status=1)
        self.assertEqual(single["cases"], suite["cases"][1:2])
        self.assertEqual(single["executions"], {"c11": {"slab": 1, "tree": 1}})
        self.write(source.replace("2 == 3", "2 == 2"))
        self.assertTrue(all(row["passed"] for row in run(status=0)["cases"]))

    def native_pair(self, source, *args, status=0):
        self.write(source)
        out, err = self.invoke(self.cli, "test", "--ci", "--level", "3", "--json",
                               *args, FILE, status=status)
        self.assertEqual(err, "")
        report = json.loads(out)
        self.assertEqual(report["diagnostics"], [])
        self.assertEqual(report["drift"], [])
        return report

    def test_native_dispatcher_preserves_extern_names(self):
        source = asset_text("hooks/test_runner_trust/native_dispatcher_extern_names.prpl")
        suite = self.native_pair(source)
        self.assertEqual(suite["executions"], {"c11": {"slab": 2, "tree": 2}})
        self.assertEqual([(row["name"], row["stdout"]) for row in suite["cases"]],
                         [("first", "1\n"), ("second", "2\n")])
        single = self.native_pair(source, "--filter", "first")
        self.assertEqual(single["cases"], suite["cases"][:1])
        self.assertEqual(single["executions"], {"c11": {"slab": 1, "tree": 1}})

    def test_native_link_failure_isolated_and_repaired(self):
        source = asset_text("hooks/test_runner_trust/native_link_failure.prpl")
        report = self.native_pair(source, status=1)
        self.assertEqual(report["executions"], {"c11": {"slab": 1, "tree": 1}})
        first, second = report["cases"]
        self.assertEqual((first["name"], first["passed"], first["stdout"]), ("first", True, "1\n"))
        self.assertEqual((second["name"], second["passed"]), ("second", False))
        self.assertIn("unresolved_case", second["error"])
        restored = self.native_pair(source.replace("unresolved_case(2)", "2"))
        self.assertEqual(restored["executions"], {"c11": {"slab": 2, "tree": 2}})
        self.assertEqual(restored["cases"][0], first)
        self.assertEqual([row["stdout"] for row in restored["cases"]], ["1\n", "2\n"])

    def test_tst1_property(self):
        bad = asset_text("hooks/test_runner_trust/tst1_property.prpl")
        self.write(bad)
        self.assertIn("PASS random", self.released())
        self.assertIn("too high 959", self.released("--vm", status=1))
        for output in self.both(status=1):
            self.assertIn("FAIL random", output)
            self.assertIn("too high 959", output)
            self.assertRegex(output, r"seed \d+.*a = 959")
            seed = re.search(r"seed (\d+)", output)[1]
        for output in self.both("--seed", seed, status=1):
            self.assertIn("a = 959", output)
        self.write(bad.replace("< 500", "<= 1000"))
        for output in self.both("--seed", seed):
            self.assertIn("PASS random (100 runs)", output)

    def test_tst2_ranges(self):
        bounded = asset_text("hooks/test_runner_trust/tst2_ranges.prpl")
        self.write(bounded)
        self.assertIn("F005", self.released(status=1))
        self.write(bounded.replace("assert(", """let b: int(42, 42) = any()
    let c: int(-9, -5) = any()
    assert(b == 42 && c <= -5 && c >= -9)
    assert("""))
        for output in self.both():
            self.assertIn("PASS bounded (100 runs)", output)

    def test_tst2_mixed_input_domains(self):
        self.write(asset_text("hooks/test_runner_trust/tst2_mixed_input_domains.prpl"))
        previous = None
        for engine, output in zip(("c11", "vm"), self.both("--json", "--level", "2", "--ci"), strict=True):
            report = json.loads(output)
            self.assertEqual(report["executions"], {engine: {"tree": 100, "slab": 100}})
            (case,) = report["cases"]
            values = [line.split() for line in case["stdout"].splitlines()]
            self.assertEqual((case["runs"], len(values)), (100, 100))
            for v, x, b, f, s in values:
                self.assertTrue(-8 <= int(v) <= -5)
                self.assertTrue(-128 <= int(x) <= 127)
                self.assertTrue(0 <= int(b) <= 255)
                self.assertTrue(0.25 <= float(f) <= 0.75)
                self.assertTrue(2 <= len(s) <= 4)
            for column in zip(*values, strict=True):
                self.assertGreater(len(set(column)), 1)
            if previous is not None:
                self.assertEqual(values, previous)
            previous = values

    def test_nested_generation(self):
        bounded = asset_text("hooks/test_runner_trust/nested_generation.prpl")
        self.write(bounded)
        cases = []
        for output in self.both("--json"):
            rows = json.loads(output)["cases"]
            self.assertEqual(len(rows), 1)
            self.assertEqual(rows[0]["runs"], 100)
            values = rows[0]["stdout"].splitlines()
            self.assertEqual(len(values), 100)
            self.assertEqual(set(values), {"6", "8"})
            cases.append(rows)
        self.assertEqual(*cases)
        self.write(bounded.replace("n % 2 == 0", "n < 0"))
        for output in self.both(status=1):
            self.assertIn("E042", output)
            self.assertIn("could not generate", output)
            self.assertNotIn("PASS", output)

    def test_tst3_factory(self):
        factory = asset_text("hooks/test_runner_trust/tst3_factory.prpl")
        self.write(factory)
        self.assertIn("F005", self.released(status=1))
        for output in self.both():
            self.assertIn("PASS tea (100 runs)", output)
        self.write(factory.replace("assert(", """let second: Item = any()
    assert(tea.count == second.count, `independent`)
    assert("""))
        for output in self.both(status=1):
            self.assertIn("independent", output)
            self.assertIn("seed ", output)

    def test_trial_witness(self):
        self.write(asset_text("hooks/test_runner_trust/trial_witness.prpl"))
        results = []
        for args, selected in zip(ENGINES, ("c11", "vm")):
            out, errors = self.invoke(self.cli, "test", "--level", "2", "--json", *args, FILE)
            self.assertEqual(errors, "")
            data = json.loads(out)
            self.assertEqual(data["executions"], {selected: {"tree": 3, "slab": 3}})
            self.assertEqual([case["stdout"] for case in data["cases"]], ["1\n", "2\n", "3\n"])
            for index, case in enumerate(data["cases"], 1):
                line = json.loads(case["stderr"])
                self.assertEqual((line["time"], line["c"]), (0, index))
                self.assertRegex(line["trace_id"], "^[a-f0-9]{32}$")
            results.append(data["cases"])
        self.assertEqual(*results)

    def test_table_discovery(self):
        self.write(asset_text("hooks/test_runner_trust/table_discovery_ok.prpl"))
        for output in self.both("--json"):
            rows = json.loads(output)["cases"]
            self.assertEqual([(r["name"], r["stdout"]) for r in rows],
                             [("square 1", "1\n"), ("square 2", "4\n")])
        self.write(asset_text("hooks/test_runner_trust/table_discovery_fail.prpl"))
        for output in self.both(status=3):
            self.assertIn("E042", output)
            self.assertIn("table failed", output)
            self.assertNotIn("has no cases", output)
        self.write(asset_text("hooks/test_runner_trust/table_discovery_forever.prpl"))
        for output in self.both("--timeout-ms", "5", status=3):
            self.assertIn("E042", output)
            self.assertIn("F006", output)

    def test_overloaded_helpers(self):
        parts = [
            "fn handle(mode: int): int { return mode + 1 }",
            "fn handle(next: fn(int): int, n: int): int { return next(n) }",
        ]
        for order in (parts, reversed(parts)):
            self.write("\n".join(order) + asset_text("hooks/test_runner_trust/overloaded_helpers_test.prpl"))
            for output in self.both():
                self.assertIn("PASS helper", output)

    def test_tst4_table(self):
        table = asset_text("hooks/test_runner_trust/tst4_table.prpl")
        self.write(table)
        self.assertIn("PASS add {c.a}", self.released())
        for output in self.both():
            self.assertIn("PASS add 2\nPASS add 5\n2 passed", output)
            self.assertIn("tiers: unit 2", output)
        self.write(table.replace("b: 6", "b: 9"))
        for output in self.both(status=1):
            self.assertIn("PASS add 2\nFAIL add 5", output)
            self.assertIn("1 passed, 1 failed", output)
        for output in self.both("--filter", "add 2"):
            self.assertIn("PASS add 2\n1 passed", output)
            self.assertNotIn("add 5", output)

    def test_tst5_file_access(self):
        code = asset_text("hooks/test_runner_trust/tst5_file_access.prpl")
        self.write(code)
        self.assertIn("PASS writer", self.released())
        self.assertEqual((self.work / "wrote").read_text(), "yes")
        direct = """test `writer` { write(`wrote`, `yes`) or exit `no` }"""
        for denied, status in ((code, 1), (direct, 3)):
            self.write(denied.replace("wrote", "forbidden"))
            for output in self.both(status=status):
                self.assertIn("E043", output)
                self.assertFalse((self.work / "forbidden").exists())
        for index, engine in enumerate(ENGINES):
            path = f"permitted{index}"
            self.write(code.replace("wrote", path).replace("test ", "@integration\ntest "))
            self.invoke(self.cli, "test", *engine, FILE)
            self.assertEqual((self.work / path).read_text(), "yes")

    def test_tst6_snapshots(self):
        snap = """use `std/testing`
test `card` { testing.snapshot(`hello`) }"""
        self.write(snap)
        self.assertIn("PASS card", self.released())
        self.assertFalse((self.work / "__snapshots__").exists())
        outputs = []
        for index, engine in enumerate(ENGINES):
            directory = self.work / f"engine{index}"
            directory.mkdir()
            test = f"engine{index}/card_test.prpl"
            path = directory / "__snapshots__" / "card_test.prpl.snap"
            self.write(snap, test)
            self.invoke(self.cli, "test", *engine, "--ci", test, status=1)
            self.assertFalse(path.exists())
            self.invoke(self.cli, "test", *engine, test)
            self.assertTrue(path.is_file())
            first = path.read_bytes()
            self.assertIn(b"hello", first)
            self.write(snap.replace("hello", "goodbye"), test)
            changed = "".join(self.invoke(self.cli, "test", *engine, test, status=1))
            self.assertIn("hello", changed)
            self.assertIn("goodbye", changed)
            self.assertEqual(path.read_bytes(), first)
            self.invoke(self.cli, "test", *engine, "--update", test)
            self.invoke(self.cli, "test", *engine, "--ci", test)
            self.assertIn(b"goodbye", path.read_bytes())
            outputs.append((first, path.read_bytes()))
        self.assertEqual(*outputs)

    def test_snapshot_transaction(self):
        source = asset_text("hooks/test_runner_trust/snapshot_transaction.prpl")
        outputs = []
        for index, engine in enumerate(ENGINES):
            folder = self.work / f"transaction{index}"
            folder.mkdir()
            test = f"transaction{index}/invoice_test.prpl"
            path = folder / "__snapshots__" / "invoice_test.prpl.snap"
            self.write(source, test)
            self.invoke(self.cli, "test", *engine, test, status=1)
            self.assertFalse(path.exists())
            self.write(source.replace("false", "true"), test)
            self.invoke(self.cli, "test", *engine, test)
            saved = path.read_bytes()
            self.assertIn(b"| first\n| second\n", saved)
            self.assertIn("β".encode(), saved)
            self.invoke(self.cli, "test", *engine, "--ci", test)
            self.write(source.replace("first", "modified"), test)
            self.invoke(self.cli, "test", *engine, "--update", test, status=1)
            self.assertEqual(path.read_bytes(), saved)
            outputs.append(saved)
        self.assertEqual(*outputs)

    def test_tst7_backends(self):
        self.write(asset_text("hooks/test_runner_trust/tst7_backends_engines.prpl"))
        self.assertIn("differ between tree and slab", self.released(status=1))
        for output in self.both(status=2):
            self.assertIn("tree: PASS engines", output)
            self.assertIn("slab: FAIL engines", output)
            self.assertIn("unexpected slab", output)
        self.write(asset_text("hooks/test_runner_trust/tst7_backends_slab.prpl"))
        before = self.released(status=1)
        self.assertIn("F001", before)
        self.assertNotIn("differ", before)
        for output in self.both(status=2):
            self.assertIn("differ between tree and slab", output)
            self.assertIn("tree: FAIL slab", output)
            self.assertIn("slab: FAIL slab", output)

    def test_tst8_coverage(self):
        self.write(MANIFEST, "pkg.toml")
        self.write(LIBRARY, "lib.prpl")
        self.write(asset_text("hooks/test_runner_trust/tst8_coverage_helpers_small.prpl"))
        self.assertIn("0 of 5 statements ran", self.released("--coverage"))
        for output in self.both("--coverage"):
            self.assertIn("coverage: 4 of 5 statements ran (80.0%)", output)
            self.assertIn("lib.prpl: lines 7 never ran", output)
        self.write(asset_text("hooks/test_runner_trust/tst8_coverage_helpers_big.prpl"))
        self.write("fn untouched(): int {\n    return 3\n}", "other.prpl")
        for output in self.both("--coverage"):
            self.assertIn("coverage: 4 of 6 statements ran", output)
            self.assertIn("lib.prpl: lines 9 never ran", output)
            self.assertIn("other.prpl: lines 2 never ran", output)

    def test_tst8_e2e_child(self):
        self.write(MANIFEST + 'entry = "main.prpl"\n[capabilities]\nenv = true', "pkg.toml")
        self.write(asset_text("hooks/test_runner_trust/tst8_e2e_lib.prpl"), "lib.prpl")
        self.write(asset_text("hooks/test_runner_trust/tst8_e2e_main.prpl"), "main.prpl")
        self.write(asset_text("hooks/test_runner_trust/tst8_e2e_test.prpl"))
        self.assertIn("FAIL child", self.released(status=1))
        for output in self.both("--coverage"):
            self.assertIn("PASS child [e2e]", output)
            self.assertIn("coverage: 6 of 6 statements ran (100.0%)", output)
            self.assertNotIn("say hi", output)
        source = (self.work / FILE).read_text(encoding="utf-8")
        self.write(source.replace("hello Ada", "hello missing"))
        self.write(MANIFEST + 'entry = "main.prpl"\n[capabilities]\nenv = false', "pkg.toml")
        for output in self.both("--coverage"):
            self.assertIn("PASS child [e2e]", output)
            self.assertIn("coverage: 6 of 6 statements ran (100.0%)", output)

    def test_tst9_coverage_minimum(self):
        self.write(LIBRARY, "lib.prpl")
        self.write(asset_text("hooks/test_runner_trust/tst9_coverage_helpers.prpl"))
        self.policy("min_coverage", 81)
        self.assertIn("0 of 5 statements ran", self.released("--coverage"))
        for threshold, status in ((81, 3), (80, 0), (79, 0)):
            self.policy("min_coverage", threshold)
            for output in self.both("--coverage", status=status):
                self.assertIn("4 of 5 statements ran", output)
                self.assertEqual("E040" in output, status != 0)
        self.policy("min_coverage", 81)
        for output in self.both(status=3):
            self.assertIn("E040", output)
        for invalid in ("-1", "101", '"80"', "3.2"):
            self.policy("min_coverage", invalid)
            for output in self.both(status=3):
                self.assertIn("E050", output)
                self.assertIn("min_coverage", output)

    def test_tst9_mutations(self):
        self.write(asset_text("hooks/test_runner_trust/tst9_mutations_high_12.prpl"))
        self.policy("min_mutation_score", 100)
        before, _ = self.invoke(self.previous, "mutate", FILE)
        self.assertIn("1 of 4 mutants killed (25.0%)", before)
        for threshold, override, status in ((26, (), 1), (26, ("--min", "1"), 1),
                                            (24, ("--min", "26"), 1), (25, (), 0), (24, (), 0)):
            self.policy("min_mutation_score", threshold)
            report = "".join(self.invoke(self.cli, "mutate", *override, FILE, status=status))
            self.assertIn("1 of 4 mutants killed (25.0%)", report)
            self.assertEqual("E041" in report, status != 0)
        self.policy("min_mutation_score", 101)
        self.assertIn("E050", "".join(self.invoke(self.cli, "mutate", FILE, status=3)))
        self.policy("min_mutation_score", 90)
        self.write("""test `ok` { assert(true) }""")
        self.assertIn("E041", "".join(self.invoke(self.cli, "mutate", FILE, status=1)))
        self.write(asset_text("hooks/test_runner_trust/tst9_mutations_high_9.prpl"))
        self.assertIn("E041", "".join(self.invoke(self.cli, "mutate", FILE, status=1)))
        self.write(asset_text("hooks/test_runner_trust/tst9_mutations_high_both.prpl"))
        self.assertIn("100.0%", self.invoke(self.cli, "mutate", FILE)[0])

    def test_tst10_empty(self):
        self.write("""fn checkme(n: int): int { return n }""")
        self.assertNotIn("no tests", self.released())
        for output in self.both():
            self.assertIn("no tests", output)
            self.assertIn(FILE, output)
        self.write("""test `zero {x}` for x in [] { assert(false) }""")
        self.assertIn("PASS zero", self.released())
        for output in self.both(status=3):
            self.assertIn("E042", output)
            self.assertIn("has no cases", output)
            self.assertNotIn("PASS", output)
        self.write("""test `ok` { assert(true) }""")
        for output in self.both("--tier", "integration"):
            self.assertNotIn("no tests", output)
            self.assertIn("0 passed, 0 failed", output)

    def test_tst11_duplicates(self):
        self.write("""test `same` { assert(true) }
test `same` { assert(true) }""")
        self.assertEqual(self.released().count("PASS same"), 2)
        for output in self.both(status=3):
            self.assertIn("E042", output)
            self.assertIn(FILE + ":1", output)
            self.assertIn(FILE + ":2", output)
        self.write(MANIFEST, "pkg.toml")
        self.write("test `same` { assert(true) }")
        self.write("test `same` { assert(true) }", "second_test.prpl")
        for output in self.both(status=3, path="."):
            self.assertIn("E042", output)
            self.assertIn(FILE + ":1", output)
            self.assertIn("second_test.prpl:1", output)
        self.write("test `different` { assert(true) }", "second_test.prpl")
        (self.work / "other").mkdir()
        self.write(MANIFEST.replace("math", "other"), "other/pkg.toml")
        self.write("test `same` { assert(true) }", "other/other_test.prpl")
        for output in self.both(path="."):
            self.assertIn("2 passed", output)
        for output in self.both(path="other"):
            self.assertIn("PASS same", output)
            self.assertIn("1 passed", output)

        self.write("test `item {c}` for c in [1, 2, 1] { assert(true) }")
        for output in self.both(status=1):
            self.assertIn("E042", output)
            self.assertIn(FILE + ":1", output)
            self.assertIn("rows 1 and 3", output)
            self.assertNotIn("PASS item", output)

    def test_tst12_timeout(self):
        self.write("""test `endless` { for true { } }""")
        self.released(status="timeout", limit=5)
        self.write("""test `endless` { for true { } }\ntest `works` { assert(true) }""")
        for output in self.both("--timeout-ms", "250", status=1):
            self.assertIn("FAIL endless", output)
            self.assertIn("F006", output)
            self.assertRegex(output, r"250 ms|step limit")
            self.assertIn("PASS works", output)

    def test_tst13_directories(self):
        self.write(MANIFEST, "pkg.toml")
        self.write("""test `works` { assert(true) }""")
        for cmd in ("test", "check"):
            self.assertIn("E001", "".join(self.invoke(self.previous, cmd, ".", status=3)))
            self.invoke(self.cli, cmd, ".")
        self.write("test `first` { assert(true) }", "a_test.prpl")
        self.write("fn hidden(): int { return 1 }", "lib.prpl")
        for output in self.both(path="."):
            self.assertIn("PASS first\nPASS works\n2 passed", output)
        for output in self.both():
            self.assertIn("PASS works\n1 passed", output)
        self.write("fn invalid(): int { return missing }", "z.prpl")
        for cmd in ("test", "check"):
            msg = "".join(self.invoke(self.cli, cmd, ".", status=3))
            self.assertIn("E002", msg)
            self.assertIn("z.prpl", msg)
        self.write("fn valid(): int { return 2 }", "z.prpl")
        self.invoke(self.cli, "check", FILE)
        self.write(MANIFEST + 'entry = "absent.prpl"', "pkg.toml")
        self.assertIn("absent.prpl", "".join(self.invoke(self.cli, "check", ".", status=3)))
        (self.work / "empty").mkdir()
        self.write(MANIFEST, "empty/pkg.toml")
        for output in self.both(path="empty"):
            self.assertIn("no tests", output)
            self.assertNotIn("PASS", output)


if __name__ == "__main__":
    unittest.main()
