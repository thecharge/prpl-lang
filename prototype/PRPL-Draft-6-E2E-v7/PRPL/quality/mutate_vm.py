#!/usr/bin/env python3
"""Mutation tests for the VM itself.

It copies the project, makes one small change to one VM module, and runs the test suites.
A change is killed when a suite fails. It writes quality/VM-MUTATION.md.

python3 quality/mutate_vm.py [--sample N] [--seed S]
"""

import argparse
import ast
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MODULES = [
    "lexer",
    "parser",
    "checker",
    "typecheck",
    "values",
    "validate",
    "interp",
    "packages",
    "stdlib",
    "docgen",
    "quality",
    "testrun",
    "lsp",
]
SWAP_CMP = {
    ast.Lt: ast.LtE,
    ast.LtE: ast.Lt,
    ast.Gt: ast.GtE,
    ast.GtE: ast.Gt,
    ast.Eq: ast.NotEq,
    ast.NotEq: ast.Eq,
    ast.In: ast.NotIn,
    ast.NotIn: ast.In,
    ast.Is: ast.IsNot,
    ast.IsNot: ast.Is,
}
SWAP_BIN = {ast.Add: ast.Sub, ast.Sub: ast.Add, ast.Mult: ast.Add}


def sites(tree):
    """Every place a change can go, as (index, line, description)."""
    out = []
    for node in ast.walk(tree):
        if isinstance(node, ast.Compare):
            for op in node.ops:
                if type(op) in SWAP_CMP:
                    out.append((node, op, f"`{op.__class__.__name__}` became `{SWAP_CMP[type(op)].__name__}`"))
        elif isinstance(node, ast.BoolOp):
            out.append((node, None, f"`{node.op.__class__.__name__}` became `{'Or' if isinstance(node.op, ast.And) else 'And'}`"))
        elif isinstance(node, ast.BinOp) and type(node.op) in SWAP_BIN and not isinstance(node.left, ast.Constant | ast.JoinedStr):
            out.append((node, None, f"`{node.op.__class__.__name__}` became `{SWAP_BIN[type(node.op)].__name__}`"))
        elif isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.Not):
            out.append((node, None, "`not` was removed"))
        elif isinstance(node, ast.Constant) and isinstance(node.value, bool):
            out.append((node, None, f"`{node.value}` became `{not node.value}`"))
        elif isinstance(node, ast.Constant) and type(node.value) is int:
            out.append((node, None, f"`{node.value}` became `{node.value + 1}`"))
    return out


def apply(node, op):
    """Change one node in place."""
    if isinstance(node, ast.Compare):
        i = node.ops.index(op)
        node.ops[i] = SWAP_CMP[type(op)]()
    elif isinstance(node, ast.BoolOp):
        node.op = ast.Or() if isinstance(node.op, ast.And) else ast.And()
    elif isinstance(node, ast.BinOp):
        node.op = SWAP_BIN[type(node.op)]()
    elif isinstance(node, ast.UnaryOp):
        node.op = ast.UAdd()  # `+x` keeps the operand and drops `not`
        node.operand = ast.Call(ast.Name("bool", ast.Load()), [node.operand], [])
    elif isinstance(node, ast.Constant) and isinstance(node.value, bool):
        node.value = not node.value
    elif isinstance(node, ast.Constant):
        node.value = node.value + 1


def read_text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


SUITES = [
    ("VM tests", [sys.executable, "vm/tests/run.py", "--no-docs"]),
    ("book tests", [sys.executable, "vm/prpl", "test", "book"]),
    ("conformance", [sys.executable, "conformance/run.py"]),
]


def killed_by(work):
    for name, cmd in SUITES:
        try:
            p = subprocess.run(cmd, cwd=work, capture_output=True, text=True, timeout=90, check=False)
        except subprocess.TimeoutExpired:
            return f"{name} (time limit)"
        if p.returncode != 0:
            return name
    return None


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--sample", type=int, default=40)
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--modules", help="comma-separated module names, for example typecheck")
    ap.add_argument("--out", default="VM-MUTATION.md")
    a = ap.parse_args(argv)
    work = tempfile.mkdtemp(prefix="prpl-mutvm-")

    def skip(folder, names):
        drop = {n for n in names if n.startswith(".coverage") or n == "__pycache__" or n.endswith(".zip")}
        if os.path.abspath(folder) == ROOT:
            drop.add("docs")  # the generated VM book is not needed to run the suites
        return drop

    shutil.copytree(ROOT, work, dirs_exist_ok=True, ignore=skip)
    base = killed_by(work)
    if base:
        print(f"The suites fail before any change ({base}). Fix them first.")
        return 1
    every = []
    for mod in a.modules.split(",") if a.modules else MODULES:
        path = os.path.join("vm", "prplvm", mod + ".py")
        src = read_text(os.path.join(ROOT, path))
        for k, (node, _op, desc) in enumerate(sites(ast.parse(src))):
            every.append((path, k, node.lineno, desc))
    rng = random.Random(a.seed)
    chosen = sorted(rng.sample(every, min(a.sample, len(every))))
    rows, killed = [], 0
    t0 = time.time()
    for path, k, line, desc in chosen:
        target = os.path.join(work, path)
        original = read_text(os.path.join(ROOT, path))
        tree = ast.parse(original)
        node, op, _ = sites(tree)[k]
        apply(node, op)
        with open(target, "w", encoding="utf-8") as f:
            f.write(ast.unparse(tree))
        by = killed_by(work)
        with open(target, "w", encoding="utf-8") as f:
            f.write(original)
        if by:
            killed += 1
        rows.append((path, line, desc, by))
        print(("KILLED  " if by else "SURVIVED") + f" {path}:{line}: {desc}" + (f" (by {by})" if by else ""), flush=True)
    shutil.rmtree(work, ignore_errors=True)
    score = 100.0 * killed / len(rows) if rows else 100.0
    lines = [
        "# VM mutation results",
        "",
        f"Generated by `python3 quality/mutate_vm.py --sample {a.sample} --seed {a.seed}"
        + (f" --modules {a.modules}`." if a.modules else "`."),
        f"The tool found {len(every)} places for a change. It tried a random sample of {len(rows)}.",
        "",
        f"**Score: {killed} of {len(rows)} changes killed ({score:.1f}%).** Time: {time.time() - t0:.0f} s.",
        "",
        "A surviving change is a gap in the tests, or a change that does not alter behavior. Each one needs a look.",
        "",
        "| Result | Place | Change | Killed by |",
        "|---|---|---|---|",
    ]
    for path, line, desc, by in rows:
        lines.append(f"| {'killed' if by else '**survived**'} | `{path}:{line}` | {desc} | {by or '-'} |")
    with open(os.path.join(ROOT, "quality", a.out), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"score: {killed} of {len(rows)} killed ({score:.1f}%)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
