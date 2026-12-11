"""Coverage (S-TST-5), mutation testing (S-TST-6), and tree shaking (S-TOOL-6)."""

import os

from .checker import walk
from .testrun import expand, run_one
from .fsutil import read_text
import re


def code_files(loader):
    """(path, program) for each non-test file of the entry package."""
    return [(path, prog) for pkg in loader.order if pkg.is_entry for path, prog in pkg.files if not path.endswith("_test.prpl")]


def statements(prog):
    """Every statement inside a function body of one file."""
    out = []
    for item in prog.items:
        if item.kind != "FnDecl" or item.body is None:
            continue
        for n in walk(item.body):
            if n.kind == "Block":
                out.extend(n.stmts)
    return out


def coverage_report(loader, cov, child=frozenset()):
    """Returns (ran, total, {file: [lines that never ran]}). `child` holds (file, line) from programs run by e2e tests."""
    ran = total = 0
    missed = {}
    for path, prog in code_files(loader):
        for s in statements(prog):
            total += 1
            if id(s) in cov or (os.path.basename(path), s.line) in child:
                ran += 1
            else:
                missed.setdefault(os.path.basename(path), set()).add(s.line)
    return ran, total, {f: sorted(v) for f, v in missed.items()}


# ---- mutation testing (S-TST-6)
SWAP = {"<": "<=", "<=": "<", ">": ">=", ">=": ">", "==": "!=", "!=": "==", "+": "-", "-": "+", "*": "+", "/": "*", "&&": "||", "||": "&&"}


def exclusions(loader, entry):
    """Places that mutation tests skip, each with a reason (S-TST-13).

    Three ways: `@mutate_skip("reason")` on a function, a `// mutate: skip "reason"` comment on the line
    (or alone on the line before), and `[[mutation.exclude]]` entries in pkg.toml with file, line, and reason.
    Returns ({(file, line): reason}, {id(fn): reason}, problems).
    """
    by_line, by_fn, problems = {}, {}, []
    for path, prog in code_files(loader):
        name = os.path.basename(path)
        lines = read_text(path).splitlines()
        for n, text in enumerate(lines, 1):
            m = re.search(r'//\s*mutate:\s*skip\b\s*(?:"([^"]*)")?', text)
            if not m:
                continue
            reason = (m.group(1) or "").strip()
            target = n if text.split("//")[0].strip() else n + 1
            if not reason:
                problems.append(f'{name}:{n}: a mutate skip needs a reason, like // mutate: skip "same result when equal"')
            by_line[(name, target)] = reason
        for item in prog.items:
            for d in getattr(item, "decorators", None) or []:
                if d.name == "mutate_skip":
                    reason = "".join(p for p in d.args[0].parts if isinstance(p, str)).strip() if d.args and d.args[0].kind == "Str" else ""
                    if not reason:
                        problems.append(f"{name}:{d.line}: @mutate_skip needs a reason")
                    by_fn[id(item)] = reason
    for ex in (entry.config.get("mutation", {}) or {}).get("exclude", []):
        reason = str(ex.get("reason", "")).strip()
        if not reason:
            problems.append(f"pkg.toml: the exclusion of {ex.get('file')}:{ex.get('line')} needs a reason")
        by_line[(ex.get("file"), int(ex.get("line", 0)))] = reason
    return by_line, by_fn, problems


def mutants(loader):
    """Yield (file, line, description, apply, undo, fn) for each mutant of the code under test."""
    for path, prog in code_files(loader):
        name = os.path.basename(path)
        for item in prog.items:
            if item.kind != "FnDecl" or item.body is None:
                continue
            for n in walk(item.body):
                if n.kind == "Bin" and n.op in SWAP:
                    yield name, n.line, f"`{n.op}` became `{SWAP[n.op]}`", *swap_op(n), item
                elif n.kind == "Bool":
                    yield name, n.line, f"`{str(n.value).lower()}` became `{str(not n.value).lower()}`", *flip_bool(n), item
                elif n.kind == "Num" and n.unit is None and type(n.value) is int:
                    yield name, n.line, f"`{n.value}` became `{n.value + 1}`", *bump(n), item
                elif n.kind == "Block":
                    for st in n.stmts:
                        if st.kind in ("Assign", "ExprStmt"):
                            yield name, st.line, "the statement was removed", ("delete", st), None, item


def swap_op(n):
    old = n.op

    def apply():
        n.op = SWAP[old]

    def undo():
        n.op = old

    return apply, undo


