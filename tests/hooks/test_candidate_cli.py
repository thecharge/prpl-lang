"""Verify public CLI contracts using the executable supplied by delivery."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[2]


sys.path.insert(0, str(ROOT / "scripts"))
from verify_quickstart import OUTPUTS, README_TEST, STARTER_SKILL, check_output, replay_skills, verify_index
from verify_staged_examples import verify as verify_staged_examples


def branch(count):
    return "fn f(x: int): int {\n" + "".join(
        f"    if x == {i} {{ return x }}\n" for i in range(count - 1)) + "    return 0\n}\n"
def lines(count):
    return "fn f(): int {\n" + "    print(1)\n" * (count - 3) + "    return 0\n}\n"
def nesting(count):
    return "fn f(x: int) {\n" + "if x == 1 {\n" * count + "print(x)\n" + "}\n" * (count + 1)
def escapes(count):
    return "".join(f'@allow_mutation(`test reason`)\nfn f{i}() {{ print(0) }}\n' for i in range(count))


LIMITS = (("max_fn_lines", lines, 60, "E017"), ("max_complexity", branch, 12, "E017"),
          ("max_nesting", nesting, 4, "E017"), ("max_escape_hatches", escapes, 10, "E019"))


class CandidateCliTests(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory(prefix="prpl-cli-contract-")
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)

    def call(self, *args, status=0):
        result = subprocess.run([self.cli, *args], cwd=self.root, capture_output=True, text=True)
        self.assertEqual(result.returncode, status, result.stdout + result.stderr)
        return result.stdout

    def test_published_limits(self):
        limits = json.loads(self.call("config", "--json"))["compliance"]
        policy = tomllib.loads((ROOT / "tooling/standards/ownership.toml").read_text())["complexity"]
        self.assertEqual(policy["max_file_lines"], limits["max_file_lines"])
        markdown = self.call("config", "--markdown")
        self.assertEqual(markdown, (ROOT / "docs/guides/config-manifest.md").read_text())
        for key, value in dict(max_fn_lines=60, max_complexity=12, max_nesting=4,
                               max_escape_hatches=10, max_params=7, max_file_lines=1000).items():
            self.assertEqual(limits[key], value)
            self.assertIn(f"| `{key}` | `{value}` |", markdown)

    def test_level_two_boundaries(self):
        self.call("init", "case")
        source = self.root / "case/main.prpl"
        for _, factory, limit, code in LIMITS:
            for value, status in ((limit, 0), (limit + 1, 3), (limit, 0)):
                with self.subTest(metric=factory.__name__, value=value):
                    source.write_text(factory(value))
                    self.call("fmt", source)
                    result = json.loads(self.call("check", "--json", "--level", "2", source, status=status))
                    self.assertEqual([d["code"] for d in result if d["severity"] == "error"],
                                     [code] if status else [])

    def test_package_limits_override_level_defaults(self):
        self.call("init", "case")
        source = self.root / "case/main.prpl"
        manifest = source.with_name("pkg.toml")
        original = manifest.read_text()
        for key, factory, limit, code in LIMITS:
            for level in (1, 3):
                with self.subTest(key=key, level=level):
                    count = limit + 1 if level == 1 else limit
                    source.write_text(factory(count))
                    self.call("fmt", source)
                    for explicit in (False, True, False):
                        setting = f"\n[compliance]\n{key} = {limit}\n" if explicit else ""
                        manifest.write_text(original + setting)
                        reject = explicit if level == 1 else not explicit
                        # All escape-hatch decorators also have their own Level 2 gate.
                        expected = ["E030"] * count if level == 1 and key == "max_escape_hatches" else []
                        if reject:
                            expected.append(code)
                        result = self.call("check", "--level", str(level), "--json", source,
                                           status=3 if expected else 0)
                        errors = [d["code"] for d in json.loads(result) if d["severity"] == "error"]
                        self.assertCountEqual(errors, expected)

    def test_package_file_and_parameter_limits(self):
        self.call("init", "case")
        source = self.root / "case/main.prpl"
        manifest = source.with_name("pkg.toml")
        original = manifest.read_text()
        params = ", ".join(f"x{i}: int" for i in range(8))
        for key, limit, program in (("max_file_lines", 1000, "print(1)\n" * 1001),
                                    ("max_params", 7, f"fn example({params}) {{ print(x0) }}\n")):
            source.write_text(program)
            for level in (1, 3):
                for value in (None, limit, limit + 1):
                    with self.subTest(key=key, level=level, value=value):
                        setting = f"\n[compliance]\n{key} = {value}\n" if value else ""
                        manifest.write_text(original + setting)
                        reject = value == limit or (value is None and level == 3)
                        result = self.call("check", "--level", str(level), "--json", source,
                                           status=3 if reject else 0)
                        self.assertEqual([d["code"] for d in json.loads(result)], ["E017"] if reject else [])


    def test_file_budget_applies_before_build_and_run(self):
        self.call("init", "case")
        source = self.root / "case/main.prpl"
        manifest = source.with_name("pkg.toml")
        original = manifest.read_text()
        source.write_text("print(1)\nprint(2)\n")
        binary = self.root / "program"
        sibling = source.with_name("greeting.prpl")
        for limit, sibling_lines, rejected in ((1, 1, source), (2, 3, sibling), (2, 2, None)):
            sibling.write_text("// greeting helper\n" * sibling_lines)
            manifest.write_text(original + f"\n[compliance]\nmax_file_lines = {limit}\n")
            for args in (("run", "--vm", source), ("run", source), ("build", source, "-o", binary)):
                with self.subTest(limit=limit, sibling_lines=sibling_lines, command=args[:2]):
                    run = subprocess.run([self.cli, *args], cwd=self.root, capture_output=True, text=True)
                    self.assertEqual(run.returncode, 3 if rejected else 0, run.stderr)
                    if rejected:
                        self.assertIn(f"{rejected}: E017:", run.stderr)
                        self.assertEqual(run.stdout, "")
                        self.assertFalse(binary.exists())
                    elif args[0] == "run":
                        self.assertEqual(run.stdout, "1\n2\n")
                    else:
                        self.assertTrue(binary.is_file())

    def test_formatter_depth_and_recovery(self):
        (self.root / "main.prpl").write_text("print(1)\n")
        child = self.root / "nested"
        child.mkdir()
        source = child / "main.prpl"
        source.write_text("let x=2\n")
        for args in (("--max-depth", "1", "."), (".", "--max-depth", "1")):
            self.call("fmt", "--check", *args)
        self.assertIn("nested", self.call("fmt", "--check", "--max-depth", "2", ".", status=1))
        for value in ("bad", "-1"):
            self.call("fmt", "--max-depth", value, ".", status=3)
        self.call("fmt", "--max-depth", status=3)
        self.assertEqual(source.read_text(), "let x=2\n")
        self.call("fmt", "--max-depth", "2", ".")
        self.call("fmt", "--check", "--max-depth", "0", ".")

    def test_shader_build_reports_only_written_outputs(self):
        source = self.root / "kernel.prpl"
        shutil.copyfile(ROOT / "examples/13_gpu_kernel.prpl", source)
        for fmt, extension in (("spirv", "spv"), ("ptx", "ptx"), ("wgsl", "wgsl")):
            with self.subTest(format=fmt):
                command = ("build", "--level", "3", "--backend", "gpu", "--gpu-format", fmt, source, "-o")
                output = self.root / f"kernel.{extension}"
                self.assertEqual(self.call(*command, self.root, status=3), "")
                result = self.call(*command, output)
                self.assertGreater(output.stat().st_size, 0)
                target = "target=sm_52, " if fmt == "ptx" else ""
                if fmt == "ptx":
                    self.assertIn(".target sm_52", output.read_text().splitlines())
                self.assertIn(f"{output} ({target}entry=saxpy, {output.stat().st_size} bytes,", result)

    def test_staged_example_uses_the_index(self):
        source = self.root / "examples/nested/main.prpl"
        source.parent.mkdir(parents=True)
        source.write_text("let x=2\n")
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        subprocess.run(["git", "add", "examples"], cwd=self.root, check=True)
        self.call("fmt", source)
        with self.assertRaises(subprocess.CalledProcessError):
            verify_staged_examples(self.cli, self.root)
        subprocess.run(["git", "add", "examples"], cwd=self.root, check=True)
        verify_staged_examples(self.cli, self.root)

    def test_account_format_round_trip(self):
        project = shutil.copytree(ROOT / "examples/account_types", self.root / "account")
        source = project / "main.prpl"
        original = source.read_text()
        expected = "...Omit<DirectoryEntry, id | phone>"
        self.assertIn(expected, original)
        tree = json.loads(self.call("ast", "--json", source))
        source.write_text(original.replace(expected, "...Omit <DirectoryEntry,id|phone>"))
        self.call("fmt", "--check", source, status=1)
        for _ in range(2):
            self.call("fmt", source)
            self.assertEqual(source.read_text(), original)
            self.assertEqual(json.loads(self.call("ast", "--json", source)), tree)
            self.call("check", "--level", "2", source)

    def test_quickstart_rejects_output_after_the_documented_greeting(self):
        self.call("init", "hello")
        command = "run --vm hello/main.prpl"
        source = self.root / "hello/main.prpl"
        original = source.read_text()

        def verify_greeting():
            result = subprocess.run([self.cli, *command.split()], cwd=self.root, capture_output=True,
                                    text=True, check=True, timeout=30)
            check_output(command, "Hello, PRPL!", result)

        source.write_text(original + '\nprint(`extra line`)\n')
        with self.assertRaisesRegex(ValueError, "Documented output differs"):
            verify_greeting()
        source.write_text(original)
        verify_greeting()

    def test_distributed_skill_reports_bad_commands_and_recovers(self):
        shutil.copytree(ROOT / "docs/skills", self.root / "docs/skills")
        shutil.copyfile(ROOT / "docs/llms.txt", self.root / "docs/llms.txt")
        (self.root / "examples").symlink_to(ROOT / "examples")
        skill = self.root / STARTER_SKILL
        original = (ROOT / STARTER_SKILL).read_text()
        for change, message in (
            (original.replace("prpl init hello", "prpl init stale"), "init stale"),
            (original.replace("Hello, PRPL!", "stale"), "run --vm hello/main.prpl"),
            (original + "\n```bash\nprpl unknown\n```\n", "unknown"),
        ):
            skill.write_text(change)
            with self.assertRaisesRegex(ValueError, f"{STARTER_SKILL}.*{message}"):
                replay_skills(self.cli, self.root, ROOT)
        skill.unlink()
        with self.assertRaisesRegex(ValueError, str(STARTER_SKILL)):
            replay_skills(self.cli, self.root, ROOT)
        skill.write_text(original)
        replay_skills(self.cli, self.root, ROOT)
        self.assertEqual(skill.read_bytes(), (ROOT / "site" / STARTER_SKILL.relative_to("docs")).read_bytes())

    def test_developer_reference_rejects_stale_staged_commands(self):
        shutil.copytree(ROOT / "docs/data", self.root / "docs/data")
        shutil.copytree(ROOT / "docs/skills", self.root / "docs/skills")
        for extra in ("crates", "runtime", "examples", "assets", "formal"):
            if (ROOT / extra).is_dir():
                (self.root / extra).symlink_to(ROOT / extra)
        for relative in (README_TEST, *OUTPUTS):
            destination = self.root / relative
            destination.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(ROOT / relative, destination)
        reference = self.root / "docs/llms.txt"
        original = reference.read_text()
        reference.write_text(original.replace("prpl init hello", "prpl init stale"))
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        subprocess.run(["git", "add", "."], cwd=self.root, check=True)
        reference.write_text(original)
        with self.assertRaises(subprocess.CalledProcessError):
            verify_index(self.cli, self.root)
        subprocess.run(["git", "add", "docs/llms.txt"], cwd=self.root, check=True)
        verify_index(self.cli, self.root)

    def test_command_catalog_reaches_consumers(self):
        self.assertIn("E017", self.call("diag", "E017"))
        help_text = self.call("--help")
        manual = self.call("help", "--man")
        self.assertEqual(manual, (ROOT / "man/prpl.1").read_text())
        for name in ("config", "diag"):
            self.assertIn(f"prpl {name} [", help_text)
            self.assertIn(f".B prpl {name} [", manual)
            for shell in ("bash", "zsh", "fish", "powershell"):
                self.assertRegex(self.call("completions", shell), rf"\b{name}\b")

    def test_workspace_lock_follows_the_entry_from_each_directory(self):
        project = shutil.copytree(ROOT / "examples/21_payments_workspace", self.root / "payments")
        entry = project / "app/main.prpl"
        self.call("lock", "--offline", project)
        lock = project / "prpl.lock"
        original_lock = lock.read_bytes()
        binary = self.root / "payments-app"
        for cwd, source in ((project, "app/main.prpl"), (entry.parent, "main.prpl"), (self.root, entry)):
            for command in (["build", "-o", binary], ["run"], ["run", "--vm"]):
                result = subprocess.run([self.cli, *command, "--frozen", "--offline", source],
                                        cwd=cwd, text=True, capture_output=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                output = subprocess.check_output([binary], text=True) if command[0] == "build" else result.stdout
                self.assertIn("net=124737", output)
            self.assertEqual(lock.read_bytes(), original_lock)
        dependency = project / "money/lib.prpl"
        original = dependency.read_bytes()
        dependency.write_bytes(original + b"\n// Changed dependency\n")
        for command in ("run", "build"):
            result = subprocess.run([self.cli, command, "--frozen", "--offline", entry], cwd=self.root, capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(b"E033", result.stderr)
        self.assertEqual(lock.read_bytes(), original_lock)
        dependency.write_bytes(original)
        lock.unlink()
        result = subprocess.run([self.cli, "run", "--frozen", "--offline", entry], cwd=self.root, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(b"prpl.lock", result.stderr)
        lock.write_bytes(original_lock)
        self.assertIn("net=124737", self.call("run", "--frozen", "--offline", entry))


if __name__ == "__main__":
    CandidateCliTests.cli = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
