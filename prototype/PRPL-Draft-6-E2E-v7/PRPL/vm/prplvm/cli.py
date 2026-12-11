"""The `prpl` command (S-TOOL-1)."""

from .fsutil import read_text, write_text
import argparse
import io
import json
import os
import re
import sys

from .errors import CompileError, Fault, ExitSignal, ReturnSignal
from .packages import Loader, write_lock
from .checker import Checker, fn_metrics, walk, call_path, TAINT_SOURCES, SINKS
from .interp import Interp, MemoryFull

EXIT_OK, EXIT_EXIT, EXIT_FAULT, EXIT_COMPILE, EXIT_CHECKER_MISSED = 0, 1, 2, 3, 4


def load(path, level=None, test_mode=False):
    loader = Loader(test_mode=test_mode, level=level)
    entry = loader.load_entry(path)
    return loader, entry


def compile_all(path, level=None, test_mode=False):
    """Parse, link, and check. Returns (loader, entry, errors, warnings)."""
    if not os.path.exists(path):
        return (
            None,
            None,
            [CompileError("E002", 1, f"{path} does not exist", "There is no file or folder with this name.", "Check the path.")],
            [],
        )
    try:
        loader, entry = load(path, level, test_mode)
    except CompileError as e:
        return None, None, [e], []
    errors, warnings = Checker(loader.order, level).run()
    from .typecheck import TypeChecker  # S-CNF-5: types are checked before anything runs

    tc = TypeChecker(loader.order, level)
    for e in tc.run():
        if not any(x.code == e.code and x.line == e.line and x.file == e.file for x in errors):
            errors.append(e)
    warnings.extend(w for w in tc.warnings if not any(x.code == w.code and x.line == w.line and x.file == w.file for x in warnings))
    loader.types_at = tc.types_at
    from . import settings as settings_mod

    try:
        loader.settings = settings_mod.load(entry.root if entry is not None else os.path.dirname(os.path.abspath(path)))
    except CompileError as e:
        errors.append(e)
        loader.settings = settings_mod.Settings()
    from .boundaries import check as check_boundaries

    errors.extend(check_boundaries(loader, entry, loader.settings))  # S-MEM-20
    for w in settings_mod.hint_warnings(loader.settings, loader):
        warnings.append(CompileError("W002", 1, w[6:], "Libraries may only hint. The application decides.", "Set it in cluster.toml."))
    return loader, entry, errors, warnings


def make_interp(args, out=None, settings=None):
    memory = getattr(args, "memory", None) or (settings.backend if settings is not None and settings.backend else "auto")
    interp = Interp(
        out or sys.stdout,
        sys.stderr,
        level=getattr(args, "level", None) or 1,
        memory=memory,
        seed=getattr(args, "seed", 0),
        trace=getattr(args, "trace", False),
        fail_stage=getattr(args, "fail_stage", None),
    )
    if settings is not None:  # S-SET-2 to S-SET-7
        from .settings import Telemetry

        interp.settings = settings
        interp.sched_mode, interp.cores = settings.sched_mode, settings.cores
        if settings.spill == "none":  # S-MEM-17: zero-storage mode enforces the budget
            interp.program.budget = settings.budget
        interp.telemetry = Telemetry(settings)
    return interp


def bind_imports(interp, loader):

    for pkg in loader.order:
        for name, mod in list(pkg.imports.items()):
            if isinstance(mod, tuple) and mod[0] == "std":
                pkg.imports[name] = interp.std[mod[1]]


def report(errors, file=sys.stderr):
    for e in errors:
        where = f"{os.path.basename(e.file)}: " if e.file else ""
        print(where + e.render(), file=file)


def cmd_run(args):
    loader, entry, errors, warnings = compile_all(args.file, args.level)
    if errors:
        report(errors)
        return EXIT_COMPILE
    report(warnings)
    interp = make_interp(args, settings=loader.settings)
    bind_imports(interp, loader)
    if os.environ.get("PRPL_MUTANT"):  # S-TST-6: a child program of an e2e test during `prpl mutate`
        from .quality import apply_mutant

        apply_mutant(loader, interp, int(os.environ["PRPL_MUTANT"]))
    cov_file = os.environ.get("PRPL_COVERAGE")  # S-TST-5: a child program of an e2e test during `prpl test --coverage`
    if cov_file:
        interp.cov = set()
    try:
        return run_program(interp, loader, entry, args)
    finally:
        if cov_file:
            from .quality import code_files, statements

            with open(cov_file, "a", encoding="utf-8") as f:
                for path, prog in code_files(loader):
                    for s in statements(prog):
                        if id(s) in interp.cov:
                            f.write(f"{os.path.basename(path)}\t{s.line}\n")


