"""Static checks that run before any code (S-VAL-3, S-CON-4, S-CTL-6, S-CTL-9, S-CON-8, S-DEC-7,
S-L3-5, S-LVL-3, S-PKG-4, S-CMP-2 to S-CMP-5, S-SEC-1 to S-SEC-4, S-SYN-7)."""

from .errors import CompileError

LEVEL_DEFAULTS = {
    1: {"max_fn_lines": None, "max_complexity": None, "max_nesting": None, "mutation": "off", "taint": "warn", "max_escape_hatches": None},
    2: {"max_fn_lines": 60, "max_complexity": 12, "max_nesting": 4, "mutation": "warn", "taint": "error", "max_escape_hatches": 10},
    3: {"max_fn_lines": 50, "max_complexity": 10, "max_nesting": 3, "mutation": "error", "taint": "error", "max_escape_hatches": 3},
}
HATCHES = {"allow_mutation", "allow_unsafe", "ignore_metric"}
LEVEL3_DECORATORS = {"pack", "align", "pin", "memory", "no_suspend", "checkpoint", "gpu", "stage", "allow_mutation", "allow_unsafe"}
SIZED_TYPES = {"i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize", "f16", "bf16", "f32", "f64"}
TAINT_SOURCES = {("read",), ("read_line",), ("env",), ("http", "get"), ("db", "query"), ("db", "query_with")}
SINKS = {("db", "query"): 0, ("os", "exec"): 0, ("write",): 0, ("create",): 0}
CLEANERS = {("html", "escape"), ("fs", "safe_path")}
WAITING = {
    ("sleep",),
    ("read",),
    ("read_line",),
    ("write",),
    ("write_csv",),
    ("open",),
    ("create",),
    ("http", "get"),
    ("db", "query"),
    ("db", "query_with"),
    ("gpu", "run"),
    ("board", "get_or_make"),
}
IO_CALLS = {"print", "read", "read_line", "write", "write_csv", "open", "create", "env", "sleep", "alloc_bytes"}


def walk(node):
    """Yield every AST node under node."""
    if isinstance(node, list):
        for x in node:
            yield from walk(x)
        return
    if not hasattr(node, "kind"):
        return
    yield node
    for k, v in node.__dict__.items():
        if k in ("kind", "line"):
            continue
        if isinstance(v, list) or hasattr(v, "kind"):
            yield from walk(v)


def call_path(call):
    f = call.fn
    if f.kind == "Name":
        return (f.name,)
    if f.kind == "Field" and f.value.kind == "Name":
        return (f.value.name, f.name)
    return None


def fn_metrics(fn):
    """S-CMP-3 and S-TOOL-3: lines, complexity, nesting, mutations, allocations, escape hatches."""
    body = fn.body
    complexity = 1
    mutations, allocations = [], []
    for n in walk(body):
        if n.kind in ("If", "For") or n.kind == "Bin" and n.op in ("&&", "||") or n.kind == "Or" and n.action is not None:
            complexity += 1
        if n.kind == "Let" and n.mut:
            mutations.append({"line": n.line, "kind": "declare", "name": getattr(n.pat, "name", "pattern")})
        if n.kind == "Assign":
            root = n.target
            while root.kind in ("Field", "Index"):
                root = root.value
            mutations.append({"line": n.line, "kind": "assign", "name": getattr(root, "name", "?")})
        if n.kind in ("Record", "List"):
            allocations.append({"line": n.line, "kind": n.kind.lower(), "scope": "block"})
        if n.kind == "Str" and any(not isinstance(p, str) for p in n.parts):
            allocations.append({"line": n.line, "kind": "text", "scope": "block"})
        if n.kind == "As":
            allocations.append({"line": n.line, "kind": "validated value", "scope": "block"})
    for p in fn.params:
        if p.mut:
            mutations.append({"line": p.line, "kind": "mut input", "name": p.pat.name})
    hatches = [{"decorator": d.name, "line": d.line, "reason": arg_text(d)} for d in fn.decorators if d.name in HATCHES]
    return {
        "lines": fn.end_line - fn.line + 1 if fn.body else 1,
        "complexity": complexity,
        "nesting": nesting(body),
        "mutations": mutations,
        "allocations": allocations,
        "escape_hatches": hatches,
    }