def flip_bool(n):
    old = n.value

    def apply():
        n.value = not old

    def undo():
        n.value = old

    return apply, undo


def bump(n):
    old = n.value

    def apply():
        n.value = old + 1

    def undo():
        n.value = old

    return apply, undo


def mutation_run(loader, entry, opts):
    """Run every test case against every mutant. Returns (killed, survivors, total, excluded)."""
    cases = [c for c in expand(loader, entry, opts) if c[4] is None]
    base_steps = 0
    for path, t, index, name, _ in cases:
        status, detail, _, _, steps, _ = run_one(loader, entry, path, t, "tree", opts, step_limit=10**9, index=index, name=name)
        if status != "pass":
            raise RuntimeError(f'the test "{name}" fails before any mutation: {detail}')
        base_steps = max(base_steps, steps)
    limit = base_steps * 10 + 10000
    by_line, by_fn, problems = exclusions(loader, entry)
    if problems:
        raise ValueError("; ".join(problems))
    killed, survivors, total, excluded = 0, [], 0, []
    for k, (file, line, desc, apply, undo, fn) in enumerate(mutants(loader)):
        reason = by_fn.get(id(fn)) if id(fn) in by_fn else by_line.get((file, line))
        if reason is not None:
            excluded.append({"file": file, "line": line, "change": desc, "reason": reason})
            continue
        total += 1
        deleted = None
        if isinstance(apply, tuple):
            deleted = {id(apply[1])}
        else:
            apply()
        opts.active_mutant = k  # testing.run gives it to child programs (PRPL_MUTANT), so e2e tests can kill it
        try:
            dead = False
            for path, t, index, name, _ in cases:
                status = run_one(loader, entry, path, t, "tree", opts, deleted=deleted, step_limit=limit, index=index, name=name)[0]
                if status != "pass":
                    dead = True
                    break
        finally:
            opts.active_mutant = None
            if undo:
                undo()
        if dead:
            killed += 1
        else:
            survivors.append({"file": file, "line": line, "change": desc})
    return killed, survivors, total, excluded


def apply_mutant(loader, interp, k):
    """Apply mutant number k in a child program started by testing.run during `prpl mutate`."""
    for i, (_file, _line, _desc, apply, _undo, _fn) in enumerate(mutants(loader)):
        if i == k:
            if isinstance(apply, tuple):
                interp.deleted, interp.step_limit = {id(apply[1])}, 10**8
            else:
                apply()
            return


# ---- tree shaking (S-TOOL-6)
DECL_KINDS = ("FnDecl", "TypeDecl", "EnumDecl")


def shake(loader, entry, with_tests=True):
    """Returns {package: {"kept": [(name, line)], "removed": [(name, line)]}}."""
    decls = {}
    for pkg in loader.order:
        for item in pkg.all_items():
            if item.kind in DECL_KINDS:
                decls.setdefault((id(pkg), item.name), []).append(item)
    reached, work = set(), []

    def reach(pkg, name):
        key = (id(pkg), name)
        if key in decls and key not in reached:
            reached.add(key)
            for d in decls[key]:
                work.append((pkg, d))

    roots = []
    for item in entry.all_items():
        if item.kind in ("Use", "TypeDecl", "EnumDecl"):
            continue
        if item.kind == "FnDecl":
            if item.name == "main" or (entry.entry_file is None and item.export):
                roots.append(item)
            continue
        if item.kind == "Test" and not with_tests:
            continue
        roots.append(item)
    for r in roots:
        if r.kind == "FnDecl":
            reach(entry, r.name)
        else:
            work.append((entry, r))
    while work:
        pkg, node = work.pop()
        for n in walk(node):
            for d in getattr(n, "decorators", None) or []:
                reach(pkg, d.name)
            if n.kind == "Field" and getattr(n.value, "kind", None) == "Name":
                mod = pkg.imports.get(n.value.name)
                if mod is not None and hasattr(mod, "all_items"):
                    reach(mod, n.name)
            for attr in ("name", "type", "enum"):
                v = getattr(n, attr, None)
                if isinstance(v, str):
                    reach(pkg, v)
    report = {}
    for pkg in loader.order:
        kept, removed = [], []
        for item in pkg.all_items():
            if item.kind in DECL_KINDS:
                (kept if (id(pkg), item.name) in reached else removed).append((item.name, item.line))
        report[pkg.identity] = {"kept": kept, "removed": removed}
    return report
