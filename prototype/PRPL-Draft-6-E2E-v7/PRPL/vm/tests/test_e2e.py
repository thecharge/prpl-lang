"""End-to-end tests: the prpl command, as a user runs it."""

import json

from kit import case
from factories import prpl, source_file


@case("03-e2e/01-exit-codes", "e2e")
def exit_codes_say_what_happened(doc):
    """# Exit codes say what happened
    0 is success. 1 is `exit`. 2 is a fault. 3 is a compile error."""
    cases = {"ok": 'print("hi")\n', "exit": 'exit "stop here"\n', "fault": 'assert(false, "no")\n', "compile": "let n = 1\nn = 2\n"}
    got = {}
    for name, src in cases.items():
        got[name] = prpl("run", source_file(src), "--level", "2")[0]
    doc.show("codes", got)
    assert got == {"ok": 0, "exit": 1, "fault": 2, "compile": 3}


@case("03-e2e/02-check-json", "e2e")
def check_json_has_every_field(doc):
    """# Diagnostics are data
    `prpl check --json` gives each problem with a code, file, line, message, why, and fix."""
    code, out, _ = prpl("check", source_file("let n = 1\nn = 2\n"), "--json")
    d = json.loads(out)[0]
    doc.show("keys", sorted(d))
    doc.show("code", d["code"])
    assert {"code", "file", "line", "message", "why", "fix"} <= set(d) and code == 3


@case("03-e2e/03-fmt", "e2e")
def fmt_finds_non_canonical_code(doc):
    """# One canonical form
    `prpl fmt --check` fails on code that is not in the one canonical form."""
    good = prpl("fmt", source_file("let x = 1\n"), "--check")[0]
    bad = prpl("fmt", source_file("let x=1\n"), "--check")[0]
    doc.show("canonical", good)
    doc.show("not canonical", bad)
    assert good == 0 and bad != 0


@case("03-e2e/04-prove", "e2e")
def prove_finds_a_counterexample(doc):
    """# A proof finds the bad case
    `prpl prove` says "proved" or gives the exact values that break the claim."""
    src = (
        "fn twice(n: int): int {\n    return n * 2\n}\n"
        'prove "twice is bigger" {\n    let n: int(0, 100) = any()\n    assert(twice(n) > n)\n}\n'
    )
    code, out, _ = prpl("prove", source_file(src), "--level", "2")
    doc.show("exit", code)
    doc.show("report", out.strip().splitlines()[0])
    assert code != 0 and "n = 0" in out


@case("03-e2e/05-doc", "e2e")
def doc_writes_pages_only_from_passing_tests(doc):
    """# The book comes from passing tests
    `prpl doc --check` on the PRPL book shows that every page matches a passing test."""
    import os

    book = os.path.join(os.path.dirname(__file__), "..", "..", "book")
    code, out, _ = prpl("doc", book, "--check")
    doc.show("exit", code)
    doc.show("result", out.strip())
    assert code == 0


@case("03-e2e/06-ast-metrics", "e2e")
def ast_json_counts_lines(doc):
    """# The AST counts lines exactly
    `prpl ast --json` gives each function its line count, from `fn` to the closing brace."""
    src = "fn f(n: int): int {\n    let m = n + 1\n    return m\n}\nprint(f(1))\n"
    meta = json.loads(prpl("ast", source_file(src), "--json")[1])[0]["meta"]
    doc.show("lines", meta["lines"])
    doc.show("complexity", meta["complexity"])
    assert meta["lines"] == 4 and meta["complexity"] == 1


@case("03-e2e/07-profile-tasks", "e2e")
def profile_counts_one_task_per_round(doc):
    """# Each cap round is one task
    `prpl profile` counts the main task and one task per round of a `cap` loop."""
    src = "let xs = for i in 0..10 cap 2 {\n    yield i\n}\nprint(len(xs))\n"
    out = prpl("profile", source_file(src), "--level", "2")[1]
    line = next(x.strip() for x in out.splitlines() if "tasks:" in x)
    doc.show("profile", line)
    assert line == "tasks: 11, cap loops: 1"
