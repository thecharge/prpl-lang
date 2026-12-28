"""Verify complexity boundaries and recovery across implementation languages."""

from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import tomllib
import unittest

from complexity import file_length, metrics, violations
from check import POLICY
from vendor import fingerprint, verified_files

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from verify_journeys import JOURNEYS


class ComplexityTests(unittest.TestCase):
    def test_delivery_reads_the_worktree_and_commit_reads_the_index(self):
        checker = Path(__file__).with_name("complexity.py").resolve()
        with TemporaryDirectory() as work:
            root = Path(work)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            policy = root / POLICY
            policy.parent.mkdir(parents=True)
            policy.write_text('[complexity]\nmaximum=15\nmax_file_lines=1000\nextensions=[".rs"]\ncopies=[]\nvendor=[]\n')
            entry = root / "module.rs"
            entry.write_text("\n" * 1001)
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            entry.write_text("\n" * 1000)
            def check(*flags):
                return subprocess.run([sys.executable, "-B", checker, *flags], cwd=root,
                                      capture_output=True, text=True, timeout=30)
            staged = check("--staged")
            self.assertEqual(staged.returncode, 1)
            self.assertIn("module.rs: 1001 lines", staged.stdout)
            self.assertEqual(check().returncode, 0)
            subprocess.run(["git", "add", entry], cwd=root, check=True)
            self.assertEqual(check("--staged").returncode, 0)

    def test_file_budget_counts_physical_lines_and_recovers(self):
        limit = tomllib.loads(POLICY.read_text())["complexity"]["max_file_lines"]
        self.assertEqual(limit, 1000)
        for ending in ("\n", "\r\n"):
            full = ending * limit
            for suffix in ("x", "x" + ending, ending):
                longer = full + suffix
                self.assertIsNone(file_length("entry", full, limit))
                self.assertEqual(file_length("entry", longer, limit), "entry: 1001 lines (maximum 1000)")
                self.assertIsNone(file_length("entry", full, limit, longer))
                self.assertIsNone(file_length("entry", longer, limit, longer))
                self.assertIsNotNone(file_length("entry", longer, limit, full))

    def test_only_the_pinned_native_yaml_distribution_qualifies(self):
        packages = tomllib.loads(POLICY.read_text())["complexity"]["vendor"]
        yaml = next(package for package in packages if package["supplier"] == "LibYAML")
        scope = Path(yaml["scope"])
        files = {str(path): path.read_bytes() for path in scope.iterdir()}
        self.assertEqual(verified_files([yaml], files, files.__getitem__), set(files))
        scanner = str(scope / "scanner.c")
        original = files.pop(scanner)
        with self.assertRaises(ValueError):
            verified_files([yaml], files, files.__getitem__)
        files[scanner] = original + b" "
        with self.assertRaises(ValueError):
            verified_files([yaml], files, files.__getitem__)
        files[scanner] = original
        self.assertEqual(verified_files([yaml], files, files.__getitem__), set(files))
        for scope in ("crates/prpl-backend-c11", "crates/prpl-vm/vendor/libyaml"):
            with self.assertRaises(ValueError):
                verified_files([{**yaml, "scope": scope}], files, files.__getitem__)

    def test_package_exceptions_need_verified_contents_and_a_reason(self):
        scope = "web/vendor/editor"
        path = scope + "/main.js"
        files = {path: b"original", "web/vendor/local.js": b"local"}
        package = dict(scope=scope, supplier="editor", version="1", reason="bundled",
                       verification="test.mjs", sha256=fingerprint([path], files.__getitem__))
        def verify(candidate):
            return verified_files([candidate], files, files.__getitem__)
        for key in ("supplier", "version", "reason", "verification"):
            with self.subTest(key=key), self.assertRaises(ValueError):
                verify({**package, key: ""})
        with self.assertRaises(ValueError):
            verify({**package, "scope": "crates/compiler"})
        for changed in ({path: b"modified"}, {path: b"original", scope + "/extra": b"x"}, {}):
            with self.assertRaises(ValueError):
                verified_files([package], changed, changed.__getitem__)
        self.assertEqual(verify(package), {path})

    def test_distribution_exclusions_have_delivery_checks(self):
        policy = tomllib.loads(POLICY.read_text())["complexity"]
        self.assertEqual(set(policy["copies"]), {"site/", "web/pkg/", "lang-bench-360/"})
        delivery = Path("Taskfile.yml").read_text()
        browser, expected = JOURNEYS["browser"]
        self.assertTrue(expected.strip())
        self.assertEqual(browser, ["node", "web/test_csv_editor.mjs"])
        for package in policy["vendor"]:
            test = Path(package["verification"])
            self.assertTrue(test.is_file(), test)
            if package["supplier"] != "monaco-editor":
                self.assertIn(test.name, delivery)

    def test_decision_counts_and_limits(self):
        examples = {
            "a.rs": "fn f(x:bool)->i32 { if x { 1 } else { 0 } }",
            "a.c": "int f(int x) { if (x) return 1; return 0; }",
            "a.go": "package a\nfunc f(x bool) int { if x { return 1 }; return 0 }",
            "a.mjs": "function f(x) { if (x) return 1; return 0; }",
            "a.ts": "function f(x: boolean) { if (x) return 1; return 0; }",
            "a.py": "def f(x):\n    if x:\n        return 1\n    return 0\n",
            "a.sh": "f() { if test -f a; then echo a; fi; }",
            "a.prpl": "fn f(x: bool): int {\n    if x {\n        return 1\n    }\n    return 0\n}\n",
        }
        for path, source in examples.items():
            with self.subTest(path=path):
                self.assertEqual(len(list(violations(path, source, 1))), 1)
                self.assertEqual(list(violations(path, source, 2)), [])

    def test_fn_length_and_nesting_rules_reject_injected_violations(self):
        from complexity import fn_length_and_nesting_violations

        long_prpl = "fn big(x: int): int {\n" + "    let a = x\n" * 82 + "    return x\n}\n"
        deep_prpl = (
            "fn deep(x: bool): int {\n"
            "    if x {\n"
            "        if x {\n"
            "            if x {\n"
            "                if x {\n"
            "                    if x {\n"
            "                        return 1\n"
            "                    }\n"
            "                }\n"
            "            }\n"
            "        }\n"
            "    }\n"
            "    return 0\n}\n"
        )
        long_rs = "fn big() -> i32 {\n" + "    let x = 1;\n" * 82 + "    1\n}\n"
        self.assertTrue(list(fn_length_and_nesting_violations("a.prpl", long_prpl, 80, 4)))
        self.assertTrue(list(fn_length_and_nesting_violations("a.prpl", deep_prpl, 80, 4)))
        self.assertTrue(list(fn_length_and_nesting_violations("a.rs", long_rs, 80, 4)))

    def test_staged_changes_reject_an_increase_and_allow_a_reduction(self):
        old = "def f(x):\n    if x:\n        return 1\n"
        new = old + "    if x is None:\n        return 2\n"
        self.assertEqual(len(list(violations("a.py", new, 1, old))), 1)
        self.assertEqual(list(violations("a.py", old, 1, new)), [])

    def test_shell_conditions_belong_to_their_own_function(self):
        src = "if a; then b; fi\nf() { while a && b; do c; done; }"
        self.assertEqual(list(metrics("a.sh", src)), [("<script>", 1, 2), ("f", 2, 3)])


if __name__ == "__main__":
    unittest.main()