def arg_text(d):
    out = []
    for a in d.args:
        if a.kind == "Str" and all(isinstance(p, str) for p in a.parts):
            out.append("".join(a.parts))
        elif a.kind == "Num":
            out.append(str(a.value))
    return ", ".join(out)


def nesting(node, depth=0):
    best = depth
    if node is None:
        return 0
    for s in node.stmts:
        for child in ("then", "els", "body"):
            b = getattr(s, child, None)
            if b is not None and getattr(b, "kind", None) == "Block":
                best = max(best, nesting(b, depth + 1))
            elif b is not None and getattr(b, "kind", None) == "If":
                best = max(best, nesting(N_wrap(b), depth))
        if s.kind in ("Let", "ExprStmt") and getattr(getattr(s, "value", getattr(s, "expr", None)), "kind", None) == "For":
            best = max(best, nesting(getattr(s, "value", getattr(s, "expr", None)).body, depth + 1))
    return best


class N_wrap:
    def __init__(self, if_node):
        self.stmts = [if_node]


class Checker:
    def __init__(self, packages, level=None):
        self.packages = packages
        self.errors, self.warnings = [], []
        self.level_override = level

    def error(self, code, line, message, why="", fix="", patch=None, file=None):
        if any(e.code == code and e.line == line and e.message == message and e.file == file for e in self.errors):
            return  # the same finding from two passes is one error
        self.errors.append(CompileError(code, line, message, why, fix, patch, file))

    def run(self):
        for pkg in self.packages:
            self.check_package(pkg)
        return self.errors, self.warnings

    def gates(self, pkg):
        g = dict(LEVEL_DEFAULTS[min(max(pkg.level, 1), 3)])
        comp = pkg.compliance()
        for k, v in comp.items():
            if k != "mode":
                g[k] = v
        if comp.get("mode") == "off":
            for k in ("max_fn_lines", "max_complexity", "max_nesting", "max_escape_hatches"):
                g[k] = None
            g["mutation"] = "off"
        return g

    def check_package(self, pkg):
        self.pkg = pkg
        g = self.gates(pkg)
        self.global_names = set(pkg.imports) | {
            "print",
            "len",
            "sum",
            "mean",
            "min",
            "max",
            "abs",
            "sqrt",
            "round",
            "floor",
            "int",
            "float",
            "div",
            "upper",
            "lower",
            "map",
            "filter",
            "take",
            "collect",
            "first",
            "sort",
            "range",
            "is_ok",
            "assert",
            "assume",
            "any",
            "env",
            "now",
            "now_ms",
            "sleep",
            "read",
            "read_line",
            "write",
            "write_csv",
            "open",
            "create",
            "close",
            "write_to",
            "matmul",
            "alloc_bytes",
            "sizeof",
            "offsetof",
        }
        fns = {}
        for _path, prog in pkg.files:
            for item in prog.items:
                if item.kind in ("FnDecl", "TypeDecl", "EnumDecl"):
                    self.global_names.add(item.name)
                    if item.kind == "FnDecl":
                        fns.setdefault(item.name, []).append(item)
                elif item.kind == "Let":
                    for n in pattern_names(item.pat):
                        self.global_names.add(n)
        self.fns = fns
        hatch_count = 0
        for path, prog in pkg.files:
            self.file = path
            is_entry = path == pkg.entry_file
            scope = Scopes(self)
            for name in self.global_names:
                scope.declare(name, False, 0)
            for item in prog.items:
                self.check_level_decorators(item, pkg)
                if (
                    item.kind not in ("FnDecl", "TypeDecl", "EnumDecl", "Use", "Test", "Prove", "Let")
                    and not is_entry
                    and not path.endswith("_test.prpl")
                ):
                    self.error(
                        "E034",
                        item.line,
                        "statements are only allowed in the entry file",
                        "Importing a file must not run code.",
                        "Move this statement into a function, or into the entry file.",
                        file=path,
                    )
                if item.kind == "Let":
                    self.check_level_type(item.type, pkg)
                    self.check_mut_gate(item, g, path, None, item)
                    hatch_count += sum(1 for d in getattr(item, "decorators", []) if d.name in HATCHES)
                    self.stmt(item, scope, ctx_top())
                elif item.kind == "FnDecl":
                    hatch_count += sum(1 for d in item.decorators if d.name in HATCHES)
                    self.check_fn(item, scope, g, path)
                elif item.kind in ("Test", "Prove"):
                    self.check_level(item.kind == "Prove", 2, item.line, "prove blocks", pkg)
                    inner = scope.child()
                    if getattr(item, "cases", None) is not None:  # S-TST-7
                        self.expr(item.cases, scope, ctx_top(in_test=True))
                        for n in pattern_names(item.pat):
                            inner.declare(n, False, 0, item.line, lam=0)
                        self.expr(item.name_expr, inner, ctx_top(in_test=True))
                    self.block(item.body, inner, ctx_top(in_test=True))
                elif item.kind == "EnumDecl":
                    self.check_level(True, 2, item.line, "enums", pkg)
                elif item.kind == "TypeDecl":
                    self.check_level(bool(item.params), 2, item.line, "type parameters", pkg)
                    self.check_level_type(item.type, pkg)
                elif item.kind == "Use":
                    self.check_level(True, 2, item.line, "packages", pkg)
                else:
                    self.stmt(item, scope, ctx_top())
        limit = g.get("max_escape_hatches")
        if limit is not None and hatch_count > limit:
            self.error(
                "E019",
                1,
                f"{hatch_count} escape hatches, but the limit is {limit}",
                "Each allow_ or ignore_ decorator is one escape hatch.",
                "Remove some, or raise max_escape_hatches in pkg.toml.",
                file=pkg.files[0][0] if pkg.files else None,
            )
        self.check_taint(pkg, g)

    # ---- levels (S-LVL-3)
    def check_level(self, used, need, line, what, pkg):
        if used and pkg.level < need:
            self.error(
                "E030",
                line,
                f"level {need} is needed for {what}",
                f"This program runs at level {pkg.level}.",
                f"Run with --level {need}, or set level = {need} in pkg.toml.",
                file=self.file,
            )

    def check_level_decorators(self, item, pkg):
        for d in getattr(item, "decorators", []) or []:
            need = 3 if d.name in LEVEL3_DECORATORS else 2
            self.check_level(True, need, d.line, f"the decorator @{d.name}", pkg)

    def check_level_type(self, t, pkg):
        if t is None:
            return
        for n in walk(t):
            if n.kind == "TName" and n.name in SIZED_TYPES:
                self.check_level(True, 3, n.line, f"the type {n.name}", pkg)
            if n.kind == "TName" and n.args and any(a.kind == "TUnit" for a in n.args):
                self.check_level(True, 2, n.line, "units", pkg)
            if n.kind == "TArray" and len(n.dims) > 1:
                self.check_level(True, 2, n.line, "arrays", pkg)

    # ---- functions
    def check_fn(self, fn, scope, g, path):
        pkg = self.pkg
        if fn.extern:
            if "allow_unsafe" not in {d.name for d in fn.decorators}:
                self.error(
                    "E015",
                    fn.line,
                    f"extern fn {fn.name} needs @allow_unsafe",
                    "C code is outside the safety rules.",
                    'Add @allow_unsafe("reason") before it.',
                    file=path,
                )
            caps = pkg.capabilities()
            if pkg.config and not (caps or {}).get("ffi"):
                self.error(
                    "E015",
                    fn.line,
                    "the ffi capability is missing",
                    "extern fn needs ffi = true in pkg.toml.",
                    "Add ffi = true under [capabilities] in pkg.toml.",
                    file=path,
                )
            self.check_level(True, 3, fn.line, "extern functions", pkg)
            return
        self.check_level(bool(fn.err), 2, fn.line, "results that can fail", pkg)
        self.check_level(fn.is_gen, 2, fn.line, "generators", pkg)
        self.check_level(bool(fn.tparams), 2, fn.line, "generic functions", pkg)
        for p in fn.params:
            self.check_level_type(p.type, pkg)
        self.check_level_type(fn.ret, pkg)
        decs = {d.name for d in fn.decorators}
        m = fn_metrics(fn)
        for gate, key, what in (
            ("max_fn_lines", "lines", "lines"),
            ("max_complexity", "complexity", "complexity"),
            ("max_nesting", "nesting", "nesting"),
        ):
            limit = g.get(gate)
            ignored = any(d.name == "ignore_metric" and arg_text(d).split(",")[0] == gate for d in fn.decorators)
            if limit is not None and m[key] > limit and not ignored:
                self.error(
                    "E017",
                    fn.line,
                    f"{fn.name} has {what} {m[key]}, but the limit is {limit}",
                    f"The {gate} gate is set for this level.",
                    "Split the function into smaller functions.",
                    file=path,
                )
        if g.get("mutation") == "error" and m["mutations"] and "allow_mutation" not in decs:
            first = m["mutations"][0]
            self.error(
                "E018",
                first["line"],
                f"{fn.name} changes data without a reason",
                "The mutation gate is error at this level.",
                f'Add @allow_mutation("reason") before fn {fn.name}.',
                file=path,
            )
        if "gpu" in decs:
            self.check_gpu(fn, path)
        for d in fn.decorators:
            target = self.fns.get(d.name)
            if target and any(x.name == "decorator" for x in target[0].decorators) and repeats_call(target[0]) and "idempotent" not in decs:
                self.error(
                    "E021",
                    d.line,
                    f"@{d.name} runs {fn.name} again, so {fn.name} must be @idempotent",
                    "Running some functions twice causes harm, such as two payments.",
                    f"Add @idempotent before fn {fn.name}, if running it twice is safe.",
                    file=path,
                )
        inner = scope.child()
        for p in fn.params:
            for n in pattern_names(p.pat):
                inner.declare(n, p.mut, 0)
            if p.default is not None:
                self.expr(p.default, scope, ctx_top())
        for tp in fn.tparams:
            inner.declare(tp.name, False, 0)
        ctx = ctx_top(in_gen=fn.is_gen, fn=fn)
        self.block(fn.body, inner, ctx, new_scope=False)
        if fn.ret is not None and not (fn.ret.kind == "TName" and fn.ret.name == "void") and not fn.is_gen:
            if not self.leaves(fn.body.stmts, fn):
                self.error(
                    "E007",
                    fn.end_line,
                    f"{fn.name} can end without return",
                    "A function with a result type must return on every path.",
                    "Add a return at the end.",
                    file=path,
                )

    def check_gpu(self, fn, path):
        for n in walk(fn.body):
            bad = None
            if n.kind in ("Record", "List") or (n.kind == "Str" and any(not isinstance(p, str) for p in n.parts)):
                bad = "allocates memory"
            elif n.kind == "Call":
                cp = call_path(n)
                if cp and (cp[0] in IO_CALLS or cp[0] in ("http", "db", "os", "fs")):
                    bad = "does input or output"
                if cp and cp[0] == fn.name:
                    bad = "calls itself"
            elif n.kind in ("Yield",):
                bad = "waits"
            if bad:
                self.error(
                    "E022",
                    n.line,
                    f"the GPU kernel {fn.name} {bad}",
                    "GPU kernels cannot allocate, do input or output, call themselves, or wait.",
                    "Move this part to CPU code.",
                    file=path,
                )
                return

    def leaves(self, stmts, fn):
        """S-SYN-7 and S-CTL-6: does every path end with return, exit, or a forever loop?"""
        if not stmts:
            return False
        last = stmts[-1]
        if last.kind in ("Return", "Exit"):
            return True
        if last.kind == "If" and last.els is not None:
            els_ok = self.leaves([last.els], fn) if last.els.kind == "If" else self.leaves(last.els.stmts, fn)
            return self.leaves(last.then.stmts, fn) and els_ok
        if last.kind == "ExprStmt" and last.expr.kind == "For" and last.expr.form == "forever":
            return not any(
                n.kind == "Stop" or (n.kind == "Or" and n.action is not None and n.action.kind == "Stop") for n in walk(last.expr.body)
            )
        if last.kind == "ExprStmt" and last.expr.kind == "Call" and call_path(last.expr) == ("assert",):
            return False
        return self.enum_chain_complete(stmts, fn)

    def enum_chain_complete(self, stmts, fn):
        """S-CTL-6: trailing `if x is E.V(...)` blocks that return for every choice of E."""
        chain = []
        for s in reversed(stmts):
            if (
                s.kind == "If"
                and s.els is None
                and s.cond.kind == "Is"
                and s.cond.target.kind == "IsVariant"
                and self.leaves(s.then.stmts, fn)
            ):
                chain.append(s)
            else:
                break
        if not chain:
            return False
        enum = chain[0].cond.target.enum
        decl = None
        for _, prog in self.pkg.files:
            for item in prog.items:
                if item.kind == "EnumDecl" and item.name == enum:
                    decl = item
        if decl is None:
            return False
        covered = {s.cond.target.variant for s in chain if s.cond.target.enum == enum}
        missing = [v.name for v in decl.variants if v.name not in covered]
        if missing:
            self.error(
                "E008",
                chain[0].line,
                f"{enum}.{missing[0]} is not handled",
                f"The checks cover {', '.join(sorted(covered))}, but not {', '.join(missing)}.",
                f"Add if x is {enum}.{missing[0]} {{ ... }}.",
                file=self.file,
            )
            return True
        return True

    # ---- statements and expressions
    def block(self, block, scope, ctx, new_scope=True):
        s = scope.child() if new_scope else scope
        for st in block.stmts:
            self.check_level_decorators(st, self.pkg)
            self.stmt(st, s, ctx)

    def stmt(self, s, scope, ctx):
        k = s.kind
        if k == "Let":
            self.expr(s.value, scope, ctx)
            self.check_level_type(s.type, self.pkg)
            if ctx.fn is not None:
                self.check_mut_gate(s, None, self.file, ctx.fn, None)
            for n in pattern_names(s.pat):
                scope.declare(n, s.mut, ctx.cap_depth, s.line, lam=ctx.lambda_depth)
            for n in walk(s.pat):
                if getattr(n, "default", None) is not None:
                    self.expr(n.default, scope, ctx)
        elif k == "Assign":
            self.expr(s.value, scope, ctx)
            root = s.target
            while root.kind in ("Field", "Index"):
                if root.kind == "Index":
                    for it in root.items:
                        if it.kind != "Slice":
                            self.expr(it, scope, ctx)
                root = root.value
            if root.kind == "Name":
                info = scope.find(root.name)
                if info is None:
                    self.error(
                        "E002",
                        s.line,
                        f"{root.name} is not defined",
                        "PRPL does not know this name here.",
                        f"Declare it with let mut {root.name} = ...",
                        file=self.file,
                    )
                elif ctx.lambda_depth > info["lambda"]:
                    self.error(
                        "E003",
                        s.line,
                        f"{root.name} cannot change inside a short function",
                        "A short function copies the values it uses.",
                        "Return the new value instead of changing it.",
                        file=self.file,
                    )
                elif not info["mut"]:
                    patch = None
                    if info.get("line"):
                        patch = [{"line": info["line"], "replace": f"let {root.name}", "with": f"let mut {root.name}"}]
                    self.error(
                        "E003",
                        s.line,
                        f"{root.name} cannot change",
                        "You made it with let. A let value stays the same.",
                        f"On line {info.get('line', '?')}, write let mut {root.name}.",
                        patch=patch,
                        file=self.file,
                    )
                elif ctx.cap_depth > info["cap"]:
                    self.error(
                        "E004",
                        s.line,
                        f"{root.name} cannot change here",
                        "Rounds of a cap loop run at the same time.",
                        "Yield each value from the loop, then combine them after it.",
                        file=self.file,
                    )
        elif k == "If":
            cond_scope = scope.child()
            self.expr(s.cond, cond_scope, ctx)
            self.block(s.then, cond_scope, ctx)
            if s.els is not None:
                if s.els.kind == "If":
                    self.stmt(s.els, scope, ctx)
                else:
                    self.block(s.els, scope, ctx)
        elif k == "ExprStmt":
            self.expr(s.expr, scope, ctx)
        elif k == "For":
            self.expr(s, scope, ctx)
        elif k == "Return":
            if s.value is not None:
                self.expr(s.value, scope, ctx)
        elif k == "Yield":
            if not (ctx.value_loop or ctx.in_gen):
                self.error(
                    "E032",
                    s.line,
                    "yield has no place to go",
                    "yield works in a generator or in a for loop used as a value.",
                    "Use the loop as a value: let xs = for ...",
                    file=self.file,
                )
            self.expr(s.value, scope, ctx)
        elif k in ("Skip", "Stop"):
            if not ctx.loop:
                self.error(
                    "E031",
                    s.line,
                    f"{k.lower()} is outside a loop",
                    f"{k.lower()} only works inside for.",
                    "Remove it, or use return.",
                    file=self.file,
                )
        elif k == "Defer":
            self.expr(s.expr, scope, ctx)
        elif k == "Exit":
            if s.value is not None:
                self.expr(s.value, scope, ctx)

    def check_mut_gate(self, s, g, path, fn, top):
        if top is not None and s.mut and g and g.get("mutation") == "error":
            if "allow_mutation" not in {d.name for d in getattr(top, "decorators", [])}:
                self.error(
                    "E018",
                    s.line,
                    "this value changes without a reason",
                    "The mutation gate is error at this level.",
                    'Add @allow_mutation("reason") on the line before.',
                    file=path,
                )

    def expr(self, e, scope, ctx):
        k = e.kind
        if k == "Name":
            if scope.find(e.name) is None and e.name not in self.global_names:
                self.error(
                    "E002",
                    e.line,
                    f"{e.name} is not defined",
                    "PRPL does not know this name here.",
                    f"Declare {e.name} with let, or check the spelling.",
                    file=self.file,
                )
            return
        if k == "Lambda":
            inner = scope.child()
            for p in e.params:
                for n in pattern_names(p.pat):
                    inner.declare(n, False, ctx.cap_depth, p.line, lam=ctx.lambda_depth + 1)
            c2 = ctx.copy(lambda_depth=ctx.lambda_depth + 1, value_loop=False, loop=False)
            if e.body.kind == "Block":
                self.block(e.body, inner, c2, new_scope=False)
            else:
                self.expr(e.body, inner, c2)
            return
        if k == "For":
            self.check_level(e.cap is not None, 2, e.line, "cap loops", self.pkg)
            if e.iter is not None:
                self.expr(e.iter, scope, ctx)
            if e.cond is not None:
                self.expr(e.cond, scope, ctx)
            inner = scope.child()
            as_value = getattr(e, "as_value", False)
            c2 = ctx.copy(
                loop=True,
                value_loop=as_value or (ctx.value_loop and not as_value),
                cap_depth=ctx.cap_depth + (1 if e.cap is not None else 0),
            )
            if e.pat is not None:
                for n in pattern_names(e.pat):
                    inner.declare(n, False, c2.cap_depth, e.line, lam=ctx.lambda_depth)
            self.block(e.body, inner, c2, new_scope=False)
            return
        if k == "Is":
            self.check_level(True, 2, e.line, "is checks", self.pkg)
            self.expr(e.value, scope, ctx)
            if e.target.kind == "IsVariant":
                for b in e.target.binds:
                    for n in pattern_names(b):
                        scope.declare(n, False, ctx.cap_depth, e.line, lam=ctx.lambda_depth)
            return
        if k == "Or":
            self.expr(e.value, scope, ctx)
            for a in e.alts:
                self.expr(a, scope, ctx)
            a = e.action
            if a is not None:
                if a.kind in ("Skip", "Stop") and not ctx.loop and not ctx.lambda_depth:
                    self.error(
                        "E031",
                        a.line,
                        f"or {a.kind.lower()} is outside a loop",
                        f"{a.kind.lower()} only works inside for.",
                        "Use or return, or or exit.",
                        file=self.file,
                    )
                if getattr(a, "value", None) is not None:
                    self.expr(a.value, scope, ctx)
            return
        if k == "Field":
            self.expr(e.value, scope, ctx)
            return
        if k == "Call":
            self.expr(e.fn, scope, ctx)
            for a in e.args:
                self.expr(a.value if a.kind == "Spread" else a, scope, ctx)
            cp = call_path(e)
            if ctx.cap_depth and cp and len(cp) == 1 and cp[0] in self.fns:
                for p, a in zip(self.fns[cp[0]][0].params, e.args, strict=False):
                    info = scope.find(a.name) if a.kind == "Name" else None
                    if p.mut and info is not None and info["cap"] < ctx.cap_depth:
                        self.error(
                            "E004",
                            e.line,
                            f"{a.name} cannot change here",
                            "Rounds of a cap loop run at the same time. A mut input would change an outside value.",
                            "Yield the new values from the loop instead.",
                            file=self.file,
                        )
            return
        for key, v in e.__dict__.items():
            if key in ("kind", "line", "type", "target"):
                continue
            if isinstance(v, list):
                for x in v:
                    if hasattr(x, "kind") and x.kind not in ("RField",):
                        self.expr(x, scope, ctx)
                    elif hasattr(x, "kind"):
                        self.expr(x.value, scope, ctx)
                    elif isinstance(x, str):
                        pass
            elif hasattr(v, "kind"):
                self.expr(v, scope, ctx)

    # ---- taint (S-SEC-1 to S-SEC-4)
    def check_taint(self, pkg, g):
        mode = g.get("taint", "warn")
        if mode == "off":
            return
        tainted_fns = set()
        changed = True
        fn_items = [(path, item) for path, prog in pkg.files for item in prog.items if item.kind == "FnDecl" and item.body]
        top = [(path, prog) for path, prog in pkg.files]
        tainted_params = {}
        while changed:
            changed = False
            for path, fn in fn_items:
                names = set(tainted_params.get(fn.name, set()))
                if self.taint_flow(fn.body, names, tainted_fns, tainted_params, None, path, report=False):
                    if fn.name not in tainted_fns:
                        tainted_fns.add(fn.name)
                        changed = True
                before = {k: set(v) for k, v in tainted_params.items()}
                self.taint_calls(fn.body, names, tainted_fns, tainted_params)
                if before != tainted_params:
                    changed = True
            for path, prog in top:
                names = set()
                before = {k: set(v) for k, v in tainted_params.items()}
                self.taint_flow(N_wrap_items(prog.items), names, tainted_fns, tainted_params, None, path, report=False)
                self.taint_calls(N_wrap_items(prog.items), names, tainted_fns, tainted_params)
                if before != tainted_params:
                    changed = True
        for path, fn in fn_items:
            names = set(tainted_params.get(fn.name, set()))
            self.taint_flow(fn.body, names, tainted_fns, tainted_params, mode, path, report=True)
        for path, prog in top:
            self.taint_flow(N_wrap_items(prog.items), set(), tainted_fns, tainted_params, mode, path, report=True)

    def is_tainted(self, e, names, tainted_fns):
        for n in walk(e):
            if n.kind == "Name" and n.name in names:
                return True
            if n.kind == "Call":
                cp = call_path(n)
                if cp in TAINT_SOURCES or (cp and len(cp) == 1 and cp[0] in tainted_fns):
                    return True
                if cp in CLEANERS:
                    return False
        return False

    def taint_flow(self, block, names, tainted_fns, tainted_params, mode, path, report):
        returns_taint = False
        for _ in range(3):
            for n in walk(block):
                if n.kind == "Let" and self.is_tainted(n.value, names, tainted_fns):
                    names.update(pattern_names(n.pat))
                if n.kind == "Assign" and self.is_tainted(n.value, names, tainted_fns) and n.target.kind == "Name":
                    names.add(n.target.name)
                if n.kind == "For" and n.iter is not None and n.pat is not None and self.is_tainted(n.iter, names, tainted_fns):
                    names.update(pattern_names(n.pat))
                if n.kind == "Is" and self.is_tainted(n.value, names, tainted_fns) and n.target.kind == "IsVariant":
                    for b in n.target.binds:
                        names.update(pattern_names(b))
        for n in walk(block):
            if n.kind == "Return" and n.value is not None and self.is_tainted(n.value, names, tainted_fns):
                returns_taint = True
            if report and n.kind == "Call":
                cp = call_path(n)
                if cp in SINKS and n.args:
                    arg = n.args[SINKS[cp]]
                    if self.is_tainted(arg, names, tainted_fns):
                        what = {"db": "a database query", "os": "a shell command", "write": "a file path", "create": "a file path"}[cp[0]]
                        fix = (
                            "use db.query_with and pass the value in the list of values."
                            if cp[0] == "db"
                            else "use os.run with a list of arguments."
                            if cp[0] == "os"
                            else "clean the path with fs.safe_path."
                        )
                        msg = (
                            f"tainted data reaches {what}",
                            "The value comes from outside the program. It can contain an attack.",
                            fix[0].upper() + fix[1:],
                        )
                        if mode == "error":
                            self.error("E016", n.line, *msg, file=path)
                        else:
                            self.warnings.append(CompileError("W016", n.line, *msg, file=path))
        return returns_taint

    def taint_calls(self, block, names, tainted_fns, tainted_params):
        for n in walk(block):
            if n.kind == "Call":
                cp = call_path(n)
                if cp and len(cp) == 1 and cp[0] in self.fns:
                    fn = self.fns[cp[0]][0]
                    for p, a in zip(fn.params, n.args, strict=False):
                        if a.kind != "Spread" and self.is_tainted(a, names, tainted_fns):
                            tainted_params.setdefault(fn.name, set()).update(pattern_names(p.pat))

    def find_waiting(self, pkg):
        """S-EXE-3: which functions can wait."""
        waits = set()
        fn_items = [item for _, prog in pkg.files for item in prog.items if item.kind == "FnDecl" and item.body]
        changed = True
        while changed:
            changed = False
            for fn in fn_items:
                if fn.name in waits:
                    continue
                for n in walk(fn.body):
                    if n.kind == "Call":
                        cp = call_path(n)
                        if cp in WAITING or (cp and len(cp) == 1 and cp[0] in waits):
                            waits.add(fn.name)
                            changed = True
                            break
        return waits


