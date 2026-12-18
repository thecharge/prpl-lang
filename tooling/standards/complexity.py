"""Measure decision paths in first-party functions and shell entry points."""

import argparse
import subprocess
import tomllib
from bisect import bisect_left
from collections import defaultdict
from pathlib import Path

import lizard
from ast_grep_py import SgRoot

from check import POLICY, git_paths, read_source
from vendor import verified_git_files


def shell_metrics(source):
    root = SgRoot(source, "bash").root()
    functions = [root, *root.find_all(kind="function_definition")]
    decisions = {
        "if_statement",
        "elif_clause",
        "while_statement",
        "for_statement",
        "c_style_for_statement",
        "case_item",
        "&&",
        "||",
    }
    for fn in functions:
        pending = list(fn.children())
        score = 1
        while pending:
            node = pending.pop()
            if node.kind() != "function_definition":
                score += node.kind() in decisions
                pending.extend(node.children())
        name = fn.field("name").text() if fn != root else "<script>"
        yield name, fn.range().start.line + 1, score


def metrics(path, source):
    if path.endswith(".sh") or source.startswith(
        ("#!/usr/bin/env bash", "#!/bin/bash", "#!/bin/sh")
    ):
        yield from shell_metrics(source)
        return
    filename = path if Path(path).suffix else path + ".py"
    for fn in lizard.analyze_file.analyze_source_code(filename, source).function_list:
        yield fn.name, fn.start_line, fn.cyclomatic_complexity


def sources(paths, policy, staged):
    for path in paths:
        if path.startswith(tuple(policy["copies"])) or (
            not staged and not Path(path).is_file()
        ):
            continue
        suffix = Path(path).suffix
        if suffix in policy["extensions"]:
            yield path, read_source(path, staged)
        elif not suffix and (path.startswith(".githooks/") or Path(path).is_file()):
            if staged:
                marker = subprocess.check_output(["git", "show", f":{path}"])[:2]
            else:
                with Path(path).open("rb") as stream:
                    marker = stream.read(2)
            if marker == b"#!":
                yield path, read_source(path, staged)


def violations(path, source, maximum, previous=""):
    prior = defaultdict(list)
    if previous:
        for name, _, score in metrics(path, previous):
            if score > maximum:
                prior[name].append(score)
        for scores in prior.values():
            scores.sort()
    for name, line, score in metrics(path, source):
        if score <= maximum:
            continue
        scores = prior[name]
        index = bisect_left(scores, score)
        if index == len(scores):
            yield f"{path}:{line}: {name} has complexity {score} (maximum {maximum})"
        else:
            scores.pop(index)


def file_length(path, source, maximum, previous=""):
    """Include blank lines and an unterminated last line, as the compiler does."""
    def lines(text):
        return text.count("\n") + int(bool(text) and not text.endswith("\n"))

    count = lines(source)
    if count > max(maximum, lines(previous)):
        return f"{path}: {count} lines (maximum {maximum})"
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--staged", action="store_true")
    args = parser.parse_args()
    policy = tomllib.loads(read_source(POLICY, args.staged))["complexity"]
    paths = (
        git_paths("diff", "--cached", "--name-only", "--diff-filter=ACMR")
        if args.staged
        else git_paths("ls-files", "--cached", "--others", "--exclude-standard")
    )
    count = 0
    oversized = 0
    try:
        verified = verified_git_files(policy["vendor"], args.staged)
    except (OSError, ValueError) as error:
        print(error)
        return 1
    for path, source in sources((p for p in paths if p not in verified), policy, args.staged):
        previous = ""
        if args.staged:
            previous = subprocess.run(
                ["git", "show", f"HEAD:{path}"], capture_output=True
            ).stdout.decode()
        for issue in violations(path, source, policy["maximum"], previous):
            print(issue)
            count += 1
        issue = file_length(path, source, policy["max_file_lines"], previous)
        if issue:
            print(issue)
            oversized += 1
    print(f"Complexity violations: {count}")
    print(f"File length violations: {oversized}")
    return int(bool(count or oversized))


if __name__ == "__main__":
    raise SystemExit(main())
