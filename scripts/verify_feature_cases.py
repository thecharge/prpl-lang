"""Generate the test index only after every named Rust test passes."""

import argparse
import os
from pathlib import Path
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ROOT / "tests/language/features.toml"
GUIDE = ROOT / "docs/dev/feature-tests.md"
TIERS = ("unit", "integration", "e2e")
REQUIRED = {"syntax", "compiler", "formatter", "optimization"}


def cases(features):
    missing = REQUIRED - features.keys()
    if missing:
        raise ValueError(f"Missing features: {sorted(missing)}")
    for feature, row in features.items():
        if set(row) != {"title", *TIERS} or not row["title"]:
            raise ValueError(f"Missing or unexpected tier for {feature}")
        for tier in TIERS:
            package, target, test = row[tier].split()
            if (tier == "unit") != (target == "lib") or (tier == "e2e") != (package == "prpl-cli"):
                raise ValueError(f"Wrong tier for {test}")
            scope = ["--lib"] if target == "lib" else ["--test", target]
            command = ["cargo", "test", "--locked", "-p", package, *scope, "--", "--exact", test]
            yield row["title"], tier, command


def verify_result(test, output):
    results = [line for line in output.splitlines() if line.startswith("test ")]
    if results.count(f"test {test} ... ok") != 1 or any(" ... ignored" in line for line in results):
        raise ValueError(f"Expected one passing test named {test}: {output}")


def render(features, execute):
    lines = ["# Language feature tests", "", "Run these commands from the repository root.",
             "The end-to-end tests use the compiler selected by delivery.",
             "The [conformance index](../guides/conformance-cases.md) lists more language rules.", ""]
    for title, tier, command in cases(features):
        verify_result(command[-1], execute(command))
        if tier == "unit":
            lines.extend([f"## {title}", ""])
        lines.extend([{"unit": "Unit", "integration": "Integration", "e2e": "End-to-end"}[tier],
                      "", "```sh", " ".join(command), "```", ""])
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    env = dict(os.environ, PRPL_BIN=str(args.candidate.resolve(strict=True)), PRPL_NO_CACHE="1")

    def execute(command):
        return subprocess.check_output(command, cwd=ROOT, env=env, text=True, timeout=180)

    page = render(tomllib.loads(INVENTORY.read_text()), execute)
    if args.write:
        GUIDE.write_text(page)
    elif GUIDE.read_text() != page:
        raise ValueError(f"Stale feature tests: {GUIDE}")
    print("All feature test tiers passed.")


if __name__ == "__main__":
    main()
