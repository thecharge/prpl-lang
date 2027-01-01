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

    def test_sqlite_cast_like_rejected_and_allowlist_capped(self):
        bad = 'const SQL: &str = "SELECT id FROM nodes WHERE CAST(key AS TEXT) LIKE \'fn:%\'";\n'
        findings = scan_file("crates/prpl-query/src/new_query.rs", bad, 15, 1000)
        self.assertEqual(len(findings), 1)
        self.assertIn("sqlite-cast-like-scan", findings[0].rule)

        good = 'const SQL: &str = "SELECT id FROM nodes WHERE key >= ?1 AND key < ?2";\n'
        self.assertEqual(scan_file("crates/prpl-query/src/new_query.rs", good, 15, 1000), [])

        # Existing allowlisted file passes at its cap (1) but fails closed on any new occurrence (2).
        self.assertEqual(scan_file("crates/prpl-query/tests/hypervec_e2e.rs", bad, 15, 1000), [])
        findings_over = scan_file("crates/prpl-query/tests/hypervec_e2e.rs", bad + bad, 15, 1000)
        self.assertEqual(len(findings_over), 1)
        self.assertIn("sqlite-cast-like-scan", findings_over[0].rule)

    def test_sqlite_unmaterialized_recursive_cte_rejected_and_recovered(self):
        bad_single = 'const SQL: &str = "WITH RECURSIVE deps(k) AS (SELECT 1)";\n'
        findings = scan_file("crates/prpl-query/src/new_query.rs", bad_single, 15, 1000)
        self.assertEqual(len(findings), 1)
        self.assertIn("sqlite-unmaterialized-recursive-cte", findings[0].rule)

        bad_multi = 'const SQL: &str = "\nWITH RECURSIVE\ndeps(k) AS (\nSELECT 1\n)";\n'
        findings_multi = scan_file("crates/prpl-query/src/new_query.rs", bad_multi, 15, 1000)
        self.assertEqual(len(findings_multi), 1)
        self.assertIn("sqlite-unmaterialized-recursive-cte", findings_multi[0].rule)

        good = 'const SQL: &str = "WITH RECURSIVE deps(k) AS MATERIALIZED (SELECT 1)";\n'
        self.assertEqual(scan_file("crates/prpl-query/src/new_query.rs", good, 15, 1000), [])

    def test_c_path_hijack_exec_rejected_and_recovered(self):
        for bad in (
            'void f(void) { execlp("openssl", "openssl", NULL); }\n',
            'void f(void) { system("ls"); }\n',
            'void f(void) { popen("ls", "r"); }\n',
        ):
            findings = scan_file("crates/prpl-backend-c11/c_src/http_tls.c", bad, 15, 1000)
            self.assertEqual(len(findings), 1)
            self.assertIn("c-path-hijack-exec", findings[0].rule)

        good = 'void f(void) { execv("/usr/bin/openssl", argv); }\n'
        self.assertEqual(scan_file("crates/prpl-backend-c11/c_src/http_tls.c", good, 15, 1000), [])

    def test_rust_raw_temp_dir_join_rejected_and_recovered(self):
        bad = 'fn t() { let _d = std::env::temp_dir().join("prpl_demo"); }\n'
        for path in ("crates/prpl-cli/tests/demo.rs", "crates/prpl-cli/src/demo.rs"):
            findings = scan_file(path, bad, 15, 1000)
            self.assertEqual(len(findings), 1)
            self.assertIn("rust-raw-temp-dir", findings[0].rule)

        commented = '// let _d = std::env::temp_dir().join("prpl_demo");\n'
        self.assertEqual(scan_file("crates/prpl-cli/tests/demo.rs", commented, 15, 1000), [])

        good = 'fn t() { let _d = tempfile::tempdir().expect("tempdir"); }\n'
        self.assertEqual(scan_file("crates/prpl-cli/tests/demo.rs", good, 15, 1000), [])


if __name__ == "__main__":
    unittest.main()
