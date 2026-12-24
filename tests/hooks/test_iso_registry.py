"""Verify registry lookups, typed errors, and recovery through the candidate CLI."""

import os
import ipaddress
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ALL_ROWS = """use `std/iso` as codes
for item in codes.countries() {
    let found = codes.country(item.code) or exit
    assert(found.code == item.code)
    assert(found.alpha3 == item.alpha3)
    assert(found.numeric == item.numeric)
    assert(found.name == item.name)
    print(item.code, item.name)
}
for unit in codes.currencies() {
    let found = codes.currency_info(unit.code) or exit
    assert(found.code == unit.code)
    assert(found.numeric == unit.numeric)
    assert(found.name == unit.name)
    assert((found.minor_units or -1) == (unit.minor_units or -1))
    print(unit.code, unit.name)
}
"""

BOUNDARIES = """use `std/iso` as codes
let af = codes.country(` af `) or exit
print(af.numeric)
print(codes.CountryCode.BG, codes.CurrencyCode.EUR)
print(codes.country_code(`zz`) or `failed`, codes.currency(`zzz`) or `failed`)
print(codes.country(`zz`) is ValidationError, codes.currency_info(`zzz`) is ValidationError)
print(codes.country_currencies(`ZZ`) is ValidationError)
print(codes.country(`XK`) is ValidationError, codes.currency_info(`BGN`) is ValidationError)
print(codes.country(`7`) is ValidationError, codes.currency_info(`€`) is ValidationError)
let pa = codes.country_currencies(`PA`) or exit
for item in pa {
    print(item.currency, item.to, item.tender)
}
let ok = codes.country(codes.CountryCode.BG) or exit
print(ok.name)
"""


class Registry(unittest.TestCase):
    def invoke(self, source, *args, status=0):
        with tempfile.TemporaryDirectory() as work:
            Path(work, "main.prpl").write_text(source)
            result = subprocess.run([self.cli, *args, "--level", "2", "main.prpl"], cwd=work,
                                    env=dict(os.environ, PRPL_NO_CACHE="1"),
                                    text=True, capture_output=True, timeout=100)
        self.assertEqual(result.returncode, status, result.stderr)
        return result

    def compare(self, source):
        reference = self.invoke(source, "run", "--vm").stdout
        for options in [(), ("--tree-shake", "--optimize")]:
            self.assertEqual(self.invoke(source, "run", *options).stdout, reference)
        return reference.splitlines()

    def test_round_trip(self):
        rows = self.compare(ALL_ROWS)
        self.assertEqual(len(rows), 427)
        self.assertEqual(rows[:249], sorted(rows[:249]))
        self.assertEqual(rows[249:], sorted(rows[249:]))
        self.assertIn("BG Bulgaria", rows)
        self.assertIn("EUR Euro", rows)

    def test_boundaries(self):
        self.assertEqual(self.compare(BOUNDARIES), [
            "004", "BG EUR", "ZZ ZZZ", "true true", "true", "true true",
            "true true", "PAB null true", "USD null true", "Bulgaria",
        ])

    def test_components(self):
        source = (Path(__file__).resolve().parents[1] / "language/iso_parts.prpl").read_text()
        expected = [line[11:] for line in source.splitlines() if line.startswith("// expect: ")]
        self.assertEqual(self.compare(source), expected)

    def test_calendar_boundaries(self):
        source = (Path(__file__).resolve().parents[1] / "language/time_boundaries.prpl").read_text()
        expected = [line[11:] for line in source.splitlines() if line.startswith("// expect: ")]
        self.assertEqual(self.compare(source), expected)

    def test_temporal(self):
        source = (Path(__file__).resolve().parents[1] / "language/temporal.prpl").read_text()
        expected = [line[11:] for line in source.splitlines() if line.startswith("// expect: ")]
        self.assertEqual(self.compare(source), expected)

    def test_llvm(self):
        language = Path(__file__).resolve().parents[1] / "language"
        for path in [language / "modules/iso.prpl", language / "iso_parts.prpl", language / "time_boundaries.prpl",
                     language / "temporal.prpl"]:
            with tempfile.TemporaryDirectory() as work:
                cli = [self.cli, "build", "--backend", "llvm", "main.prpl", "-o", "program"]
                source = path.read_text()
                Path(work, "main.prpl").write_text(source)
                build = subprocess.run(cli, cwd=work, text=True, capture_output=True, timeout=100,
                                       env=dict(os.environ, PRPL_NO_CACHE="1"))
                self.assertEqual(build.returncode, 0, build.stderr)
                result = subprocess.run(["./program"], cwd=work, text=True, capture_output=True, timeout=20)
                self.assertEqual((result.returncode, result.stderr), (0, ""))
                self.assertEqual(result.stdout.splitlines(),
                                 [line[11:] for line in source.splitlines() if line.startswith("// expect: ")])

    def test_precedence(self):
        versions = ["1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta",
                    "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0",
                    "1.0.10", "1.20.0", "99999999999999999999999999999.0.0"]
        rows = ["use `std/iso`"]
        expected = []
        for i, current in enumerate(versions):
            for j in [i - 1, i, (i + 1) % len(versions)]:
                other = versions[j]
                rows.append(f"print(iso.semver_compare(`{current}+1`, `{other}+002`) or exit)")
                expected.append(str((i > j % len(versions)) - (i < j % len(versions))))
        self.assertEqual(self.compare("\n".join(rows)), expected)

    def test_address_bytes(self):
        rows = ["use `std/iso`"]
        expected = []
        samples = ["::", "::1", "2001:db8::1", "fe80::", "::ffff:192.0.2.128",
                   "1:2:3:4:5:6:192.0.2.1", "0.0.0.0", "255.255.255.255"]
        for i, raw in enumerate(samples):
            ip = ipaddress.ip_address(raw)
            rows.extend([f"let v{i} = iso.ip_info(`{raw}`) or exit", f"print(v{i}.version, v{i}.bytes)"])
            expected.append(f"{ip.version} {list(ip.packed)}")
        for raw in [":::", "a::b::c", "1:2:3:4:5:6:7:8::", "1:2:3", "12345::",
                    "1.0.0.1::", "001.2.3.4", "256.0.0.1", "fe80::1%4", "192.0.2.1:80"]:
            rows.append(f"assert(iso.ip_info(`{raw}`) is ValidationError)")
        self.assertEqual(self.compare("\n".join(rows)), expected)

    def test_rejections_and_recovery(self):
        cases = [
            ("print(iso.CountryCode.ZZ)", "E002"),
            ("print(iso.CurrencyCode.eur)", "E002"),
            ("print(iso.currency_info(8))", "E005"),
            ("print(iso.country())", "E005"),
            ("print(iso.countries(`BG`))", "E005"),
            ("print(iso.country(`BG`).code)", "E006"),
            ("print(iso.semver_compare(`1.0.0`))", "E005"),
            ("print(iso.email_info(`a@b.c`).local)", "E006"),
            ("let c = iso.phone(`+12025550123`) or exit\nprint(c.region)", "E005"),
            ("let c = iso.country(`BG`) or exit\nprint(c.minor_units)", "E005"),
        ]
        for bad, code in cases:
            result = self.invoke("use `std/iso`\n" + bad, "check", status=3)
            self.assertIn(code, result.stderr, bad)
        self.invoke(BOUNDARIES, "check")


if __name__ == "__main__":
    Registry.cli = Path(sys.argv.pop(1)).resolve()
    unittest.main()
