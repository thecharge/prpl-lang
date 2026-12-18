"""Extract scheduling hints and timings. A historical result never counts as a test."""

import argparse
import json
from pathlib import Path
import re

MARKER = b"/* ~ changed by cargo-mutants ~ */"
FAILURE = re.compile(r"^\s*FAIL\s+\[[^]]+\]\s+\(\s*\d+/\d+\) ([\w:/-]+) ([\w:]+)\s*$", re.M)
SOURCE = re.compile(r"crates/[\w-]+/src/(?:\w+/)*\w+\.rs")
SLOW_SECONDS = 10


def detector(folder, row):
    log = Path(row["log_path"])
    if log.parent != Path("log") or row["summary"] != "CaughtMutant":
        return None
    target = folder / log
    if not target.is_file() or target.is_symlink() or not target.resolve().is_relative_to(folder.resolve()):
        return None
    match = FAILURE.search(target.read_text(errors="replace"))
    return match.groups() if match else None


def observations(folder):
    report = json.loads((folder / "outcomes.json").read_bytes())
    for row in report["outcomes"][1:]:
        mutation = row["scenario"]["Mutant"]
        phases = {item["phase"]: item["duration"] for item in row["phase_results"]}
        yield mutation, phases, detector(folder, row)


def learn(root):
    hints = {}
    for path in sorted(root.glob("*/campaign-*/**/mutants.out/outcomes.json"), key=lambda p: p.stat().st_mtime_ns):
        if path.is_symlink() or not path.resolve().is_relative_to(root.resolve()):
            continue
        try:
            for mutation, _, test in observations(path.parent):
                source = mutation["file"]
                if test and SOURCE.fullmatch(source) and not Path(source).is_symlink():
                    line = str(mutation["span"]["start"]["line"])
                    hints.setdefault(source, {}).setdefault(line, {})[mutation["replacement"]] = test
        except (OSError, ValueError, TypeError, KeyError, AttributeError):
            continue
    return hints


def sources(hints, diff):
    """Include new files even when no historical detector exists."""
    selected = {}
    for line in diff.splitlines():
        if line.startswith("+++ b/") and SOURCE.fullmatch(line[6:]):
            source = Path(line[6:])
            if source.is_file() and source.resolve().is_relative_to(Path.cwd()) and MARKER not in source.read_bytes():
                selected[line[6:]] = hints.get(line[6:], {})
    return selected


def outliers(folder):
    rows = []
    for mutation, phases, test in observations(folder):
        seconds = sum(phases.values())
        if seconds >= SLOW_SECONDS:
            rows.append(dict(name=mutation["name"], seconds=seconds, phases=phases, detector=test))
    return sorted(rows, key=lambda row: -row["seconds"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["learn", "outliers"])
    parser.add_argument("folder", type=Path)
    parser.add_argument("--diff", type=Path)
    args = parser.parse_args()
    result = learn(args.folder) if args.command == "learn" else outliers(args.folder)
    if args.diff:
        result = sources(result, args.diff.read_text(errors="replace"))
    print(json.dumps(result))
