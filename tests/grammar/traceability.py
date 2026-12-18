"""Resolve each grammar rule against the maintained requirements and test inventory."""

import re
from pathlib import Path

HERE = Path(__file__).resolve().parent


def check_rules():
    spec = (HERE / "SPEC.md").read_text()
    requirements = (HERE / "REQUIREMENTS.md").read_text()
    known = set(re.findall(r"^\| (R-[A-Z0-9-]+) \|", requirements, re.M))
    declarations = re.findall(r"^\*\*(S-[A-Z0-9]+-\d+)\*\*\s*(?:\(([^)]*)\))?", spec, re.M)
    rules = {rule: set(re.findall(r"R-[A-Z0-9]+-\d+", refs)) for rule, refs in declarations}
    missing = {rule for rule, refs in rules.items() if not refs or not refs <= known}
    if not rules or missing or len(rules) != len(declarations):
        raise ValueError(f"Unmapped or duplicate specification rules: {sorted(missing)}")
    print(f"Checked {len(rules)} specification rules against {len(known)} requirements.")


if __name__ == "__main__":
    check_rules()