def run_program(interp, loader, entry, args):
    try:
        for pkg in loader.order:
            interp.load_package(pkg, run_top=pkg is entry)
        interp.run_entry(entry)
        main = entry.globals.vars.get("main")
        if main is not None and entry.files:
            interp.call_value(main.value, [list(getattr(args, "args", []) or [])], 1)
    except ExitSignal as e:
        if e.message is not None:
            print(e.message, file=sys.stderr)
        finish(interp, args)
        return e.code
    except Fault as f:
        sys.stdout.flush()
        print(f.render(), file=sys.stderr)
        finish(interp, args)
        return EXIT_FAULT
    except CompileError as e:  # S-CNF-5: the checker passed, so this is a checker bug
        e.file = e.file or entry.entry_file
        report([e])
        print("CHECKER MISSED THIS: the error was found while running, not by the checker. This is a VM bug.", file=sys.stderr)
        return EXIT_CHECKER_MISSED
    except ReturnSignal:
        pass
    except MemoryFull as m:  # S-MEM-21: no boundary was there to turn it into a value
        sys.stdout.flush()
        print(f"F008: memory ran out outside every memory boundary: {m.needed} more bytes, limit {m.limit}", file=sys.stderr)
        finish(interp, args)
        return EXIT_FAULT
    finish(interp, args)
    return EXIT_OK


def finish(interp, args):
    tel = getattr(interp, "telemetry", None)
    if tel is not None and tel.mode != "off":
        tel.span("program", 0.0, interp.main.clock, None, tasks=interp.stats["tasks"])
        tel.close()
    if getattr(args, "trace", False):
        for line in interp.trace:
            print("trace: " + line, file=sys.stderr)


def cmd_test(args):
    from .testrun import run_tests

    loader, entry, errors, warnings = compile_all(args.file, args.level, test_mode=True)
    if errors:
        report(errors)
        return EXIT_COMPILE
    cov = set() if args.coverage else None
    args.cov_file = None
    if cov is not None:
        import tempfile

        fd, args.cov_file = tempfile.mkstemp(prefix="prpl-cov-", suffix=".txt")
        os.close(fd)
    results = run_tests(loader, entry, args, cov=cov)
    failed = sum(1 for r in results if r["status"] != "pass")
    code = 0 if failed == 0 else 1
    if args.json:
        keys = ("file", "name", "test", "tier", "status", "detail", "runs", "output", "notes")
        print(json.dumps([{k: r[k] for k in keys} for r in results], indent=2))
    else:
        for r in results:
            sys.stdout.write(r["output"] or "")
        for r in results:
            mark = "PASS" if r["status"] == "pass" else "FAIL"
            tier = f" [{r['tier']}]" if r["tier"] != "unit" else ""
            runs = f" ({r['runs']} runs)" if r["runs"] > 1 else ""
            print(f"{mark} {r['name']}{tier}{runs}" + (f"\n     {r['detail']}" if r["detail"] else ""))
            for n in r["notes"]:
                print(f"     {n}")
        print(f"{len(results) - failed} passed, {failed} failed, in both memory backends")
        tiers = {t: sum(1 for r in results if r["tier"] == t) for t in ("unit", "integration", "e2e")}
        print("tiers: " + ", ".join(f"{t} {n}" for t, n in tiers.items()))
    if cov is not None:  # S-TST-5
        from .quality import coverage_report

        child = set()
        with open(args.cov_file, encoding="utf-8") as f:
            for row in f.read().splitlines():
                name, line = row.split("\t")
                child.add((name, int(line)))
        os.remove(args.cov_file)
        ran, total, missed = coverage_report(loader, cov, child)
        pct = 100.0 if total == 0 else 100.0 * ran / total
        print(f"coverage: {ran} of {total} statements ran ({pct:.1f}%)")
        for f, lines in missed.items():
            print(f"  {f}: lines {', '.join(map(str, lines))} never ran")
        need = entry.compliance().get("min_coverage", 0)
        if pct < need:
            print(f"E040: coverage is {pct:.1f}%, but min_coverage is {need}")
            code = 1
    return code


