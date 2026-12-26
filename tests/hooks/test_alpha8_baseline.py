"""Replay the released alpha.7 compiler before testing any alpha.8 behavior."""

from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import verify_compatibility as compat

CHANGES = ROOT / "openspec/changes"
MAPPING = CHANGES / "deliver-prpl-alpha-8/beta.md"
BETA = CHANGES / "deliver-prpl-beta/tasks.md"
LINK = re.compile(r"\[([^\]]+)\]\(\.\./deliver-prpl-beta/tasks\.md#L(\d+)\)")
PROBES = [
    ("print(false or true)", "false"),
    ("print(false || true)", "true"),
    ("let flag: bool? = false\nprint(flag or true)", "false"),
    ("let flag: bool? = null\nprint(flag or true)", "true"),
    ("print(5 & 3)", "E001"),
    ("print(5 | 3)", "E001"),
    ("print(1 << 2)", "E001"),
    ("print(~1)", "E001"),
    ("use `std/bits`\nprint(bits.and(5, 3))", "1"),
    ("use `std/bits`\nprint(bits.or(5, 3))", "7"),
    ("use `std/bits`\nprint(bits.xor(5, 3))", "6"),
    ("print(2 ^ 3)", "8"),
    ("use `std/iso` as ids", "E001"),
    ("type Test = { [`test`]: int, [k: text]: int, `key_name`: `value` }", "E001"),
    ("type Name = `value`", "E001"),
    ("use `std/iso`\nprint(iso.country_code(`zz`))", "ZZ"),
    ("use `std/iso`\nprint(iso.currency(`zzz`))", "ZZZ"),
    ("use `std/iso`\nprint(iso.bic(`UNCRBGSF`))", "E002"),
    ("use `std/time`\nprint(time.add_days(0, 1))", "E002"),
]


def check_mapping(register, mapping):
    entries = [(line[6:].split()[0], str(n)) for n, line in enumerate(register.splitlines(), 1)
               if line.startswith("- [ ] ")]
    links = LINK.findall(mapping)
    if len(set(key for key, _ in entries)) != 242 or sorted(entries) != sorted(links):
        raise ValueError("beta ID or line mismatch")
    if len(links) != 242:
        raise ValueError("unexpected number of beta IDs")


class CrosswalkTests(unittest.TestCase):
    def test_exact_register(self):
        register = BETA.read_text()
        mapping = MAPPING.read_text()
        check_mapping(register, mapping)
        first = LINK.search(mapping)[0]
        for damaged in [register + "\n- [ ] NEW added\n", register.replace("- [ ] ", "- [x] ", 1)]:
            with self.assertRaises(ValueError):
                check_mapping(damaged, mapping)
        for damaged in [mapping.replace(first, ""), mapping + first, mapping.replace(first, first.replace("#L", "#L9"))]:
            with self.assertRaises(ValueError):
                check_mapping(register, damaged)
        check_mapping(register, mapping)


class ReleasedCompilerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.work = Path(temp.name)
        compat.alpha7_baseline(cls.work)
        cls.cli = cls.work / "prpl"

    def test_cli_identity_and_recovery(self):
        altered = self.work / "altered"
        altered.write_bytes(self.cli.read_bytes() + b"x")
        with self.assertRaisesRegex(ValueError, "CLI checksum mismatch"):
            compat.verify_previous_cli(altered, compat.ALPHA7_CLI)
        compat.verify_previous_cli(self.cli, compat.ALPHA7_CLI)
        self.assertEqual(subprocess.check_output([self.cli, "--version"]), b"prpl 1.0.0-alpha.7\n")

    def test_probes(self):
        compat.verify_previous_cli(self.cli, compat.ALPHA7_CLI)
        for index, (source, expected) in enumerate(PROBES):
            with self.subTest(source=source):
                path = self.work / f"case{index}.prpl"
                path.write_text(source + "\n")
                result = subprocess.run([self.cli, "run", "--vm", "--level", "2", path],
                                        cwd=self.work, timeout=15, capture_output=True, text=True)
                if expected.startswith("E"):
                    self.assertEqual(result.returncode, 3, result)
                    self.assertEqual(result.stdout, "")
                    self.assertIn(f": {expected}:", result.stderr.splitlines()[0])
                else:
                    self.assertEqual(result.returncode, 0, result)
                    self.assertEqual(result.stdout, expected + "\n")
                    self.assertEqual(result.stderr, "")
        compat.verify_previous_cli(self.cli, compat.ALPHA7_CLI)


if __name__ == "__main__":
    unittest.main()
