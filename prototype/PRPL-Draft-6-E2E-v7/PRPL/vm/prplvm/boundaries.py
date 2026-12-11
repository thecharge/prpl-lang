"""S-MEM-20: in zero-storage mode, work that can grow MUST run inside a memory boundary.

Work that can grow is a `cap` loop, a call to a generator, or a recursive call, directly or through other functions.
The roots are the top-level statements, `main`, and the tests. Each such work in a root must be inside `mem.limit`.
"""

from .checker import walk
from .errors import CompileError


def calls_in(node):
    """(package alias or None, function name, line) for each call in a node."""
    for n in walk(node):
        if n.kind != "Call":
            continue
        f = n.fn
        if f.kind == "Name":
            yield None, f.name, n.line
        elif f.kind == "Field" and f.value.kind == "Name":
            yield f.value.name, f.name, n.line


def growable(loader):
    """{(package id, function name): reason} for every function whose work can grow."""
    fns = {}
    for pkg in loader.order:
        for item in pkg.all_items():
            if item.kind == "FnDecl" and item.body is not None:
                fns.setdefault((id(pkg), item.name), []).append((pkg, item))
    reason = {}
    for key, decls in fns.items():
        for _pkg, f in decls:
            if f.is_gen:
                reason[key] = "it is a generator"
            elif any(n.kind == "For" and n.cap is not None for n in walk(f.body)):
                reason[key] = "it has a cap loop"
    edges = {}
    for key, decls in fns.items():
        for pkg, f in decls:
            for alias, name, _line in calls_in(f.body):
                target = (id(pkg), name) if alias is None else _resolve(pkg, alias, name)
                if target in fns:
                    edges.setdefault(key, set()).add(target)
    for key in fns:  # recursion: a function that can reach itself
        seen, stack = set(), list(edges.get(key, ()))
        while stack:
            k = stack.pop()
            if k == key:
                reason.setdefault(key, "it calls itself")
                break
            if k not in seen:
                seen.add(k)
                stack.extend(edges.get(k, ()))
    changed = True
    while changed:  # a function that calls growable work can grow too
        changed = False
        for key, targets in edges.items():
            if key not in reason:
                for t in targets:
                    if t in reason:
                        reason[key] = f"it calls {t[1]}, and {reason[t]}"
                        changed = True
                        break
    return reason


def _resolve(pkg, alias, name):
    mod = pkg.imports.get(alias)
    if mod is None or isinstance(mod, tuple) or not hasattr(mod, "pkg"):
        return None
    return (id(mod.pkg), name)


def is_mem_limit(pkg, call):
    f = call.fn
    if f.kind == "Field" and f.value.kind == "Name" and f.name == "limit":
        mod = pkg.imports.get(f.value.name)
        return isinstance(mod, tuple) and mod[1] == "std/mem" or getattr(mod, "name", None) == "mem"
    return False


def check(loader, entry, settings):
    """Return E046 errors for growable work outside a boundary, in zero-storage mode only."""
    if settings is None or settings.spill != "none" or entry is None:
        return []
    grow = growable(loader)
    errors = []

    def visit(node, path, pkg):
        if node is None or not hasattr(node, "kind"):
            return
        if node.kind == "Call" and is_mem_limit(pkg, node):
            return  # everything inside mem.limit is protected
        if node.kind == "For" and node.cap is not None:
            errors.append(err(node.line, "this cap loop", "it can start many tasks", path))
        if node.kind == "Call":
            f = node.fn
            key = None
            if f.kind == "Name":
                key = (id(pkg), f.name)
            elif f.kind == "Field" and f.value.kind == "Name":
                key = _resolve(pkg, f.value.name, f.name)
            if key in grow:
                errors.append(err(node.line, f"the call to {key[1]}", grow[key], path))
        for v in node.__dict__.values():
            if isinstance(v, list):
                for x in v:
                    visit(x, path, pkg)
            elif hasattr(v, "kind"):
                visit(v, path, pkg)

    for path, prog in entry.files:
        for item in prog.items:
            if item.kind in ("TypeDecl", "EnumDecl", "Use", "Prove"):
                continue
            if item.kind == "FnDecl":
                if item.name == "main" and item.body is not None:
                    visit(item.body, path, entry)
                continue
            visit(item.body if item.kind == "Test" else item, path, entry)
    return errors


def err(line, what, why, path):
    return CompileError(
        "E046",
        line,
        f"{what} can grow memory outside a memory boundary",
        f"In zero-storage mode, {why}, so it may run out.",
        "Run it inside mem.limit(bytes, () => ...) and handle MemoryError.",
        file=path,
    )
