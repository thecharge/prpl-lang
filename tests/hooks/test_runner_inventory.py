"""Prove the local test inventory rejects omissions, fabricated runs and drift."""
from copy import deepcopy
from dataclasses import replace
from pathlib import Path
from subprocess import CompletedProcess
import sys
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from conformance_contracts import compare_tests
from test_inventory import (Case, catalog, compare, discover, grouped, test_names as declarations,
                            validate_inventory, validate_report)


class Inventory(unittest.TestCase):
    def setUp(self):
        self.case = Case("helpers_test.prpl", "eligible {c}", "eligible 1", "Unit", 100, "pass")
        self.report = {
            "filter": None, "diagnostics": [], "drift": [],
            "coverage": {"covered_lines": 2, "total_lines": 3, "percent": 66,
                         "missed_by_file": {"lib.prpl": [5]}},
            "executions": {"c11": {"tree": 100, "slab": 100}},
            "cases": [{"name": "eligible 1", "tier": "Unit", "passed": True, "runs": 100,
                       "stdout": "yes\n", "stderr": "", "error": None, "fault_code": None,
                       "fault_line": None}],
        }

    def test_scheduling_preserves_all_results_and_propagates_an_isolated_failure(self):
        import verify_test_inventory as driver
        first = driver.ISOLATED
        other = ("ordinary", "main.prpl")
        suites = {other: [self.case], first: [self.case]}
        for fail in (True, False):
            seen = []

            def execute(candidate, key, cases):
                seen.append(key)
                if fail and key == first:
                    raise ValueError("induced timeout")
                return sum(c.runs for c in cases)

            with patch.object(driver, "suite", execute):
                if fail:
                    with patch("sys.stderr"), self.assertRaisesRegex(
                            ValueError, "1 failed suites: examples/yesterday"):
                        driver.verify(None, suites)
                else:
                    self.assertEqual(driver.verify(None, suites), 200)
            self.assertEqual(seen, [first, other])
            self.assertEqual(len(suites), 2)

    def test_inventory_removal_and_recovery(self):
        original = catalog()
        sources = discover()
        validate_inventory(original, sources)
        self.assertEqual(len(original), sum(len(rows) for rows in grouped(original).values()))
        self.assertEqual(declarations("// test `ignore`\n@integration test `yes` { print(`test`) }"),
                         ["yes"])
        for bad in ([], original[1:], [*original, original[0]],
                    [replace(original[0], runs=0), *original[1:]],
                    [replace(original[0], template="renamed"), *original[1:]]):
            with self.assertRaises(ValueError):
                validate_inventory(bad, sources)
        with self.assertRaises(ValueError):
            validate_inventory(original, {**sources, "another_test.prpl": ["new"]})
        validate_inventory(original, sources)

    def test_backend_drift_precedes_incomplete_coverage(self):
        trial = self.report["cases"][0]
        other = trial | {"passed": False, "error": "private text", "fault_code": "F006"}
        interrupted = self.report | {"drift": [[trial, other]], "cases": [], "coverage": {}}
        with self.assertRaisesRegex(ValueError, "c11 eligible 1 trial 100.*F006") as raised:
            validate_report("c11", [self.case], 2, interrupted)
        self.assertNotIn("private text", str(raised.exception))

    def test_omissions_and_substitutions(self):
        for bad in [
            {"executions": {}},
            {"executions": {"vm": {"tree": 100, "slab": 100}}},
            {"executions": {"c11": {"tree": 200}}},
            {"executions": {"c11": {"tree": 1, "slab": 100}}},
            {"cases": []}, {"cases": self.report["cases"] * 2},
            {"filter": "suppressed"}, {"diagnostics": ["compile error"]},
            {"drift": [["one", "two"]]}, {"coverage": dict(self.report["coverage"], percent=100)},
        ]:
            with self.subTest(problem=bad), self.assertRaises(ValueError):
                validate_report("c11", [self.case], 0, self.report | bad)
        for key, value in (("name", "unexpected"), ("runs", 1), ("tier", "Integration"),
                           ("passed", False), ("error", "failure"), ("fault_line", 5),
                           ("stdout", None), ("stderr", None)):
            row = self.report["cases"][0] | {key: value}
            with self.subTest(field=key), self.assertRaises(ValueError):
                validate_report("c11", [self.case], 0, self.report | {"cases": [row]})
        with self.assertRaises(ValueError):
            validate_report("c11", [self.case], 1, self.report)
        validate_report("c11", [self.case], 0, self.report)

    def test_fault_location_and_output(self):
        failure = replace(self.case, expected="F001")
        row = self.report["cases"][0]
        row.update(passed=False, error="F001: failed", fault_code="F001", fault_line=8)
        validate_report("c11", [failure], 1, self.report)
        for key, value in (("fault_line", 0), ("fault_line", None), ("fault_code", "F003")):
            with self.assertRaises(ValueError):
                validate_report("c11", [failure], 1, self.report | {"cases": [row | {key: value}]})
        for key, value in (("fault_line", 9), ("error", "other"), ("stdout", "no"),
                           ("stderr", "extra"), ("passed", True)):
            with self.assertRaises(ValueError):
                compare(self.report, self.report | {"cases": [row | {key: value}]})
        other = deepcopy(self.report)
        other["coverage"]["missed_by_file"]["lib.prpl"] = [7]
        with self.assertRaises(ValueError):
            compare(self.report, other)
        compare(self.report, deepcopy(self.report))

    def test_test_cli_comparison(self):
        vm = CompletedProcess([], 1, "FAIL total\n", "fault\n")
        banner = "engine: native C11, memory: tree and slab\n"
        for status, prefix, err in ((0, banner, vm.stderr), (1, "", vm.stderr),
                                    (1, banner, ""), (1, banner + banner, vm.stderr)):
            with self.assertRaises(ValueError):
                compare_tests(vm, CompletedProcess([], status, prefix + vm.stdout, err))
        compare_tests(vm, CompletedProcess([], 1, banner + vm.stdout, vm.stderr))


if __name__ == "__main__":
    unittest.main()