def cmd_doc(args):
    """S-KB-1 to S-KB-10."""
    from . import docgen
    from .testrun import run_tests

    loader, entry, errors, warnings = compile_all(args.file, args.level, test_mode=True)
    if errors:
        report(errors)
        return EXIT_COMPILE
    try:
        kb, pages = docgen.collect(loader)
    except CompileError as e:
        report([e])
        return EXIT_COMPILE
    all_results = run_tests(loader, entry, args)
    results = {}
    for r in all_results:  # a test with cases has one result per case (S-TST-7)
        results.setdefault(id(r["node"]), []).append(r)
    bad = [r for r in all_results if r["status"] != "pass"]
    if bad:  # S-KB-3
        for r in bad:
            print(f"FAIL {r['name']}\n     {r['detail']}")
        print(f"No pages were written. {docgen.plural(len(bad), 'test')} failed.")
        return 1
    for pg in pages:
        rs = results[id(pg["node"])]
        if pg["node"].cases is None:
            pg["output"] = rs[0]["output"]
        else:
            pg["cases"] = [r["name"] for r in rs]
            pg["output"] = "".join(f"── {r['name']}\n{r['output']}" for r in rs)
        pg["fingerprint"] = docgen.fingerprint(pg)
    files = docgen.render(kb, pages)
    out = os.path.join(entry.root, args.out)
    old = {}
    if os.path.isdir(out):
        for d, _, names in os.walk(out):
            for n in names:
                if n.endswith((".md", ".json")):
                    full = os.path.join(d, n)
                    old[os.path.relpath(full, out)] = read_text(full)
    if args.check:  # S-KB-7
        drift = sorted(set(k for k in files if old.get(k) != files[k]) | (set(old) - set(files)))
        for k in drift:
            print(f"out of date: {k}")
        print("The docs match the tests." if not drift else f"{len(drift)} file(s) are out of date. Run prpl doc.")
        return 1 if drift else 0
    for k in set(old) - set(files):
        os.remove(os.path.join(out, k))
    for k, text in files.items():
        full = os.path.join(out, k)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(text)
    print(f"Wrote {docgen.plural(len(pages), 'page')} from {docgen.plural(len(all_results), 'passing test')} to {args.out}/.")
    return 0


def cmd_mutate(args):
    """S-TST-6."""
    from .quality import mutation_run

    loader, entry, errors, warnings = compile_all(args.file, args.level, test_mode=True)
    if errors:
        report(errors)
        return EXIT_COMPILE
    try:
        killed, survivors, total, excluded = mutation_run(loader, entry, args)
    except RuntimeError as e:
        print(f"E041: {e}. Fix the tests first.")
        return 1
    except ValueError as e:
        print(f"E044: {e}")
        return 1
    score = 100.0 if total == 0 else 100.0 * killed / total
    for s in survivors:
        print(f"SURVIVED {s['file']}:{s['line']}: {s['change']}, and every test still passed")
    for x in excluded:
        print(f"EXCLUDED {x['file']}:{x['line']}: {x['change']} ({x['reason']})")
    tail = f", {len(excluded)} excluded with a reason" if excluded else ""
    print(f"mutation score: {killed} of {total} mutants killed ({score:.1f}%){tail}")
    need = args.min if args.min is not None else entry.compliance().get("min_mutation_score", 0)
    if score < need:
        print(f"E041: the mutation score is {score:.1f}%, but the minimum is {need}")
        return 1
    return 0


def cmd_lsp(args):
    """The language server (backlog B-TOOL-1)."""
    from .lsp import Server

    Server(sys.stdin.buffer, sys.stdout.buffer).serve()
    return 0


def cmd_shake(args):
    """S-TOOL-6."""
    from .quality import shake

    loader, entry, errors, warnings = compile_all(args.file, args.level, test_mode=not args.no_tests)
    if errors:
        report(errors)
        return EXIT_COMPILE
    rep = shake(loader, entry, with_tests=not args.no_tests)
    if args.json:
        print(json.dumps(rep, indent=2))
        return 0
    removed = 0
    for pkg, r in rep.items():
        for name, line in r["removed"]:
            removed += 1
            print(f"removed {pkg}.{name} (line {line}): nothing reaches it")
    kept = sum(len(r["kept"]) for r in rep.values())
    print(f"kept {kept} declarations, removed {removed}")
    return 0


def cmd_check(args):
    loader, entry, errors, warnings = compile_all(args.file, args.level)
    for e in errors:
        e.file = e.file or args.file
    if args.json:
        print(json.dumps([e.to_dict() for e in errors + warnings], indent=2))
    else:
        report(errors + warnings, sys.stdout)
        if not errors:
            print("No errors.")
    return EXIT_COMPILE if errors else 0


