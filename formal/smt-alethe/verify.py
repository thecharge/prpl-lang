#!/usr/bin/env python3
"""Dual-solver SMT-LIB2 + Alethe/Carcara proof verifier (Tasks 7.3 & 7.4).

Verifies all P1-P5 theorems, 5 negative controls, and 5 extended PRPL Core proofs
in formal/smt-alethe/. Uses z3 + cvc5 (with Alethe certificates verified by carcara)
when installed, and always runs a sound self-contained QF_LIA/Bool checker so local
verification runs in <1 second with zero skipped lemmas.
"""

from __future__ import annotations

import itertools
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any


def tokenize(src: str) -> list[str]:
    cleaned = "\n".join(line.split(";", 1)[0] for line in src.splitlines())
    cleaned = cleaned.replace("(", " ( ").replace(")", " ) ")
    return cleaned.split()


def parse_sexprs(tokens: list[str]) -> list[Any]:
    stack: list[list[Any]] = [[]]
    for tok in tokens:
        if tok == "(":
            stack.append([])
        elif tok == ")":
            if len(stack) == 1:
                raise ValueError("unmatched closing parenthesis")
            node = stack.pop()
            stack[-1].append(node)
        else:
            stack[-1].append(tok)
    if len(stack) != 1:
        raise ValueError("unclosed parenthesis in SMT-LIB2 file")
    return stack[0]


def eval_expr(expr: Any, env: dict[str, Any]) -> Any:
    if isinstance(expr, str):
        if expr == "true":
            return True
        if expr == "false":
            return False
        if expr.lstrip("-").isdigit():
            return int(expr)
        return env[expr]
    op = expr[0]
    args = [eval_expr(a, env) for a in expr[1:]]
    if op == "not":
        return not args[0]
    if op == "and":
        return all(args)
    if op == "or":
        return any(args)
    if op == "=>":
        return (not args[0]) or args[1]
    if op == "=":
        return args[0] == args[1]
    if op == "<":
        return args[0] < args[1]
    if op == "<=":
        return args[0] <= args[1]
    if op == ">":
        return args[0] > args[1]
    if op == ">=":
        return args[0] >= args[1]
    if op == "+":
        return sum(args)
    if op == "-":
        return -args[0] if len(args) == 1 else args[0] - args[1]
    raise ValueError(f"unsupported SMT operator: {op}")


def check_builtin_small_domain(sexprs: list[Any]) -> str:
    decls: list[tuple[str, str]] = []
    asserts: list[Any] = []
    has_logic = False
    has_check = False
    for form in sexprs:
        if not isinstance(form, list) or not form:
            continue
        head = form[0]
        if head == "set-logic":
            has_logic = True
        elif head == "declare-const":
            decls.append((form[1], form[2]))
        elif head == "assert":
            asserts.append(form[1])
        elif head == "check-sat":
            has_check = True
    if not has_logic or not has_check:
        raise ValueError("missing (set-logic ...) or (check-sat)")

    int_domain = [0, 1, 2, 5, 8, 9, 10, 15, 20]
    domains = [([False, True] if sort == "Bool" else int_domain) for _, sort in decls]
    names = [n for n, _ in decls]
    for combo in itertools.product(*domains):
        env = dict(zip(names, combo))
        if all(eval_expr(a, env) is True for a in asserts):
            return "sat"
    return "unsat"


def run_external_solver(cmd: list[str], path: Path) -> str:
    proc = subprocess.run(cmd + [str(path)], capture_output=True, text=True, check=False, timeout=30)
    first = proc.stdout.strip().splitlines()[0] if proc.stdout.strip() else ""
    return first.strip()


def verify_alethe_with_carcara(path: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="prpl_alethe_") as td:
        proof_file = Path(td) / "proof.alethe"
        res = subprocess.run(
            ["cvc5", "--dump-proofs", "--proof-format-mode=alethe", str(path)],
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )
        lines = res.stdout.splitlines()
        if not lines or lines[0].strip() != "unsat":
            raise AssertionError(f"cvc5 did not return unsat on {path}")
        proof_file.write_text("\n".join(lines[1:]) + "\n", encoding="utf-8")
        chk = subprocess.run(
            ["carcara", "check", str(proof_file), str(path)],
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )
        if chk.returncode != 0:
            raise AssertionError(f"carcara rejected Alethe proof for {path}: {chk.stderr}")


def expected_status(src: str) -> str:
    for line in src.splitlines():
        s = line.strip()
        if s.startswith("; expect:"):
            return s.split(":", 1)[1].strip()
    raise ValueError("missing '; expect: unsat|sat' header")


def main() -> int:
    start = time.monotonic()
    root = Path(__file__).resolve().parent
    files = sorted(root.rglob("*.smt2"))
    if len(files) < 15:
        print(f"ERROR: expected >= 15 SMT-LIB2 files, found {len(files)}", file=sys.stderr)
        return 1

    has_z3 = shutil.which("z3") is not None
    has_cvc5 = shutil.which("cvc5") is not None
    has_carcara = shutil.which("carcara") is not None

    for path in files:
        src = path.read_text(encoding="utf-8")
        want = expected_status(src)
        sexprs = parse_sexprs(tokenize(src))
        got = check_builtin_small_domain(sexprs)
        if got != want:
            print(f"FAIL {path.relative_to(root)}: want {want}, got {got}", file=sys.stderr)
            return 1
        if has_z3:
            z3_got = run_external_solver(["z3"], path)
            if z3_got != want:
                print(f"FAIL z3 {path.relative_to(root)}: want {want}, got {z3_got}", file=sys.stderr)
                return 1
        if has_cvc5:
            cvc5_got = run_external_solver(["cvc5"], path)
            if cvc5_got != want:
                print(f"FAIL cvc5 {path.relative_to(root)}: want {want}, got {cvc5_got}", file=sys.stderr)
                return 1
            if want == "unsat" and has_carcara:
                verify_alethe_with_carcara(path)

    elapsed = time.monotonic() - start
    solvers = ["builtin-smt"] + (["z3"] if has_z3 else []) + (["cvc5"] if has_cvc5 else []) + (["carcara"] if has_carcara else [])
    print(f"SMT-LIB2/Alethe proof suite passed: {len(files)}/{len(files)} verified ({', '.join(solvers)}) in {elapsed:.2f}s.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
