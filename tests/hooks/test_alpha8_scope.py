"""Check report coverage and order separately from acceptance of the work."""
from pathlib import Path
import re
import unittest

CHANGES = Path(__file__).resolve().parents[2] / "openspec/changes"
FINDING = re.compile(r"(?<!\w)(?:T[1-5]\.\d+|T6|(?:SEC|TST|PRF|PKG|OBS|MIS|R|B|C)\d+)(?!\w|\.\d)")


def sequence(prefix, count):
    return [f"{prefix}{n}" for n in range(1, count + 1)]


STAGES = [
    ("Trust", [*sequence("TST", 13), *sequence("PRF", 4), "R1", "R21"]),
    ("Security", [*sequence("SEC", 6), "B1", "R2", "B12", "R14", "OBS2", "T1.1"]),
    ("Decisions", ["T1.2", "T4.12", "MIS6", "MIS7", "PKG8"]),
    ("Correct results", [
        *sequence("B", 11)[1:], "B13", *sequence("R", 8)[2:], "R13", "R15", "R16", "R18",
        *sequence("T1.", 11), *sequence("T2.", 9), "C1", *sequence("MIS", 5)[1:], "MIS9",
    ]),
    ("Checker", [
        *sequence("T3.", 4), *sequence("T4.", 12), *sequence("T5.", 3),
        "T6", *sequence("C", 9)[1:], "MIS1",
    ]),
    ("Projects", [*sequence("PKG", 11), "OBS1", *sequence("OBS", 11)[2:]]),
    ("Memory", ["R31", "R25", "R20", "R11", "R24", "R17", "R22", "R23", "R32", "R28", "R33", "R9", "MIS8"]),
    ("Speed", ["R26", "R27", "R34", "R35", "R10", "R12", "C10"]),
    ("Size and release", ["R29", "R30", "R36", "R19"]),
]


# Reviewed minimum inventory by section, independent of the current checkbox state.
# New sections require a corresponding review. New rows may extend an existing section.
SECTION_SIZES = (
    300, 8, 31, 24, 12, 17, 16, 20, 28, 20,
    36, 7, 11, 15, 37, 12, 9, 17, 16, 28,
    15, 55, 46, 44, 33, 11, 13, 38, 26, 18,
    25, 10, 16, 31, 66, 15, 27, 34, 66, 41,
    46, 32, 37, 50, 77, 16, 48, 43, 27, 5,
)


def regression_tasks(register):
    tasks = re.findall(r"^- \[[ x]\] (\d+)\.(\d+) (.+)$", register, re.M)
    numbers = [(int(section), int(index)) for section, index, _ in tasks]
    observed = set(numbers)
    sections = set(range(1, len(SECTION_SIZES) + 1))
    if len(observed) != len(numbers) or {s for s, _ in numbers} != sections:
        raise ValueError("missing section or duplicate task")
    for section, count in enumerate(SECTION_SIZES, 1):
        if any((section, index) not in observed for index in range(1, count + 1)):
            raise ValueError(f"missing reviewed task in section {section}")
    checks = {int(i): text for section, i, text in tasks if section == "1"}
    if not set(range(1, 301)) <= checks.keys():
        raise ValueError("missing regression task")
    return checks


def check_scope(review, register, resolution):
    rows = re.findall(r"^\| (\d+) ([^|]+?) \| ([^|]+?) \|", review, re.M)
    stages = [(str(i), name, " ".join(items)) for i, (name, items) in enumerate(STAGES, 1)]
    if rows != stages:
        raise ValueError("review stage membership or order changed")
    checks = regression_tasks(register)
    implemented = "\n".join(checks.values())
    mapped = set(FINDING.findall(implemented))
    for work, bugs in re.findall(r"^\| (R\d+) \| ([^|]+) \|", resolution, re.M):
        if work in mapped:
            mapped.update(re.findall(r"\bB\d+\b", bugs))
    expected = {item for _, items in STAGES for item in items}
    if expected - mapped:
        raise ValueError(f"unmapped report IDs {sorted(expected - mapped)}")
    if any(not checks[i].startswith("R36 ") for i in range(294, 298)):
        raise ValueError("missing shared-stack work")
    return len(expected)


class Alpha8Scope(unittest.TestCase):
    def test_inventory_and_recovery(self):
        locations = [CHANGES / "deliver-prpl-alpha-8", *(CHANGES / "archive").glob("*-deliver-prpl-alpha-8")]
        root, = [entry for entry in locations if entry.is_dir()]
        review = (root / "combined-review.md").read_text()
        register = (root / "tasks.md").read_text()
        resolution = (root / "resolution.md").read_text()
        for lost in [review.replace("PRF2 ", ""), review.replace("1 Trust", "2 Trust"), review.replace(" R36", "")]:
            with self.assertRaisesRegex(ValueError, "stage"):
                check_scope(lost, register, resolution)
        for lost in [register.replace("1.295 ", "1.294 "), register.replace("1.296 R36", "1.296 Research")]:
            with self.assertRaises(ValueError):
                check_scope(review, lost, resolution)
        for section in (2, 46, 47, 48, 49, 50):
            marker = f" {section}.1 "
            omitted = "\n".join(line for line in register.splitlines() if not (line.startswith("- [") and marker in line))
            with self.assertRaisesRegex(ValueError, "missing reviewed task"):
                check_scope(review, omitted, resolution)
        with self.assertRaisesRegex(ValueError, "B12"):
            check_scope(review, register, resolution.replace("B12", ""))
        self.assertEqual(check_scope(review, register, resolution), 153)


if __name__ == "__main__":
    unittest.main()