def cmd_fix(args):
    loader, entry, errors, warnings = compile_all(args.file, args.level)
    changed = 0
    by_file = {}
    for e in errors:
        if e.patch:
            by_file.setdefault(e.file or args.file, []).extend(e.patch)
    for path, patches in by_file.items():
        lines = read_text(path).split("\n")
        for p in patches:
            i = p["line"] - 1
            if p["replace"] in lines[i]:
                lines[i] = lines[i].replace(p["replace"], p["with"], 1)
                changed += 1
        write_text(path, "\n".join(lines))
    print(f"Applied {changed} patch(es).")
    return 0


def cmd_ast(args):
    loader, entry, errors, warnings = compile_all(args.file, args.level)
    if loader is None:
        report(errors)
        return EXIT_COMPILE
    checker = Checker(loader.order)
    checker.run()
    out = []
    for pkg in loader.order:
        waits = checker.find_waiting(pkg)
        for path, prog in pkg.files:
            for item in prog.items:
                if item.kind != "FnDecl" or item.body is None:
                    continue
                meta = fn_metrics(item)
                meta["waits"] = item.name in waits
                meta["errors"] = sorted({n.name for n in walk(item.err)} if item.err else set()) if item.err else []
                if item.err:
                    meta["errors"] = [n.name for n in walk(item.err) if n.kind == "TName"]
                sources, sinks = [], []
                for n in walk(item.body):
                    if n.kind == "Call":
                        cp = call_path(n)
                        if cp in TAINT_SOURCES:
                            sources.append({"line": n.line, "call": ".".join(cp)})
                        if cp in SINKS:
                            sinks.append({"line": n.line, "call": ".".join(cp)})
                meta["taint"] = {"sources": sources, "sinks": sinks}
                out.append(
                    {
                        "kind": "fn",
                        "package": pkg.name,
                        "name": item.name,
                        "span": {"file": os.path.basename(path), "line": item.line, "end_line": item.end_line},
                        "params": [getattr(p.pat, "name", "pattern") for p in item.params],
                        "decorators": [d.name for d in item.decorators],
                        "meta": meta,
                    }
                )
    print(json.dumps(out, indent=2))
    return 0


def cmd_fmt(args):
    here = os.path.dirname(os.path.abspath(__file__))
    sys.path.insert(0, os.path.normpath(os.path.join(here, "..", "..")))
    import prpl_conformance as pc

    rules = pc.load_grammar(os.path.join(os.path.dirname(pc.__file__), "prpl.gbnf"))
    text = read_text(args.file)
    ok, far = pc.parses(rules, text)
    if ok:
        print("canonical")
        return 0
    line, col, src = pc.where(text, far)
    print(
        f"not canonical at line {line}, column {col}:\n    {src}\n    {' ' * (col - 1)}^\n"
        "Fix: run prpl fmt (spacing, one statement per line, else on the same line)."
    )
    return 1


SECRET_RE = re.compile(r"(AKIA[0-9A-Z]{16}|sk-[A-Za-z0-9]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----|ghp_[A-Za-z0-9]{30,})")
WEAK_RE = re.compile(r"\b(md5|sha1|des|rc4|ecb)\b", re.I)


def cmd_sec(args):
    loader, entry, errors, warnings = compile_all(args.file, args.level)
    findings = [e for e in errors + warnings if e.code in ("E016", "W016")]
    if loader:
        for pkg in loader.order:
            for path, prog in pkg.files:
                src = read_text(path)
                for i, line in enumerate(src.splitlines(), 1):
                    if SECRET_RE.search(line):
                        findings.append(
                            CompileError(
                                "E035",
                                i,
                                "a secret is in the code",
                                "Keys in code leak through version control.",
                                "Move it to an environment variable.",
                                file=path,
                            )
                        )
                    if WEAK_RE.search(line) and not line.strip().startswith("//"):
                        findings.append(
                            CompileError(
                                "E036",
                                i,
                                "weak crypto is used",
                                "MD5, SHA-1, DES, RC4, and ECB are broken.",
                                "Use SHA-256 or AES-GCM.",
                                file=path,
                            )
                        )
                for item in prog.items:
                    for d in getattr(item, "decorators", []) or []:
                        if d.name in ("allow_mutation", "allow_unsafe", "ignore_metric"):
                            from .checker import arg_text

                            print(f"escape hatch: @{d.name} at {os.path.basename(path)} line {d.line}: {arg_text(d)}")
    report(findings, sys.stdout)
    print(f"{len(findings)} security finding(s).")
    return 1 if any(f.code.startswith("E") for f in findings) else 0


