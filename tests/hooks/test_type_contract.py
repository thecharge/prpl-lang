"""Pin independent strict TypeScript outcomes and the corresponding PRPL phases."""

import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
TS = ROOT / "web/node_modules/typescript"
CASES = json.loads((ROOT / "tests/language/type_contract.json").read_text())
DIGEST = "2cf94b017788761cff62c0f58d6fa3c299afd0c51f6576ca5786f5762b172962"
EXPECTED = {
    "index_conflict": (2411, "check"),
    "mixed_members": (7061, "check"),
    "missing_key": (2322, "check"),
    "widened": (None, "run"),
    "nested": (None, "run"),
    "mapped": (None, "run"),
    "known_write": (2322, "check"),
    "dynamic_write": (None, "runtime"),
}


def compiler():
    entry = TS / "lib/_tsc.js"
    version = json.loads((TS / "package.json").read_text())["version"]
    if version != "6.0.2" or hashlib.sha256(entry.read_bytes()).hexdigest() != DIGEST:
        raise ValueError("unexpected TypeScript reference compiler")
    return entry


def diagnostics(cases):
    with tempfile.TemporaryDirectory() as work:
        paths = []
        for case in cases:
            name = case["id"] + ".ts"
            (Path(work) / name).write_text("export {};\n" + "\n".join(case["typescript"]) + "\n")
            paths.append(name)
        result = subprocess.run(
            ["node", compiler(), "--ignoreConfig", "--strict", "--noUncheckedIndexedAccess",
             "--exactOptionalPropertyTypes", "--noEmit", "--pretty", "false", *paths],
            cwd=work, text=True, capture_output=True, check=False,
        )
    if result.returncode != 2 or result.stderr:
        raise AssertionError(result.stderr + result.stdout)
    errors = []
    for line in result.stdout.splitlines():
        if line.startswith("  ") and errors:
            continue
        match = re.fullmatch(r"(\w+)\.ts\(\d+,\d+\): error TS(\d+): .*", line)
        if not match:
            raise AssertionError(line)
        errors.append((match[1], int(match[2])))
    return sorted(errors)


class Reference(unittest.TestCase):
    def test_pairs(self):
        self.assertCountEqual([c["id"] for c in CASES], EXPECTED.keys())
        for case in CASES:
            self.assertEqual((case["ts_error"], case["phase"]), EXPECTED[case["id"]])
            self.assertTrue(all(case["prpl"]) and case["prpl"])
            self.assertEqual("stdout" in case, case["phase"] != "check")
            self.assertEqual("invalid_key" in case, case["phase"] == "runtime")

    def test_strict_outcomes_and_repair(self):
        expected = sorted((c["id"], c["ts_error"]) for c in CASES if c["ts_error"])
        broken = [dict(c, typescript=[line.replace(" | 'value'", "") for line in c["typescript"]])
                  if c["id"] == "widened" else c for c in CASES]
        self.assertIn(("widened", 2411), diagnostics(broken))
        self.assertEqual(diagnostics(CASES), expected)


if __name__ == "__main__":
    unittest.main()
