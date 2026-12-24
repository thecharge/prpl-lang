"""Keep the numerical review table synchronized with the compiler inventory."""

import csv
from pathlib import Path
import unittest


LANGUAGE = Path(__file__).resolve().parents[1] / "language"
TABLE = (LANGUAGE / "NUMERIC_CONTRACTS.md").read_text(encoding="utf-8")
MODULES = set(
    "math array frame plot linalg stats fft signal optimize integrate "
    "interpolate sparse spatial ndimage".split()
)


def inventory():
    with (LANGUAGE / "provider_matrix.tsv").open(encoding="utf-8", newline="") as stream:
        return {
            row["operation"]
            for row in csv.DictReader(stream, delimiter="\t")
            if row["operation"].partition(".")[0] in MODULES
        }


def contracts(table):
    reviewed = set()
    rows = table.split("| --- | --- | --- | --- |\n", 1)[1]
    for row in rows.splitlines():
        fields = [cell.strip() for cell in row.strip("|").split("|")]
        if len(fields) != 4 or not all(fields):
            raise ValueError(f"incomplete contract: {row}")
        module, names, _, _ = fields
        for name in names.split():
            for suffix in ("", "_f32") if module == "math" else ("",):
                operation = f"{module}.{name}{suffix}"
                if operation in reviewed:
                    raise ValueError(f"duplicate contract: {operation}")
                reviewed.add(operation)
    return reviewed


class Contracts(unittest.TestCase):
    def test_inventory(self):
        self.assertSetEqual(contracts(TABLE), inventory())

    def test_missing_and_unknown(self):
        edited = TABLE.replace("abs copysign", "unknown copysign", 1)
        self.assertEqual(inventory() - contracts(edited), {"math.abs", "math.abs_f32"})
        self.assertEqual(contracts(edited) - inventory(), {"math.unknown", "math.unknown_f32"})

    def test_duplicates(self):
        with self.assertRaisesRegex(ValueError, "duplicate contract"):
            contracts(TABLE.replace("abs copysign", "abs abs copysign", 1))

    def test_both_rules_required(self):
        for row in ("| array | sum | | Linear |", "| array | sum | Exact | |"):
            with self.subTest(row=row), self.assertRaisesRegex(ValueError, "incomplete"):
                contracts(TABLE + row + "\n")


if __name__ == "__main__":
    unittest.main()
