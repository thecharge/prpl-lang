"""Regression and recovery tests for repo-wide Rust, C, Python, JS/TS, and PRPL hygiene."""

import unittest

from hygiene import scan_file


class HygieneTests(unittest.TestCase):
    def test_rust_todo_and_unsafe_rejected_and_recovered(self):
        bad = "pub fn f() -> i64 { todo!() }\n"
        self.assertEqual([f.rule for f in scan_file("crates/prpl-opt/src/a.rs", bad, 15, 1000)], ["rust-todo-or-unimplemented"])
        good = "pub fn f() -> i64 { 42 }\n"
        self.assertEqual(scan_file("crates/prpl-opt/src/a.rs", good, 15, 1000), [])

        bad_unsafe = "pub fn f() { unsafe { let _ = 1; } }\n"
        self.assertEqual([f.rule for f in scan_file("crates/prpl-backend-llvm/src/a.rs", bad_unsafe, 15, 1000)], ["rust-unsafe-block"])
        self.assertEqual(scan_file("crates/prpl-backend-llvm/src/a.rs", good, 15, 1000), [])

    def test_rust_unwrap_regression_rejected_and_test_module_allowed(self):
        prev = "pub fn f(x: Option<i64>) -> i64 { x.unwrap_or(0) }\n"
        regressed = "pub fn f(x: Option<i64>) -> i64 { x.unwrap() }\n"
        findings = scan_file("crates/prpl-opt/src/a.rs", regressed, 15, 1000, previous=prev)
        self.assertEqual(len(findings), 1)
        self.assertIn("rust-unwrap-regression", findings[0].rule)

        recovered = prev + "\n#[cfg(test)]\nmod tests { fn t() { Some(1).unwrap(); } }\n"
        self.assertEqual(scan_file("crates/prpl-opt/src/a.rs", recovered, 15, 1000, previous=prev), [])

    def test_c_banned_api_rejected_and_recovered(self):
        bad = 'void f(char *dst) { strcpy(dst, "hi"); }\n'
        findings = scan_file("runtime/c11/demo.c", bad, 15, 1000)
        self.assertEqual(len(findings), 1)
        self.assertIn("c-banned-unsafe-api", findings[0].rule)

        good = 'void f(char *dst) { memcpy(dst, "hi", 3); }\n'
        self.assertEqual(scan_file("runtime/c11/demo.c", good, 15, 1000), [])

    def test_python_and_js_ts_banned_sinks_rejected_and_recovered(self):
        self.assertEqual(
            [f.rule for f in scan_file("scripts/demo.py", "x = eval('1')\n", 15, 1000)],
            ["python-banned-dynamic-exec"],
        )
        self.assertEqual(scan_file("scripts/demo.py", "x = int('1')\n", 15, 1000), [])

        self.assertEqual(
            [f.rule for f in scan_file("web/demo.js", "const f = new Function('return 1');\n", 15, 1000)],
            ["js-banned-unsafe-sink"],
        )
        self.assertEqual(scan_file("web/demo.js", "const f = () => 1;\n", 15, 1000), [])

        self.assertEqual(
            [f.rule for f in scan_file("editors/demo.ts", "const x = y as any;\n", 15, 1000)],
            ["ts-explicit-any"],
        )
        self.assertEqual(scan_file("editors/demo.ts", "const x: number = 1;\n", 15, 1000), [])


if __name__ == "__main__":
    unittest.main()
