"""Reproduce the slow lines of a prior campaign and sample every compiler backend."""

from collections import defaultdict
import json
from pathlib import Path
import re

from mutation_history import SOURCE, outliers

REFERENCE = "1545ffde00c4299b8d0efb184a3faa7faa697cbd"
PACKAGES = {"prpl-backend", "prpl-check", "prpl-cli", "prpl-pkg", "prpl-syntax", "prpl-lsp",
            "prpl-vm", "prpl-wasm-web"}


def changed_lines(diff):
    source = None
    result = defaultdict(set)
    for line in diff.decode().splitlines():
        if line.startswith("+++ b/"):
            source = line[6:]
        match = re.match(r"@@ -[\d,]+ \+(\d+)(?:,(\d+))? @@", line)
        if match:
            start = int(match[1])
            result[source].update(range(start, start + int(match[2] or 1)))
    return result


def selection(folder, changed):
    slow = {row["name"] for row in outliers(folder)}
    if not slow:
        raise ValueError("No slow mutations in the reference")
    lines = defaultdict(set)
    seen = set()
    for row in json.loads((folder / "mutants.json").read_bytes()):
        package = row["package"]
        required = package in PACKAGES or package.startswith("prpl-backend-")
        if row["name"] in slow or (required and package not in seen):
            span = row["span"]
            candidates = range(span["start"]["line"], span["end"]["line"] + 1)
            actual = changed[row["file"]].intersection(candidates)
            if row["name"] in slow:
                actual = {span["start"]["line"]}
            if not actual:
                continue
            lines[row["file"]].add(min(actual))
            seen.add(package)
    if not PACKAGES <= seen or "prpl-backend-c11" not in seen:
        raise ValueError("Missing required packages")
    return lines, slow


def workload(folder, diff):
    lines, slow = selection(folder, changed_lines(diff))
    parts = []
    for source, numbers in sorted(lines.items()):
        if not SOURCE.fullmatch(source) or not Path(source).resolve().is_relative_to(Path.cwd()):
            raise ValueError("Invalid benchmark source")
        content = Path(source).read_bytes().splitlines()
        parts.append(f"--- a/{source}\n+++ b/{source}\n".encode())
        for line in sorted(numbers):
            parts.append(f"@@ -{line},1 +{line},1 @@\n-\n+".encode() + content[line - 1] + b"\n")
    return b"".join(parts), slow
