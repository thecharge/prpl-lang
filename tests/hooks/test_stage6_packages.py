"""Stage 6 package and workspace contract tests (PKG1-PKG7, PKG11)."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

import test_engine_contracts as engines

if __name__ == "__main__":
    engines.CLI = Path(sys.argv.pop(1)).resolve()


class Stage6Packages(engines.Engines):
    def run_cli(self, *args, cwd=None):
        return subprocess.run(
            [str(engines.CLI), *args],
            cwd=cwd or self.work,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_pkg1_unknown_keys_and_suggestions(self):
        pkg = self.work / "pkg1"
        pkg.mkdir()
        (pkg / "main.prpl").write_text("print(1)\n")

        # Unknown top-level section with spelling suggestion
        (pkg / "pkg.toml").write_text('[packge]\nname = "demo"\nversion = "0.1.0"\n')
        res = self.run_cli("check", str(pkg / "main.prpl"))
        self.assertEqual(res.returncode, 3)
        self.assertIn("E050", res.stderr + res.stdout)
        self.assertIn("package", res.stderr + res.stdout)

        # Unknown nested key with spelling suggestion
        (pkg / "pkg.toml").write_text('[package]\nnaem = "demo"\nversion = "0.1.0"\n')
        res = self.run_cli("check", str(pkg / "main.prpl"))
        self.assertEqual(res.returncode, 3)
        self.assertIn("E050", res.stderr + res.stdout)
        self.assertIn("name", res.stderr + res.stdout)

        # Unknown dependency setting
        (pkg / "pkg.toml").write_text(
            '[package]\nname = "demo"\nversion = "0.1.0"\n'
            '[dependencies]\ncustom_dep = { paht = "../dep" }\n'
        )
        res = self.run_cli("check", str(pkg / "main.prpl"))
        self.assertEqual(res.returncode, 3)
        self.assertIn("E050", res.stderr + res.stdout)
        self.assertIn("path", res.stderr + res.stdout)

        # Dynamic dependency names preserved and valid manifest recovers
        dep = self.work / "dep"
        dep.mkdir()
        (dep / "pkg.toml").write_text('[package]\nname = "dep"\nversion = "0.1.0"\nlicense = "MIT"\n')
        (dep / "lib.prpl").write_text("export fn ok(): int { return 1 }\n")
        (pkg / "pkg.toml").write_text(
            '[package]\nname = "demo"\nversion = "0.1.0"\n'
            '[dependencies]\nmy_dynamic_dep = { path = "../dep" }\n'
        )
        res = self.run_cli("check", str(pkg / "main.prpl"))
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)

    def test_pkg2_core_validation_and_recovery(self):
        pkg = self.work / "pkg2"
        pkg.mkdir()
        (pkg / "main.prpl").write_text("print(1)\n")
        invalid_cases = [
            '[package]\nname = "demo"\nversion = "0.1.0"\nlevel = "two"\n',
            '[package]\nname = "demo"\nversion = "0.1.0"\nlevel = 4\n',
            '[package]\nname = "demo"\nversion = "not-semver"\n',
            '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "1999"\n',
            '[package]\nname = "demo"\nversion = "0.1.0"\nprpl = "bad-req"\n',
            '[package]\nname = "demo"\nversion = "0.1.0"\n[compliance]\nsecrets = "off"\n',
        ]
        for toml_text in invalid_cases:
            with self.subTest(toml_text=toml_text):
                (pkg / "pkg.toml").write_text(toml_text)
                res = self.run_cli("check", str(pkg / "main.prpl"))
                self.assertEqual(res.returncode, 3, res.stderr + res.stdout)
                self.assertIn("E050", res.stderr + res.stdout)
        # Recovery
        (pkg / "pkg.toml").write_text(
            '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2026"\nlevel = 2\nprpl = ">=1.0"\n'
        )
        res = self.run_cli("check", str(pkg / "main.prpl"))
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)

    def test_pkg3_and_pkg4_memory_budget_and_relocated_binary(self):
        pkg = self.work / "pkg34"
        pkg.mkdir()
        src = (
            "let mut xs = []\n"
            "for i in 0..500 {\n"
            "  xs = xs.push(`payload-{i}`)\n"
            "}\n"
            "print(len(xs))\n"
        )
        (pkg / "main.prpl").write_text(src)

        # PKG3: unsupported [memory] engine key rejected
        (pkg / "pkg.toml").write_text('[package]\nname = "p"\nversion = "0.1.0"\n[memory]\nengine = "tree"\n')
        bad = self.run_cli("check", str(pkg / "main.prpl"))
        self.assertEqual(bad.returncode, 3)

        # PKG3: small package memory limit triggers F008 on VM and native
        (pkg / "pkg.toml").write_text('[package]\nname = "p"\nversion = "0.1.0"\n[memory]\nlimit = "4KB"\n')
        vm_res = self.run_cli("run", "--vm", str(pkg / "main.prpl"))
        nat_res = self.run_cli("run", str(pkg / "main.prpl"))
        self.assertNotEqual(vm_res.returncode, 0)
        self.assertIn("F008", vm_res.stderr + vm_res.stdout)
        self.assertNotEqual(nat_res.returncode, 0)
        self.assertIn("F008", nat_res.stderr + nat_res.stdout)

        # PKG4: standalone build with cluster.toml budget relocated to another dir preserves F008
        (pkg / "pkg.toml").write_text('[package]\nname = "p"\nversion = "0.1.0"\n')
        (pkg / "cluster.toml").write_text('[memory]\nbudget = "4KB"\n')
        bin_path = pkg / "app_bin"
        build_res = self.run_cli("build", str(pkg / "main.prpl"), "-o", str(bin_path))
        self.assertEqual(build_res.returncode, 0, build_res.stderr + build_res.stdout)
        with tempfile.TemporaryDirectory() as other_dir:
            relocated = Path(other_dir) / "app_bin"
            shutil.copy2(bin_path, relocated)
            rel_res = subprocess.run([str(relocated)], cwd=other_dir, capture_output=True, text=True, check=False)
            self.assertNotEqual(rel_res.returncode, 0)
            self.assertIn("F008", rel_res.stderr + rel_res.stdout)

        # Recovery with generous budget
        (pkg / "cluster.toml").write_text('[memory]\nbudget = "16MB"\n')
        ok_res = self.run_cli("run", "--vm", str(pkg / "main.prpl"))
        self.assertEqual(ok_res.returncode, 0, ok_res.stderr + ok_res.stdout)
        self.assertEqual(ok_res.stdout.strip(), "500")

    def test_pkg5_pkg6_pkg7_workspace_globs_deps_and_policy(self):
        ws = self.work / "monorepo"
        lib_dir = ws / "packages" / "mathlib"
        app_dir = ws / "packages" / "app"
        lib_dir.mkdir(parents=True)
        app_dir.mkdir(parents=True)
        (lib_dir / "pkg.toml").write_text('[package]\nname = "mathlib"\nversion = "0.1.0"\nlevel = 2\n')
        (lib_dir / "lib.prpl").write_text("export fn add1(x: int): int { return x + 1 }\n")
        (app_dir / "pkg.toml").write_text(
            '[package]\nname = "app"\nversion = "0.1.0"\nlevel = 2\n'
            '[dependencies]\nmathlib = { workspace = true }\n'
            '[compliance]\nmax_fn_lines = 50\n'
        )
        long_fn = "use `mathlib`\nfn big(): int {\n" + "".join(f"  let x{i} = {i}\n" for i in range(12)) + "  return mathlib.add1(x0)\n}\nprint(big())\n"
        (app_dir / "main.prpl").write_text(long_fn)

        # PKG5: glob expansion + PKG6: workspace.dependencies + PKG7: stricter workspace max_fn_lines = 8
        (ws / "pkg.toml").write_text(
            '[workspace]\nmembers = ["packages/*"]\n'
            '[workspace.dependencies]\nmathlib = { path = "packages/mathlib" }\n'
            '[workspace.compliance]\nmax_fn_lines = 8\n'
        )
        # PKG7: workspace limit (8) overrides looser member limit (50)
        strict_res = self.run_cli("check", str(app_dir / "main.prpl"))
        self.assertEqual(strict_res.returncode, 3, strict_res.stderr + strict_res.stdout)

        # Raise workspace limit to 20 -> now member (50) and workspace (20) both allow 14-line fn
        (ws / "pkg.toml").write_text(
            '[workspace]\nmembers = ["packages/*"]\n'
            '[workspace.dependencies]\nmathlib = { path = "packages/mathlib" }\n'
            '[workspace.compliance]\nmax_fn_lines = 20\n'
        )
        ok_check = self.run_cli("check", str(app_dir / "main.prpl"))
        self.assertEqual(ok_check.returncode, 0, ok_check.stderr + ok_check.stdout)
        run_res = self.run_cli("run", "--vm", str(app_dir / "main.prpl"))
        self.assertEqual(run_res.returncode, 0, run_res.stderr + run_res.stdout)
        self.assertEqual(run_res.stdout.strip(), "1")

        # PKG6: conflicting source fields with workspace = true rejected
        (app_dir / "pkg.toml").write_text(
            '[package]\nname = "app"\nversion = "0.1.0"\nlevel = 2\n'
            '[dependencies]\nmathlib = { workspace = true, path = "../mathlib" }\n'
        )
        conflict = self.run_cli("check", str(app_dir / "main.prpl"))
        self.assertEqual(conflict.returncode, 3)
        self.assertIn("E050", conflict.stderr + conflict.stdout)

        # PKG6: unknown inherited workspace dependency rejected
        (app_dir / "pkg.toml").write_text(
            '[package]\nname = "app"\nversion = "0.1.0"\nlevel = 2\n'
            '[dependencies]\nmissing_dep = { workspace = true }\n'
        )
        unknown = self.run_cli("check", str(app_dir / "main.prpl"))
        self.assertEqual(unknown.returncode, 3)
        self.assertIn("E050", unknown.stderr + unknown.stdout)

    def test_pkg11_declared_entry_resolution(self):
        pkg = self.work / "pkg11"
        pkg.mkdir()
        (pkg / "app.prpl").write_text("print(42)\n")
        (pkg / "pkg.toml").write_text('[package]\nname = "p11"\nversion = "0.1.0"\nentry = "app.prpl"\n')
        res = self.run_cli("check", str(pkg))
        self.assertEqual(res.returncode, 0, res.stderr + res.stdout)

        # Missing entry rejected
        (pkg / "pkg.toml").write_text('[package]\nname = "p11"\nversion = "0.1.0"\nentry = "missing.prpl"\n')
        bad = self.run_cli("check", str(pkg))
        self.assertEqual(bad.returncode, 3)

        # Escaping entry rejected
        (pkg / "pkg.toml").write_text('[package]\nname = "p11"\nversion = "0.1.0"\nentry = "../outside.prpl"\n')
        esc = self.run_cli("check", str(pkg))
        self.assertEqual(esc.returncode, 3)

    def test_pkg10_offline_version_compatibility(self):
        pkg = self.work / "pkg10"
        pkg.mkdir()
        (pkg / "pkg.toml").write_text(
            '[package]\nname = "p10"\nversion = "1.0.0"\nlevel = 2\n'
            'license = "MIT"\nowner = "dev"\ndescription = "Small library."\n'
            '[[package.authors]]\nname = "Dev"\n'
        )
        (pkg / "lib.prpl").write_text("export fn greet(n: text): text { return n }\n")
        for cmd in [
            ["git", "init", "-b", "main"],
            ["git", "config", "user.email", "dev@example.com"],
            ["git", "config", "user.name", "Dev"],
            ["git", "add", "."],
            ["git", "commit", "-m", "initial"],
            ["git", "tag", "v1.0.0"],
        ]:
            subprocess.run(cmd, cwd=pkg, check=True, capture_output=True)
        # Unchanged API -> patch/none
        r_same = self.run_cli("version", "--auto", "--dry-run", cwd=pkg)
        self.assertEqual(r_same.returncode, 0, r_same.stderr + r_same.stdout)
        # Compatible addition -> minor (1.1.0)
        (pkg / "lib.prpl").write_text(
            "export fn greet(n: text): text { return n }\n"
            "export fn extra(x: int): int { return x + 1 }\n"
        )
        r_minor = self.run_cli("version", "--auto", "--dry-run", cwd=pkg)
        self.assertEqual(r_minor.returncode, 0, r_minor.stderr + r_minor.stdout)
        self.assertIn("1.1.0", r_minor.stdout + r_minor.stderr)
        # Breaking removal -> major (2.0.0)
        (pkg / "lib.prpl").write_text("export fn extra(x: int): int { return x + 1 }\n")
        r_major = self.run_cli("version", "--auto", "--dry-run", cwd=pkg)
        self.assertEqual(r_major.returncode, 0, r_major.stderr + r_major.stdout)
        self.assertIn("2.0.0", r_major.stdout + r_major.stderr)


if __name__ == "__main__":
    unittest.main()