class N_wrap_items:
    def __init__(self, items):
        self.stmts = items
        self.kind = "Block"
        self.line = 1

    @property
    def __dict__(self):
        return {"stmts": self.stmts}


def pattern_names(p):
    if p is None:
        return []
    if p.kind == "PName":
        return [] if p.name == "_" else [p.name]
    out = []
    if p.kind == "PRecord":
        for f in p.fields:
            out += [f.name] if f.kind == "PRest" else pattern_names(f.pat)
    if p.kind == "PList":
        for e in p.elems:
            out += [e.name] if e.kind == "PRest" else pattern_names(e.pat)
    return out


def repeats_call(dec_fn):
    """S-DEC-7: does a user decorator call its function input more than once?"""
    f_name = dec_fn.params[-1].pat.name if dec_fn.params else None
    calls = [n for n in walk(dec_fn.body) if n.kind == "Call" and n.fn.kind == "Name" and n.fn.name == f_name]
    in_loop = any(n.kind == "For" and any(c in list(walk(n.body)) for c in calls) for n in walk(dec_fn.body))
    return len(calls) > 1 or in_loop


class Ctx:
    def __init__(self, **kw):
        self.loop = False
        self.value_loop = False
        self.in_gen = False
        self.cap_depth = 0
        self.lambda_depth = 0
        self.in_test = False
        self.fn = None
        self.__dict__.update(kw)

    def copy(self, **kw):
        c = Ctx(**self.__dict__)
        c.__dict__.update(kw)
        return c


def ctx_top(**kw):
    return Ctx(**kw)


class Scopes:
    def __init__(self, checker, parent=None):
        self.checker, self.parent, self.names = checker, parent, {}

    def child(self):
        return Scopes(self.checker, self)

    def declare(self, name, mut, cap, line=None, lam=None):
        lam_depth = lam if lam is not None else (self.find_lambda_depth())
        self.names[name] = {"mut": mut, "cap": cap, "line": line, "lambda": lam_depth}

    def find_lambda_depth(self):
        return 0

    def find(self, name):
        s = self
        while s is not None:
            if name in s.names:
                return s.names[name]
            s = s.parent
        return None