def cmd_profile(args):
    loader, entry, errors, warnings = compile_all(args.file, args.level)
    if errors:
        report(errors)
        return EXIT_COMPILE
    report(warnings)
    interp = make_interp(args, out=io.StringIO() if args.quiet else None, settings=loader.settings)
    bind_imports(interp, loader)
    code = run_program(interp, loader, entry, args)
    st = interp.stats
    s = loader.settings
    print("profile:")
    print(f"  simulated time: {interp.main.clock:.1f} ms")
    print(f"  tasks: {st['tasks']}, cap loops: {st['cap_loops']}")
    print(f"  region peak: tree backend {st['peak']} bytes, slab backend {st['peak_slab']} bytes")
    print(
        f"  settings: {'cluster.toml' if s.path else 'defaults (no cluster.toml)'}; memory {interp.memory}, spill {s.spill}, "
        f"scheduler {s.sched_mode}, cores {s.cores or 'auto'}, telemetry {s.tele_mode}"
    )
    from .settings import backend_of

    for pkg_name, p in sorted(st["packages"].items()):
        print(f"  package {pkg_name}: backend {backend_of(s, pkg_name)}, {p['bytes']} bytes allocated")
    if s.budget is not None:
        peak = st["peak_slab"] if interp.memory == "slab" else st["peak"]
        verdict = "within" if peak <= s.budget else "ABOVE"
        print(f"  budget: {s.budget} bytes; peak {peak} bytes is {verdict} the budget")
    tel = getattr(interp, "telemetry", None)
    if tel is not None and tel.mode != "off":
        where = os.path.relpath(s.tele_file) if tel.mode == "file" else s.tele_endpoint
        print(f"  telemetry: {tel.sent} spans to {where}, {tel.dropped} dropped")
    for name, f in sorted(st["functions"].items(), key=lambda kv: -kv[1]["ms"]):
        print(f"  fn {name}: {f['calls']} calls, {f['ms']:.1f} ms, {f['bytes']} bytes")
    return code


def cmd_prove(args):
    from .prove import prove_file

    loader, entry, errors, warnings = compile_all(args.file, args.level)
    if errors:
        report(errors)
        return EXIT_COMPILE
    return prove_file(loader, entry, args)


def cmd_lock(args):
    loader, entry, errors, warnings = compile_all(args.file, args.level)
    if errors:
        report(errors)
        return EXIT_COMPILE
    root = loader.workspace[0] if loader.workspace else entry.root
    write_lock(loader, root)
    print(f"wrote {os.path.join(root, 'prpl.lock')}")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(prog="prpl")
    sub = ap.add_subparsers(dest="cmd", required=True)

    def add(name, fn, **extra):
        p = sub.add_parser(name)
        p.add_argument("file")
        p.add_argument("--level", type=int, default=None)
        p.set_defaults(fn=fn)
        for k, v in extra.items():
            p.add_argument(k, **v)
        return p

    add(
        "run",
        cmd_run,
        **{
            "--memory": {"default": None, "choices": ["auto", "tree", "slab"]},
            "--trace": {"action": "store_true"},
            "--seed": {"type": int, "default": 0},
            "--fail-stage": {"default": None},
            "args": {"nargs": "*"},
        },
    )
    add(
        "test",
        cmd_test,
        **{
            "--json": {"action": "store_true"},
            "--seed": {"type": int, "default": 0},
            "--coverage": {"action": "store_true"},
            "--tier": {"choices": ["unit", "integration", "e2e"]},
            "--update": {"action": "store_true"},
            "--ci": {"action": "store_true"},
        },
    )
    add("doc", cmd_doc, **{"--out": {"default": "docs"}, "--check": {"action": "store_true"}, "--seed": {"type": int, "default": 0}})
    add("mutate", cmd_mutate, **{"--min": {"type": float, "default": None}, "--seed": {"type": int, "default": 0}})
    add("shake", cmd_shake, **{"--json": {"action": "store_true"}, "--no-tests": {"action": "store_true"}})
    add("check", cmd_check, **{"--json": {"action": "store_true"}})
    add("fix", cmd_fix)
    add("ast", cmd_ast, **{"--json": {"action": "store_true"}})
    add("fmt", cmd_fmt, **{"--check": {"action": "store_true"}})
    add("sec", cmd_sec)
    add(
        "profile",
        cmd_profile,
        **{
            "--quiet": {"action": "store_true"},
            "--memory": {"default": None, "choices": ["auto", "tree", "slab"]},
            "--seed": {"type": int, "default": 0},
        },
    )
    add("prove", cmd_prove, **{"--bound": {"type": int, "default": 8}})
    add("lock", cmd_lock)
    lsp = sub.add_parser("lsp", help="run the language server on stdio")
    lsp.set_defaults(fn=cmd_lsp)
    args = ap.parse_args(argv)
    sys.setrecursionlimit(20000)
    return args.fn(args)
