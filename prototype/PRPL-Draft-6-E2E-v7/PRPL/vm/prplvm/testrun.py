"""Shared test runner for `prpl test`, `prpl doc`, and `prpl mutate` (S-TST-1 to S-TST-12, S-KB-3).

A test with `for c in cases` runs once per case. Each case is its own test: its own name, result, and output.
"""

import io
import os

from .errors import CompileError, Fault
from .checker import walk, call_path
from .testing import TestCtx, SnapshotStore, tier_of


def entry_tests(loader):
    """Every test block in the entry package, in file order, as (path, node)."""
    return [(path, item) for pkg in loader.order if pkg.is_entry for path, prog in pkg.files for item in prog.items if item.kind == "Test"]


def fresh_interp(loader, opts, backend, out, cov=None, deleted=None, step_limit=None):
    from .cli import make_interp, bind_imports

    interp = make_interp(opts, out=out)
    interp.memory = backend
    interp.cov, interp.deleted, interp.step_limit = cov, deleted, step_limit
    bind_imports(interp, loader)
    interp.test_mode = True
    for pkg in loader.order:
        pkg.reset()
        interp.load_package(pkg, run_top=False)
    return interp


def case_names(loader, entry, opts, t):
    """The names of the cases of one test. A plain test has one case: its own name (S-TST-7)."""
    if t.cases is None:
        return [t.name]
    from .interp import Scope

    interp = fresh_interp(loader, opts, "tree", io.StringIO())
    items = interp.to_list(interp.eval(t.cases, entry.globals), t.line)
    names = []
    for v in items:
        sc = Scope(entry.globals)
        interp.bind(t.pat, v, sc, False, interp.task.id, t.line)
        names.append(interp.eval(t.name_expr, sc))
    dup = sorted({n for n in names if names.count(n) > 1})
    if dup:
        raise CompileError(
            "E042",
            t.line,
            f'two cases of the test "{t.name}" are named "{dup[0]}"',
            "Each case is reported by its name, so names must differ.",
            "Put a field that differs into the name.",
        )
    return names


def expand(loader, entry, opts, tier=None):
    """Every case to run: (path, node, index, name). A failure to build the cases is a failing case."""
    out = []
    for path, t in entry_tests(loader):
        if tier is not None and tier_of(t) != tier:
            continue
        try:
            names = case_names(loader, entry, opts, t)
        except (Fault, CompileError) as e:
            out.append((path, t, -1, f"{t.name} (cases)", e))
            continue
        out += [(path, t, i, n, None) for i, n in enumerate(names)]
    return out


def run_one(loader, entry, path, t, backend, opts, cov=None, deleted=None, step_limit=None, index=0, name=None, store=None):
    """Run one case in one backend. Returns (status, detail, output, runs, steps, ctx)."""
    from .stdlib import AssumeFailed
    from .interp import Scope

    buf = io.StringIO()
    name = name or t.name
    store = store or SnapshotStore(path)
    ctx = TestCtx(t, name, path, entry.root, opts, store, getattr(opts, "level", None) or entry.level)
    try:
        interp = fresh_interp(loader, opts, backend, buf, cov, deleted, step_limit)
    except (Fault, CompileError) as e:
        return "fail", e.render(), buf.getvalue(), 1, 0, ctx
    interp.test_ctx = ctx
    uses_any = any(n.kind == "Call" and call_path(n) == ("any",) for n in walk(t.body))
    runs = 100 if uses_any else 1  # S-TST-2
    status, detail = "pass", ""
    try:
        for _ in range(runs):
            scope = Scope(entry.globals)
            if t.cases is not None:
                items = interp.to_list(interp.eval(t.cases, entry.globals), t.line)
                interp.bind(t.pat, items[index], scope, False, interp.task.id, t.line)
            try:
                interp.exec_block(t.body, scope)
            except AssumeFailed:
                continue
    except Fault as f:
        status, detail = "fail", f.render()
    except CompileError as e:
        status, detail = "fail", e.render() + "\nCHECKER MISSED THIS: found while running."
    except RecursionError:
        status, detail = "fail", "F006: the call depth limit was reached"
    except Exception as e:  # MemoryFull outside a boundary (S-MEM-21)
        if type(e).__name__ != "MemoryFull":
            raise
        status, detail = "fail", f"F008: memory ran out outside every memory boundary: {e}"
    finally:
        ctx.cleanup()
    return status, detail, buf.getvalue(), runs, interp.steps, ctx


def run_tests(loader, entry, opts, backends=("tree", "slab"), cov=None):
    """Run every case in each backend (S-TST-3). Outputs must match too. Snapshots are written once, after both pass."""
    results, stores = [], {}
    for path, t, index, name, build_error in expand(loader, entry, opts, getattr(opts, "tier", None)):
        rec = {
            "file": os.path.basename(path),
            "path": path,
            "name": name,
            "test": t.name,
            "line": t.line,
            "tier": tier_of(t),
            "status": "pass",
            "detail": "",
            "runs": 1,
            "output": None,
            "node": t,
            "index": index,
            "notes": [],
        }
        if build_error is not None:
            rec.update(status="fail", detail=build_error.render(), output="")
            results.append(rec)
            continue
        store = stores.setdefault(path, SnapshotStore(path))
        writes = {}
        for backend in backends:
            status, detail, out, runs, _, ctx = run_one(loader, entry, path, t, backend, opts, cov=cov, index=index, name=name, store=store)
            rec["runs"] = runs
            if status != "pass" and rec["status"] == "pass":
                rec["status"], rec["detail"] = status, detail
            if rec["output"] is None:
                rec["output"] = out
                writes, rec["notes"] = ctx.writes, ctx.notes
            elif rec["status"] == "pass" and out != rec["output"]:
                rec["status"], rec["detail"] = "fail", "S-TST-3: the output differs between memory backends"
        if rec["status"] == "pass" and writes:
            store.entries.update(writes)
            store.dirty = True
        results.append(rec)
    for store in stores.values():
        complete = getattr(opts, "tier", None) is None
        stale = [k for k in store.entries if k not in store.used] if complete and getattr(opts, "update", False) else []
        for k in stale:
            del store.entries[k]
        if getattr(store, "dirty", False) or stale:
            store.save(store.entries)
    return results
