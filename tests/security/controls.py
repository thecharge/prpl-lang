"""Bind the threat model to executable regressions and render the public reference."""

import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CATEGORIES = (
    "Spoofing",
    "Tampering",
    "Repudiation",
    "Information disclosure",
    "Denial of service",
    "Elevation of privilege",
)
GUIDE = ROOT / "docs/guides/security-regression-tests.md"


def load_controls():
    with (ROOT / "security/stride.toml").open("rb") as source:
        return tomllib.load(source)


def validate_controls(groups, tests):
    if set(groups) != set(CATEGORIES) or not all(groups.values()):
        raise ValueError("Each STRIDE category needs at least one test.")
    names = [name for cases in groups.values() for name in cases]
    if len(set(names)) != len(names) or set(names) != set(tests):
        raise ValueError("The threat model and security test inventory differ.")
    for group, cases in groups.items():
        if any(not name.startswith(f"test_{group[0].lower()}") for name in cases):
            raise ValueError(f"A test is registered under the wrong threat: {group}")


def render(groups):
    lines = [
        "# Security regression tests",
        "",
        "Run these checks from a source checkout with Python 3.11 or later.",
        "Build the compiler first, or set `PRPL_BIN` to an existing compiler.",
        "",
        "```sh",
        "cargo build --locked -p prpl-cli",
        "PRPL_BIN=target/debug/prpl python3 -B tests/security/run_stride_suite.py",
        "```",
        "",
    ]
    for group in CATEGORIES:
        lines.extend([f"## {group}", ""])
        lines.extend(
            f"- {summary} Test `{name}`." for name, summary in groups[group].items()
        )
        lines.append("")
    return "\n".join(lines)


def check_guide(groups, write, destination=GUIDE):
    text = render(groups)
    if write:
        destination.write_text(text)
    elif destination.read_text() != text:
        raise ValueError(
            "Security reference drift. Run the STRIDE suite with --write-docs."
        )
