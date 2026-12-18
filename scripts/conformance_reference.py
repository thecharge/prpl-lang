"""Render the language reference index from completed CLI comparisons."""

from itertools import groupby
from pathlib import Path

GUIDE = Path(__file__).resolve().parents[1] / "docs/guides/conformance-cases.md"
SOURCE = "https://github.com/thecharge/prpl-lang/blob/main/tests/language/conformance"


def render(results):
    rows = sorted(results, key=lambda row: (row["command"], row["file"]))
    if not rows or any(not row["pass"] or not row["covers"] for row in rows):
        raise ValueError("Each documented case needs a passing test and a specification rule.")
    lines = [
        "# Language conformance examples", "",
        "Open a case to read its PRPL source and expected behavior.",
        "Each row shows the command, specification rules, and observed exit code.",
        "The comparison column describes how the runner checked native and VM results.", "",
        "Run the suite from the repository root.", "",
        "```sh", "python3 -B scripts/run_conformance.py --differential", "```", "",
    ]
    for command, cases in groupby(rows, key=lambda row: row["command"]):
        lines += [f"## `prpl {command}`", "", "| Case | Rules | Exit code | Backend comparison |", "| --- | --- | --- | --- |"]
        for case in cases:
            path = case["file"]
            rules = ", ".join(case["covers"])
            comparison = case["comparison"] or "Single command"
            lines.append(f"| [{path}]({SOURCE}/{path}) | {rules} | {case['exit']} | {comparison} |")
        lines.append("")
    return "\n".join(lines)


def verify_reference(results, write, destination=GUIDE):
    text = render(results)
    if write:
        destination.write_text(text, encoding="utf-8")
    elif destination.read_text(encoding="utf-8") != text:
        raise ValueError("Conformance reference drift. Replay the differential suite with --write-docs.")
