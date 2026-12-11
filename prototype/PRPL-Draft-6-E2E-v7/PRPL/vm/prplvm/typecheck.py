"""The static type checker (S-TYP, S-ERR-5, S-CNF-5).

It gives every expression a type before anything runs. Errors it finds:
E002 (unknown or private member of a package), E005 (wrong type, optional used without a check),
E006 (a result that can fail used without `or` or `is`), E009 (int / int), E010 (int and float mixed),
E012 (units do not match).

A type it cannot know is ANY. ANY never causes an error, so the checker gives no false alarms there.
"""

from .errors import CompileError

INT_NAMES = {"int", "i8", "i16", "i32", "i64", "isize", "u8", "u16", "u32", "u64", "usize"}
FLOAT_NAMES = {"float", "f16", "bf16", "f32", "f64"}
ERROR_ENUMS = {"ValidationError", "IoError", "HttpError", "NodeError", "Fault", "DbError", "GpuError", "MemoryError"}


# ---------------------------------------------------------------- types
class T:
    def show(self):
        return "?"

    def __repr__(self):
        return self.show()


class AnyT(T):
    def show(self):
        return "any"


class Prim(T):
    def __init__(self, name):
        self.name = name

    def show(self):
        return self.name

    def __eq__(self, o):
        return isinstance(o, Prim) and o.name == self.name

    def __hash__(self):
        return hash(("prim", self.name))


class IntT(T):
    def __init__(self, name="int"):
        self.name = name

    def show(self):
        return self.name


class FloatT(T):
    def __init__(self, name="float", dims=()):
        self.name, self.dims = name, tuple(sorted((k, v) for k, v in dict(dims).items() if v))

    def show(self):
        if not self.dims:
            return self.name
        return f"{self.name}<{unit_text(self.dims)}>"


class DataT(T):
    def show(self):
        return "Data"


class ListT(T):
    """A list. `size` is its length when the checker knows it: from `T[N, M]` or a list literal (S-TYP-32)."""

    def __init__(self, elem, size=None):
        self.elem, self.size = elem, size

    def show(self):
        dims, t = [], self
        while isinstance(t, ListT):
            dims.append(t.size)
            t = t.elem
        if all(d is None for d in dims):
            return f"{self.elem.show()}[]"
        return f"{t.show()}[{', '.join('_' if d is None else str(d) for d in dims)}]"


def shape_of(t):
    """The sizes of nested lists, outermost first, and the type of one element."""
    dims = []
    while isinstance(t, ListT):
        dims.append(t.size)
        t = strip(t.elem)
    return dims, t


def unsized(t):
    """The same list type with no known sizes. A `let mut` list can change its length."""
    if isinstance(t, ListT):
        return ListT(unsized(t.elem))
    return t


def nest(dims, base):
    for d in reversed(dims):
        base = ListT(base, d)
    return base


def broadcast(da, db):
    """NumPy broadcasting of two shapes (S-TYP-33). Gives the result shape, or None when sizes conflict."""
    out = []
    n = max(len(da), len(db))
    da, db = [1] * (n - len(da)) + list(da), [1] * (n - len(db)) + list(db)
    for x, y in zip(da, db, strict=True):
        if x == y:
            out.append(x)
        elif x == 1:
            out.append(y)
        elif y == 1:
            out.append(x)
        elif x is None or y is None:
            out.append(y if x is None else x)  # the unknown size must fit; the VM checks it (F009)
        else:
            return None
    return out


class StreamT(T):
    def __init__(self, elem):
        self.elem = elem

    def show(self):
        return f"stream of {self.elem.show()}"


class RecordT(T):
    def __init__(self, fields, optional=()):
        self.fields, self.optional = dict(fields), set(optional)

    def show(self):
        return "{ " + ", ".join(f"{k}: {v.show()}" for k, v in self.fields.items()) + " }"


class NamedT(T):
    """A declared type, like Person or Money<"EUR">. Its arguments are part of its identity."""

    def __init__(self, checker, decl, pkg, args):
        self.checker, self.decl, self.pkg, self.args = checker, decl, pkg, tuple(args)
        self._under = None

    @property
    def under(self):
        if self._under is None:
            self._under = ANY
            env = {}
            for p, a in zip(self.decl.params or [], self.args, strict=False):
                env[p.name] = a if isinstance(a, T) else ANY
            self._under = self.checker.resolve(self.decl.type, self.pkg, env)
        return self._under

    def show(self):
        if not self.args:
            return self.decl.name
        return self.decl.name + "<" + ", ".join(show_arg(a) for a in self.args) + ">"


class EnumT(T):
    def __init__(self, decl, pkg):
        self.decl, self.pkg = decl, pkg

    def show(self):
        return self.decl.name


class ErrorEnumT(T):
    def __init__(self, name):
        self.name = name

    def show(self):
        return self.name


class OptT(T):
    def __init__(self, inner):
        self.inner = inner

    def show(self):
        return f"{self.inner.show()}?"


class ResultT(T):
    def __init__(self, ok, err, handled=frozenset()):
        self.ok, self.err, self.handled = ok, err, handled  # handled: enum choices already ruled out by `is`

    def show(self):
        return f"{self.ok.show()} or {self.err.show()}"


class UnionT(T):
    def __init__(self, types):
        self.types = types

    def show(self):
        return " | ".join(t.show() for t in self.types)


class TypeVarT(T):
    def __init__(self, name):
        self.name = name

    def show(self):
        return self.name


class FnT(T):
    def __init__(self, params, ret, err=None, tparams=(), gen=False, name=None, decl=None, pkg=None):
        self.params = params  # list of (type, required: bool, rest: bool)
        self.ret, self.err, self.tparams, self.gen, self.name = ret, err, tuple(tparams), gen, name
        self.decl, self.pkg = decl, pkg

    def show(self):
        ps = ", ".join(p[0].show() for p in self.params)
        r = self.ret.show() if self.ret is not None else "void"
        return f"fn({ps}): {r}" + (f" or {self.err.show()}" if self.err is not None else "")


class HandleT(T):
    """A typed handle from the standard packages: Board<T> (S-MEM-14) or Ring<T> (S-MEM-22)."""

    def __init__(self, name, arg):
        self.name, self.arg = name, arg

    def show(self):
        return f"{self.name}<{self.arg.show()}>"


HANDLES = ("Board", "Ring")


def fixed_size(t):
    """A value whose size never changes: numbers, bool, and records or sized arrays of them (S-MEM-22)."""
    t = strip(t)
    if isinstance(t, (IntT, FloatT)) or t == BOOL:
        return True
    if isinstance(t, RecordT):
        return all(fixed_size(f) for f in t.fields.values())
    if isinstance(t, ListT):
        return t.size is not None and fixed_size(t.elem)
    if isinstance(t, EnumT):
        return all(not v.types for v in t.decl.variants)
    return False


class OverloadT(T):
    def __init__(self, fns):
        self.fns = fns

    def show(self):
        return " / ".join(f.show() for f in self.fns)


class EnumRefT(T):
    """The name of an enum used as a value: Shape in Shape.Circle(1.0)."""

    def __init__(self, decl, pkg):
        self.decl, self.pkg = decl, pkg


class TypeRefT(T):
    def __init__(self, t):
        self.t = t


class ModuleT(T):
    def __init__(self, pkg=None, std=None):
        self.pkg, self.std = pkg, std


ANY = AnyT()
TEXT, BOOL, VOID, NULL = Prim("text"), Prim("bool"), Prim("void"), Prim("null")
INT, FLOAT = IntT(), FloatT()


def unit_text(dims):
    num = [k + (f"^{v}" if v != 1 else "") for k, v in dims if v > 0]
    den = [k + (f"^{-v}" if v != -1 else "") for k, v in dims if v < 0]
    return ("*".join(num) or "1") + ("/" + "/".join(den) if den else "")


def show_arg(a):
    if isinstance(a, T):
        return a.show()
    return f'"{a}"' if isinstance(a, str) else str(a)


def is_any(t):
    return t is None or isinstance(t, (AnyT, DataT, UnionT))


def strip(t):
    """Look through declared names to the shape below."""
    while isinstance(t, NamedT):
        t = t.under
    return t


def is_num(t):
    return isinstance(strip(t), (IntT, FloatT))


def stream_elem(t):
    s = strip(t)
    if isinstance(s, (ListT, StreamT)):
        return s.elem
    if s == TEXT:
        return TEXT
    return ANY


def family(t):
    """A short name for the kind of a simple value, or None."""
    if isinstance(t, IntT):
        return "int"
    if isinstance(t, FloatT):
        return "float"
    if isinstance(t, Prim) and t != NULL:
        return t.name
    return None


def mul_dims(a, b, sign=1):
    d = dict(a)
    for k, v in b:
        d[k] = d.get(k, 0) + sign * v
    return d


def fn(params, ret, err=None, tparams=()):
    return FnT([(t, True, False) for t in params], ret, err, tparams=tparams, name="std")


def typed(sig):
    """A function whose type parameter comes from the declared type of the `let` (E047 without one)."""
    sig.needs_type = True
    return sig


def std_signatures():
    """Types of the standard packages (vm/prplvm/stdlib.py)."""
    u64 = IntT("u64")
    t = TypeVarT("T")
    proc = RecordT({"code": INT, "out": TEXT})
    return {
        "std/http": {"get": fn([TEXT], RecordT({"status": INT, "body": TEXT, "url": TEXT}), ErrorEnumT("HttpError"))},
        "std/db": {
            "query": fn([TEXT], ListT(DataT()), ErrorEnumT("DbError")),
            "query_with": fn([TEXT, ListT(ANY)], ListT(DataT()), ErrorEnumT("DbError")),
        },
        "std/board": {
            "open": typed(fn([TEXT], HandleT("Board", t), tparams=["T"])),
            "get": fn([HandleT("Board", t), ANY], OptT(t), tparams=["T"]),
            "put": fn([HandleT("Board", t), ANY, t], VOID, tparams=["T"]),
            "get_or_make": fn([HandleT("Board", t), ANY, FnT([], t)], t, tparams=["T"]),
        },
        "std/queue": {
            "ring": typed(fn([INT], HandleT("Ring", t), tparams=["T"])),
            "push": fn([HandleT("Ring", t), t], OptT(t), tparams=["T"]),
            "pop": fn([HandleT("Ring", t)], OptT(t), tparams=["T"]),
            "len": fn([HandleT("Ring", t)], INT, tparams=["T"]),
            "items": fn([HandleT("Ring", t)], ListT(t), tparams=["T"]),
        },
        "std/bits": {
            "wrap_add": fn([u64, u64], u64),
            "wrap_sub": fn([u64, u64], u64),
            "wrap_mul": fn([u64, u64], u64),
            "add_carry": fn([u64, u64, u64], RecordT({"sum": u64, "carry": u64})),
            "sub_borrow": fn([u64, u64, u64], RecordT({"diff": u64, "borrow": u64})),
            "mul_wide": fn([u64, u64], RecordT({"lo": u64, "hi": u64})),
        },
        "std/gpu": {"run": FnT([(ANY, True, False), (INT, True, False), (ANY, False, True)], VOID, name="std")},
        "std/os": {"run": fn([ListT(TEXT)], proc), "exec": fn([TEXT], proc)},
        "std/fs": {"safe_path": fn([TEXT, TEXT], TEXT, ErrorEnumT("IoError"))},
        "std/html": {"escape": fn([TEXT], TEXT)},
        "std/once": {"new": fn([ANY], ANY), "get": fn([ANY], ANY)},
        "std/csv": {"write_report": fn([TEXT, ANY], VOID, ErrorEnumT("IoError"))},
        "std/stats": {"mean": fn([ListT(ANY)], FLOAT), "median": fn([ListT(t)], t, tparams=["T"])},
        "std/mem": {"limit": fn([INT, FnT([], t)], t, ErrorEnumT("MemoryError"), tparams=["T"])},
        "std/testing": {
            "snapshot": FnT([(ANY, True, False), (TEXT, False, False)], VOID, name="std"),
            "tempdir": fn([], TEXT),
            "mock": FnT([(TEXT, True, False), (TEXT, True, False), (INT, False, False)], VOID, name="std"),
            "mock_down": fn([TEXT], VOID),
            "run": FnT(
                [(TEXT, True, False), (RecordT({"args": ListT(TEXT), "stdin": TEXT, "env": ANY}, {"args", "stdin", "env"}), False, False)],
                RecordT({"exit": INT, "stdout": TEXT, "stderr": TEXT}),
                name="std",
            ),
        },
    }


# Choices of built-in errors that code can take apart with `is`.
BUILTIN_VARIANTS = {
    "MemoryError": {"Full": [INT, INT]},
    "ValidationError": {"Invalid": [TEXT, TEXT]},
    "IoError": {"NotFound": [TEXT], "WriteFailed": [TEXT], "BadPath": [TEXT]},
    "HttpError": {"Down": [TEXT]},
    "DbError": {"Failed": [TEXT]},
}


class Mismatch(Exception):
    def __init__(self, code, msg):
        super().__init__(msg)
        self.code, self.msg = code, msg


# ---------------------------------------------------------------- scopes and context
class Scope:
    def __init__(self, parent=None):
        self.vars, self.parent = {}, parent
        self.levels = {}  # name of a `let mut` -> how many loops deep it was made (W003)

    def child(self):
        return Scope(self)

    def find(self, name):
        s = self
        while s is not None:
            if name in s.vars:
                return s.vars[name]
            s = s.parent
        return None

    def set(self, name, t):
        self.vars[name] = t


class Fn:
    """What the checker knows about the function it is inside."""

    def __init__(self, ret=None, err=None, gen=False, lam=False):
        self.ret, self.err, self.gen, self.lam = ret, err, gen, lam
        self.returns = []


# ---------------------------------------------------------------- the checker
class TypeChecker:
    def __init__(self, packages, level=None):
        self.packages = packages
        self.errors = []
        self.warnings = []
        self.types_at = {}  # (file, line, name) -> type, for the language server
        self.sigs = {}  # id(FnDecl) -> FnT
        self.trial = None
        self.instances = set()  # generic bodies already checked for one binding
        self.note = ""
        self.loop_level = 0  # how many loops deep the checked code is (W003)

    # ---- errors
    def err(self, code, line, message, why="", fix=""):
        e = CompileError(code, line, message + self.note, why, fix, None, self.file)
        if self.trial is not None:
            self.trial.append(e)
            return
        if not any(x.code == code and x.line == line and x.message == message and x.file == e.file for x in self.errors):
            self.errors.append(e)

    def mismatch(self, line, m, where):
        why = {
            "E005": "The value does not have the type that this place needs.",
            "E006": "This value can be an error. PRPL makes you decide what happens then.",
            "E010": "PRPL never mixes whole numbers and decimals by itself.",
            "E012": "Both sides must have the same unit.",
        }.get(m.code, "")
        fix = {
            "E005": "Change the value, or change the type.",
            "E006": "Add `or default`, `or return`, or check it with `is` first.",
            "E010": "Convert one side with float(n) or int(x).",
            "E012": "Convert one value to the other unit first.",
        }.get(m.code, "")
        self.err(m.code, line, f"{m.msg}{where}", why, fix)

    # ---- the whole program
    def run(self):
        for pkg in self.packages:
            self.collect(pkg)
        for pkg in self.packages:
            self.check_package(pkg)
        return self.errors

    def collect(self, pkg):
        pkg._tc = {"fns": {}, "types": {}, "enums": {}, "lets": {}}
        for _path, prog in pkg.files:
            for item in prog.items:
                if item.kind == "FnDecl":
                    pkg._tc["fns"].setdefault(item.name, []).append(item)
                elif item.kind == "TypeDecl":
                    pkg._tc["types"][item.name] = item
                elif item.kind == "EnumDecl":
                    pkg._tc["enums"][item.name] = item

    def check_package(self, pkg):
        self.pkg = pkg
        g = Scope()
        self.globals = g
        pkg._tc["scope"] = g
        for name, fns in pkg._tc["fns"].items():
            sigs = [self.signature(f, pkg) for f in fns]
            g.set(name, sigs[0] if len(sigs) == 1 else OverloadT(sigs))
        for name, e in pkg._tc["enums"].items():
            g.set(name, EnumRefT(e, pkg))
        for name, t in pkg._tc["types"].items():
            g.set(name, TypeRefT(NamedT(self, t, pkg, [])))
        for name, mod in pkg.imports.items():
            g.set(name, ModuleT(std=mod[1]) if isinstance(mod, tuple) else ModuleT(pkg=mod.pkg))
        # top-level values first, in file order, then function bodies, then tests
        for path, prog in pkg.files:
            self.file = path
            for item in prog.items:
                if item.kind not in ("FnDecl", "TypeDecl", "EnumDecl", "Use", "Test", "Prove"):
                    self.stmt(item, g, Fn(lam=True), loop=False)
        for path, prog in pkg.files:
            self.file = path
            for item in prog.items:
                if item.kind == "FnDecl" and item.body is not None:
                    self.check_fn_body(item, pkg, g)
                elif item.kind in ("Test", "Prove"):
                    sc = g.child()
                    ctx = Fn(lam=True)
                    ctx.test = item
                    if getattr(item, "cases", None) is not None:
                        ct = self.expr(item.cases, g, ctx)
                        if isinstance(ct, ResultT):
                            self.err("E006", item.line, f"the cases are {ct.show()}, which can fail", "Check the error first.", "Add `or`.")
                        self.bind(item.pat, stream_elem(ct), sc, item.line)
                        self.expr(item.name_expr, sc, ctx)
                    self.block(item.body, sc, ctx, loop=False, new=False)

    # ---- type expressions
    def resolve(self, t, pkg, env=None):
        env = env or {}
        if t is None:
            return ANY
        k = t.kind
        if k == "TName":
            if t.qual:
                mod = pkg.imports.get(t.qual)
                if mod is None or isinstance(mod, tuple):
                    return ANY
                return self.named(t, mod.pkg, env, exported_only=True)
            name = t.name
            if name in env:
                return env[name]
            if name in INT_NAMES:
                return IntT(name)
            if name in FLOAT_NAMES:
                dims = {}
                for a in t.args:
                    if a.kind == "TUnit":
                        dims = mul_dims(dims, tuple(a.dims.items()))
                return FloatT(name, dims)
            if name in ("text", "bool", "bytes", "void", "null"):
                return Prim(name)
            if name == "Data":
                return DataT()
            if name in HANDLES and not t.qual:
                arg = self.resolve(t.args[0], pkg, env) if t.args else ANY
                if name == "Ring" and not is_any(arg) and not isinstance(arg, TypeVarT) and not fixed_size(arg):
                    self.err(
                        "E048",
                        t.line,
                        f"a ring cannot hold {arg.show()}",
                        "A ring reuses its slots in place, so each value must have a fixed size. Text and lists without a size can grow.",
                        "Use numbers, bool, or records and sized arrays of them.",
                    )
                return HandleT(name, arg)
            if name in ERROR_ENUMS:
                return ErrorEnumT(name)
            return self.named(t, pkg, env)
        if k == "TList":
            return ListT(self.resolve(t.elem, pkg, env))
        if k == "TArray":
            return nest([d if isinstance(d, int) else None for d in t.dims], self.resolve(t.elem, pkg, env))
        if k == "TOpt":
            return OptT(self.resolve(t.inner, pkg, env))
        if k in ("TLimits", "TCheck"):
            return self.resolve(t.base, pkg, env)
        if k == "TRecord":
            fields, optional = {}, set()
            for f in t.fields:
                if f.kind == "TSpread":
                    inner = strip(self.resolve(f.type, pkg, env))
                    if isinstance(inner, RecordT):
                        fields.update(inner.fields)
                        optional |= inner.optional
                    continue
                fields[f.name] = self.resolve(f.type, pkg, env)
                if f.optional or f.default is not None:
                    optional.add(f.name)
            return RecordT(fields, optional)
        if k == "TFn":
            ps = [(self.resolve(p, pkg, env), True, False) for p in t.params]
            ret = self.resolve(t.ret, pkg, env) if t.ret is not None else VOID
            return FnT(ps, ret, self.resolve(t.err, pkg, env) if t.err is not None else None)
        if k == "TUnion":
            ts = [self.resolve(x, pkg, env) for x in t.types]
            non_null = [x for x in ts if x != NULL]
            if len(non_null) == 1 and len(ts) == 2:
                return OptT(non_null[0])
            return UnionT(ts)
        if k == "TInter":
            ts = [strip(self.resolve(x, pkg, env)) for x in t.types]
            if all(isinstance(x, RecordT) for x in ts):
                fields = {}
                for x in ts:
                    fields.update(x.fields)
                return RecordT(fields)
            return ANY
        return ANY

    def named(self, t, pkg, env, exported_only=False):
        tc = getattr(pkg, "_tc", None)
        if tc is None:
            return ANY
        if exported_only and t.name not in pkg.exports and (t.name in tc["types"] or t.name in tc["enums"]):
            self.err(
                "E002",
                t.line,
                f"{t.qual}.{t.name} is not defined",
                "It is private to its package. Only names with `export` are visible.",
                f"Add `export` to {t.name} in its package.",
            )
            return ANY
        if t.name in tc["types"]:
            decl = tc["types"][t.name]
            args = []
            for a in t.args:
                if a.kind == "TLit":
                    args.append(a.value)
                elif a.kind == "TUnit":
                    args.append(ANY)
                else:
                    args.append(self.resolve(a, self.pkg, env))
            return NamedT(self, decl, pkg, args)
        if t.name in tc["enums"]:
            return EnumT(tc["enums"][t.name], pkg)
        return ANY

    def signature(self, f, pkg):
        if id(f) in self.sigs:
            return self.sigs[id(f)]
        env = {p.name: TypeVarT(p.name) for p in (f.tparams or [])}
        params = []
        for p in f.params:
            pt = self.resolve(p.type, pkg, env)
            if p.rest:
                params.append((stream_elem(pt) if isinstance(pt, ListT) else ANY, False, True))
            else:
                params.append((OptT(pt) if p.optional else pt, not (p.optional or p.default is not None), False))
        ret = self.resolve(f.ret, pkg, env) if f.ret is not None else None
        err = self.resolve(f.err, pkg, env) if f.err is not None else None
        sig = FnT(params, ret, err, tparams=[p.name for p in (f.tparams or [])], gen=f.is_gen, name=f.name, decl=f, pkg=pkg)
        self.sigs[id(f)] = sig
        return sig

    def signature_in(self, f, pkg, env):
        """The signature with the type parameters bound to `env`."""
        params = []
        for p in f.params:
            pt = self.resolve(p.type, pkg, env)
            if p.rest:
                params.append((stream_elem(pt) if isinstance(pt, ListT) else ANY, False, True))
            else:
                params.append((OptT(pt) if p.optional else pt, not (p.optional or p.default is not None), False))
        ret = self.resolve(f.ret, pkg, env) if f.ret is not None else None
        err = self.resolve(f.err, pkg, env) if f.err is not None else None
        return FnT(params, ret, err, gen=f.is_gen, name=f.name, decl=f, pkg=pkg)

    # ---- assignability
    def assign(self, src, dst):
        """Raise Mismatch when a value of type src cannot go where dst is needed."""
        if is_any(src) or is_any(dst):
            return
        if isinstance(src, ResultT) and not isinstance(dst, ResultT):
            raise Mismatch("E006", f"this value is {src.show()}, and it can fail")
        if isinstance(dst, TypeVarT) or isinstance(src, TypeVarT):
            if isinstance(dst, TypeVarT) and isinstance(src, TypeVarT) and dst.name == src.name:
                return
            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
        if isinstance(dst, OptT):
            if src == NULL:
                return
            return self.assign(src.inner if isinstance(src, OptT) else src, dst.inner)
        if isinstance(src, OptT):
            raise Mismatch("E005", f"this value is {src.show()} and can be null. Check it with `is null` first")
        if src == NULL:
            if dst == NULL:
                return
            raise Mismatch("E005", f"null cannot be {dst.show()}. Only an optional type like {dst.show()}? can hold null")
        if isinstance(dst, NamedT) and isinstance(src, NamedT) and dst.decl is src.decl:
            if len(dst.args) == len(src.args):
                for a, b in zip(src.args, dst.args, strict=True):
                    if is_any(a) or is_any(b):
                        continue
                    if isinstance(a, TypeVarT) or isinstance(b, TypeVarT):
                        if not (isinstance(a, TypeVarT) and isinstance(b, TypeVarT) and a.name == b.name):
                            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
                        continue
                    if isinstance(a, T) and isinstance(b, T):
                        self.assign(a, b)
                    elif a != b:
                        raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
            return
        if isinstance(dst, ResultT):
            if isinstance(src, ResultT):
                self.assign(src.ok, dst.ok)
                return
            try:
                return self.assign(src, dst.ok)
            except Mismatch:
                return self.assign(src, dst.err)
        s, d = strip(src), strip(dst)
        if is_any(s) or is_any(d):
            return
        if isinstance(d, IntT):
            if isinstance(s, IntT):
                return
            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
        if isinstance(d, FloatT):
            if not isinstance(s, FloatT):
                raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
            if s.dims != d.dims:
                if s.dims and d.dims:
                    raise Mismatch("E012", f"expected {dst.show()}, got {src.show()}")
                raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
            return
        if isinstance(d, Prim):
            if s == d:
                return
            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
        if isinstance(d, ListT):
            if isinstance(s, ListT):
                if s.size is not None and d.size is not None and s.size != d.size:
                    raise Mismatch("E005", f"array shapes do not match: expected {dst.show()}, got {src.show()}")
                try:
                    return self.assign(s.elem, d.elem)
                except Mismatch as m:
                    if s.size is not None or d.size is not None:
                        raise Mismatch(m.code, f"expected {dst.show()}, got {src.show()}") from None
                    raise
            raise Mismatch("E005", f"expected a list {dst.show()}, got {src.show()}")
        if isinstance(d, StreamT):
            if isinstance(s, (StreamT, ListT)):
                return self.assign(s.elem, d.elem)
            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
        if isinstance(d, RecordT):
            if not isinstance(s, RecordT):
                raise Mismatch("E005", f"expected a record {dst.show()}, got {src.show()}")
            for name, ft in d.fields.items():
                if name not in s.fields:
                    if name in d.optional:
                        continue
                    raise Mismatch("E005", f"the field {name} is missing. Expected {dst.show()}")
                try:
                    self.assign(s.fields[name], ft)
                except Mismatch as m:
                    raise Mismatch(m.code, f"field {name}: {m.msg}") from None
            return
        if isinstance(d, EnumT):
            if isinstance(s, EnumT) and s.decl is d.decl:
                return
            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
        if isinstance(d, ErrorEnumT):
            if isinstance(s, ErrorEnumT) and s.name == d.name:
                return
            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
        if isinstance(d, FnT):
            if isinstance(s, (FnT, OverloadT)):
                return
            raise Mismatch("E005", f"expected a function, got {src.show()}")
        if isinstance(d, HandleT):
            if not isinstance(s, HandleT) or s.name != d.name:
                raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
            try:  # a handle is shared, so its value type must match both ways
                self.assign(s.arg, d.arg)
                self.assign(d.arg, s.arg)
            except Mismatch:
                raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}") from None
            return
        if isinstance(s, HandleT):
            raise Mismatch("E005", f"expected {dst.show()}, got {src.show()}")
        return

    def can_assign(self, src, dst):
        try:
            self.assign(src, dst)
            return True
        except Mismatch:
            return False

    def check_assign(self, src, dst, line, where=""):
        try:
            self.assign(src, dst)
        except Mismatch as m:
            self.mismatch(line, m, where)

    def join(self, types, line, what):
        """One type for the items of a list or the values of a loop."""
        cur = None
        for t in types:
            if cur is None or is_any(cur):
                cur = t
                continue
            if self.can_assign(t, cur):
                continue
            if self.can_assign(cur, t):
                cur = t
                continue
            code = "E010" if {type(strip(cur)), type(strip(t))} == {IntT, FloatT} else "E005"
            self.err(
                code, line, f"{what} mixes {cur.show()} and {t.show()}", "All items must have one type.", "Make the items the same type."
            )
            return ANY
        return cur if cur is not None else ANY

    # ---- functions
    def check_fn_body(self, f, pkg, g, env=None):
        """Check a body. A generic body is checked loosely here, and fully for each concrete use (instantiate)."""
        saved_level, self.loop_level = self.loop_level, 0  # a body is checked on its own, even when a loop calls it
        try:
            self.fn_body(f, pkg, g, env)
        finally:
            self.loop_level = saved_level

    def fn_body(self, f, pkg, g, env):
        if f.tparams and env is None:
            env = {tp.name: ANY for tp in f.tparams}
        sig = self.signature_in(f, pkg, env) if env is not None else self.signature(f, pkg)
        sc = g.child()
        for p, (pt, _req, rest) in zip(f.params, sig.params, strict=True):
            self.bind(p.pat, ListT(pt) if rest else pt, sc, p.line)
            if p.default is not None:
                self.check_assign(self.expr(p.default, sc, Fn()), pt, p.line, f" (the default of {f.name})")
        ctx = Fn(ret=sig.ret, err=sig.err, gen=f.is_gen)
        self.block(f.body, sc, ctx, loop=False, new=False)

    def call_fn(self, sig, args, arg_nodes, line, sc, ctx, name="this function", expect=None):
        """Check a call and give its result type."""
        if isinstance(sig, OverloadT):
            for cand in sig.fns:
                saved, self.trial = self.trial, []
                try:
                    r = self.call_fn(cand, args, arg_nodes, line, sc, ctx, name)
                    ok = not self.trial
                finally:
                    self.trial = saved
                if ok:
                    return r
            self.err(
                "E005",
                line,
                f"no version of {name} takes ({', '.join(a.show() for a in args)})",
                "Each version needs other input types.",
                "Change the inputs to fit one version.",
            )
            return ANY
        if not isinstance(sig, FnT):
            return ANY
        spread = any(n.kind == "Spread" for n in arg_nodes)
        required = sum(1 for p in sig.params if p[1])
        has_rest = any(p[2] for p in sig.params)
        if not spread and (len(args) < required or (len(args) > len(sig.params) and not has_rest)):
            want = f"{required}" if required == len(sig.params) else f"{required} to {len(sig.params)}"
            self.err(
                "E005",
                line,
                f"{name} takes {want} input(s), but gets {len(args)}",
                "The number of inputs must match.",
                "Add or remove inputs.",
            )
            return self.result_of(sig, {})
        binds = {}
        for i, (a, n) in enumerate(zip(args, arg_nodes, strict=True)):
            if n.kind == "Spread":
                continue
            if i < len(sig.params):
                pt = sig.params[i][0]
            elif has_rest:
                pt = sig.params[-1][0]
            else:
                break
            if sig.tparams:
                self.unify(pt, a, binds)
                pt = self.subst(pt, binds)
            self.check_assign(a, pt, n.line, f" (input {i + 1} of {name})")
        if sig.tparams and expect is not None and not is_any(expect) and sig.ret is not None:
            self.unify(sig.ret, expect, binds)  # board.open and queue.ring take T from `let x: Board<T> = ...`
        if getattr(sig, "needs_type", False) and any(tp not in binds for tp in sig.tparams):
            kind = sig.ret.name if isinstance(sig.ret, HandleT) else "value"
            self.err(
                "E047",
                line,
                f"{name} needs the type of its values",
                f"A {kind} keeps values of one type. The checker takes it from the declared type.",
                f"Write the type, for example: let x: {kind}<int> = {name}(...)",
            )
        if sig.tparams and sig.decl is not None and sig.decl.body is not None:
            self.instantiate(sig, binds)
        return self.result_of(sig, binds)

    def instantiate(self, sig, binds):
        """Check a generic body with its type parameters bound, like a template."""
        env = {name: binds.get(name, ANY) for name in sig.tparams}
        env = {k: (v if isinstance(v, T) else ANY) for k, v in env.items()}
        key = (id(sig.decl), tuple(sorted((k, v.show()) for k, v in env.items())))
        if key in self.instances or all(is_any(v) for v in env.values()) or self.trial is not None:
            return
        self.instances.add(key)
        saved = (self.file, self.pkg, self.note, self.globals)
        self.pkg = sig.pkg
        self.file = next((p for p, prog in sig.pkg.files if sig.decl in prog.items), self.file)
        self.note = " (when " + ", ".join(f"{k} is {v.show()}" for k, v in env.items()) + ")"
        self.globals = sig.pkg._tc.get("scope", self.globals)
        try:
            self.check_fn_body(sig.decl, sig.pkg, self.globals, env)
        finally:
            self.file, self.pkg, self.note, self.globals = saved

    def result_of(self, sig, binds):
        ret = self.subst(sig.ret, binds) if sig.ret is not None else (VOID if sig.name else ANY)
        if sig.gen:
            return StreamT(ret)
        if sig.err is not None:
            return ResultT(ret, self.subst(sig.err, binds))
        return ret

    def unify(self, pt, at, binds):
        if isinstance(pt, TypeVarT):
            if pt.name not in binds and not is_any(at):
                binds[pt.name] = at
            return
        if isinstance(pt, NamedT) and isinstance(at, NamedT) and pt.decl is at.decl:
            for pa, aa in zip(pt.args, at.args, strict=False):
                if isinstance(pa, TypeVarT) and pa.name not in binds:
                    binds[pa.name] = aa
                elif isinstance(pa, T) and isinstance(aa, T):
                    self.unify(pa, aa, binds)
            return
        if isinstance(pt, HandleT) and isinstance(at, HandleT) and pt.name == at.name:
            self.unify(pt.arg, at.arg, binds)
            return
        if isinstance(pt, (ListT, StreamT)) and isinstance(strip(at), (ListT, StreamT)):
            self.unify(pt.elem, strip(at).elem, binds)
        elif isinstance(pt, OptT):
            self.unify(pt.inner, at.inner if isinstance(at, OptT) else at, binds)
        elif isinstance(pt, FnT) and isinstance(at, FnT):
            if pt.ret is not None and at.ret is not None:
                self.unify(pt.ret, at.ret, binds)

    def subst(self, t, binds):
        if not binds or t is None:
            return t
        if isinstance(t, TypeVarT):
            return binds.get(t.name, ANY)
        if isinstance(t, ListT):
            return ListT(self.subst(t.elem, binds))
        if isinstance(t, StreamT):
            return StreamT(self.subst(t.elem, binds))
        if isinstance(t, OptT):
            return OptT(self.subst(t.inner, binds))
        if isinstance(t, HandleT):
            return HandleT(t.name, self.subst(t.arg, binds))
        if isinstance(t, ResultT):
            return ResultT(self.subst(t.ok, binds), self.subst(t.err, binds))
        if isinstance(t, RecordT):
            return RecordT({k: self.subst(v, binds) for k, v in t.fields.items()}, t.optional)
        if isinstance(t, NamedT) and any(isinstance(a, TypeVarT) for a in t.args):
            args = [binds.get(a.name, ANY) if isinstance(a, TypeVarT) else a for a in t.args]
            return NamedT(self, t.decl, t.pkg, args)
        return t

    # ---- patterns
    def bind(self, pat, t, sc, line):
        if pat is None:
            return
        k = pat.kind
        if k == "PName":
            sc.set(pat.name, t)
            self.types_at[(self.file, line, pat.name)] = t
        elif k == "PRecord":
            s = strip(t)
            for f in pat.fields:
                if f.kind == "PRest":
                    if isinstance(s, RecordT):  # the fields that were not taken by name
                        taken = {g.key for g in pat.fields if g.kind != "PRest"}
                        sc.set(f.name, RecordT({k: v for k, v in s.fields.items() if k not in taken}))
                    else:
                        sc.set(f.name, ANY)
                    continue
                ft = s.fields.get(f.key, ANY) if isinstance(s, RecordT) else ANY
                if isinstance(s, RecordT) and f.key not in s.fields and f.default is None:
                    self.err(
                        "E005",
                        line,
                        f"{t.show()} has no field {f.key}",
                        "Destructuring takes fields by name.",
                        "Use a field name of the record.",
                    )
                self.bind(f.pat, ft, sc, line)
        elif k == "PList":
            el = stream_elem(t)
            for e in pat.elems:
                if e.kind == "PRest":
                    sc.set(e.name, ListT(el))
                else:
                    self.bind(e.pat, el, sc, line)
        else:
            for n in getattr(pat, "__dict__", {}).values():
                if hasattr(n, "kind") and n.kind == "PName":
                    sc.set(n.name, ANY)

    # ---- statements
    def block(self, block, sc, ctx, loop, new=True):
        s = sc.child() if new else sc
        for st in block.stmts:
            self.stmt(st, s, ctx, loop)
        return s

    def leaves(self, block):
        if not block.stmts:
            return False
        last = block.stmts[-1]
        if last.kind in ("Return", "Exit", "Skip", "Stop"):
            return True
        if last.kind == "If" and last.els is not None:
            els_leaves = self.leaves_if(last.els) if last.els.kind == "If" else self.leaves(last.els)
            return self.leaves(last.then) and els_leaves
        return False

    def leaves_if(self, s):
        if s.els is None:
            return False
        els = self.leaves_if(s.els) if s.els.kind == "If" else self.leaves(s.els)
        return self.leaves(s.then) and els

    def stmt(self, s, sc, ctx, loop):
        k = s.kind
        if k == "Let":
            want = self.resolve(s.type, self.pkg) if s.type is not None else None
            vt = self.expr(s.value, sc, ctx, expect=want)
            if want is not None:
                self.check_assign(vt, want, s.line, "")
                vt = want
            elif s.mut:
                vt = unsized(vt)  # a changeable list can change its length
            self.bind(s.pat, vt, sc, s.line)
            if s.mut and s.pat.kind == "PName":
                sc.levels[s.pat.name] = self.loop_level
        elif k == "Assign":
            target = self.expr(s.target, sc, ctx, assign_target=True)
            vt = self.expr(s.value, sc, ctx, expect=target)
            if s.op == "=":
                self.check_assign(vt, target, s.line, "")
                if s.target.kind == "Name":
                    self.grows_in_loop(s.target.name, vt, sc, s.line)
            else:
                r = self.binop(s.op[:-1], target, vt, s.line)
                self.check_assign(r, target, s.line, "")
        elif k == "If":
            self.if_stmt(s, sc, ctx, loop)
        elif k == "ExprStmt":
            t = self.expr(s.expr, sc, ctx)
            if isinstance(t, ResultT):
                self.err(
                    "E006",
                    s.line,
                    f"the result {t.show()} is not checked",
                    "An error here would pass in silence.",
                    'Add `or exit "message"`, `or return`, or check it with `is`.',
                )
        elif k == "For":
            self.for_loop(s, sc, ctx, as_value=False)
        elif k == "Return":
            vt = self.expr(s.value, sc, ctx, expect=ctx.ret) if s.value is not None else VOID
            self.check_return(vt, ctx, s.line)
        elif k == "Yield":
            vt = self.expr(s.value, sc, ctx)
            if ctx.__dict__.get("sink") is not None:
                ctx.sink.append(vt)
            elif ctx.gen and ctx.ret is not None:
                self.check_assign(vt, ctx.ret, s.line, " (this generator yields this type)")
        elif k == "Defer":
            self.expr(s.expr, sc, ctx)
        elif k == "Exit":
            if s.value is not None:
                self.expr(s.value, sc, ctx)
        elif k in ("Skip", "Stop", "Use", "FnDecl", "TypeDecl", "EnumDecl"):
            pass
        else:
            self.expr(s, sc, ctx)

    def check_return(self, vt, ctx, line):
        if ctx.lam:
            ctx.returns.append(vt)
            return
        if ctx.gen:
            return
        if ctx.ret is None:
            return
        if self.can_assign(vt, ctx.ret):
            return
        if ctx.err is not None:
            if self.can_assign(vt, ctx.err):
                return
            if isinstance(vt, ResultT) and self.can_assign(vt.ok, ctx.ret) and self.can_assign(vt.err, ctx.err):
                return
        try:
            self.assign(vt, ctx.ret)
        except Mismatch as m:
            gives = ctx.ret.show() + (f" or {ctx.err.show()}" if ctx.err is not None else "")
            self.err(
                m.code,
                line,
                f"this returns {vt.show()}, but the function gives {gives}",
                "A return value must have the result type of the function.",
                "Change the value or the result type.",
            )

    def narrowing(self, cond, sc):
        """What an `is` test tells about a name: (name, type when true, type when false)."""
        if cond.kind != "Is" or cond.value.kind != "Name":
            return None
        name = cond.value.name
        cur = sc.find(name)
        if cur is None:
            return None
        tg = cond.target
        if tg.kind == "IsNull":
            return name, NULL, cur.inner if isinstance(cur, OptT) else cur
        if tg.kind == "IsVariant" and isinstance(cur, ResultT) and isinstance(cur.err, EnumT) and cur.err.decl.name == tg.enum:
            handled = cur.handled | {tg.variant}
            every = {v.name for v in cur.err.decl.variants}
            no = cur.ok if every <= handled else ResultT(cur.ok, cur.err, handled)
            return name, cur.err, no
        if tg.kind == "IsType":
            if tg.type in ERROR_ENUMS:
                yes = ErrorEnumT(tg.type)
            else:
                ref = sc.find(tg.type)
                yes = ref.t if isinstance(ref, TypeRefT) else (EnumT(ref.decl, ref.pkg) if isinstance(ref, EnumRefT) else ANY)
                if is_any(yes) and ref is None:  # a built-in type such as int or text
                    from .parser import N

                    yes = self.resolve(N("TName", cond.line, name=tg.type, qual=None, args=[]), self.pkg)
            no = cur.ok if isinstance(cur, ResultT) else cur
            if isinstance(cur, UnionT) and not is_any(yes):
                rest = [t for t in cur.types if not self.can_assign(t, yes)]
                no = rest[0] if len(rest) == 1 else (UnionT(rest) if rest else no)  # after `is int`, an int | text is text
            if isinstance(cur, ResultT):
                yes = cur.err if is_any(yes) else yes
            return name, yes, no
        return None

    def if_stmt(self, s, sc, ctx, loop):
        cond_sc = sc.child()
        ct = self.expr(s.cond, cond_sc, ctx)
        self.need_bool(ct, s.cond.line, "an if test")
        nar = self.narrowing(s.cond, sc)
        then_sc = cond_sc.child()
        if nar:
            then_sc.set(nar[0], nar[1])
        self.block(s.then, then_sc, ctx, loop, new=False)
        els_sc = sc.child()
        if nar:
            els_sc.set(nar[0], nar[2])
        if s.els is not None:
            if s.els.kind == "If":
                self.if_stmt(s.els, els_sc, ctx, loop)
            else:
                self.block(s.els, els_sc, ctx, loop, new=False)
        if nar and self.leaves(s.then):
            sc.set(nar[0], nar[2])  # after `if x is null { return }`, x is not null

    def grows_in_loop(self, name, vt, sc, line):
        """W003 (S-MEM-23): a loop gives an older `let mut` a new list or record each round. The region keeps each one."""
        scope = sc
        while scope is not None and name not in scope.vars:
            scope = scope.parent
        made = scope.levels.get(name) if scope is not None else None
        st = strip(vt)
        if made is None or self.loop_level <= made or self.trial is not None:
            return
        if not isinstance(st, (ListT, RecordT)):
            return
        declared = scope.vars.get(name, vt)
        if fixed_size(st):
            ring = f"let r: Ring<{declared.show()}> = queue.ring(n)"
            fix = f"Keep only the last values: {ring}, then queue.push(r, value). Or move {name} into the loop."
        else:
            fix = f"Collect the values with `for ... yield` instead. Or move {name} into the loop."
        self.warnings.append(
            CompileError(
                "W003",
                line,
                f"each round of this loop keeps a new value of {name} in memory",
                f"{name} was made outside the loop. A region frees nothing before its block ends, so every old value stays.",
                fix,
                None,
                self.file,
            )
        )

    def need_bool(self, t, line, what):
        if is_any(t) or t == BOOL:
            return
        if isinstance(t, ResultT):
            self.err("E006", line, f"{what} uses a result that can fail", "Check the error first.", "Add `or` or `is`.")
            return
        self.err(
            "E005",
            line,
            f"{what} needs a bool, but this is {t.show()}",
            "PRPL does not treat numbers or text as true or false.",
            'Compare it, like `n > 0` or `name != ""`.',
        )

    def for_loop(self, e, sc, ctx, as_value):
        inner = sc.child()
        if e.form == "each":
            it = self.expr(e.iter, sc, ctx)
            if isinstance(it, ResultT):
                self.err(
                    "E006", e.line, f"the loop walks {it.show()}, which can fail", "Check the error first.", "Add `or` before the loop."
                )
            elif isinstance(it, OptT):
                self.err(
                    "E005",
                    e.line,
                    f"the loop walks {it.show()}, which can be null",
                    "Check it with `is null` first.",
                    "Add a check before the loop.",
                )
            self.bind(e.pat, stream_elem(it), inner, e.line)
        elif e.form == "cond":
            self.need_bool(self.expr(e.cond, sc, ctx), e.line, "a for test")
        c2 = Fn(ret=ctx.ret, err=ctx.err, gen=ctx.gen, lam=ctx.lam)
        c2.returns = ctx.returns
        c2.test = getattr(ctx, "test", None)
        c2.sink = [] if as_value else ctx.__dict__.get("sink")
        self.loop_level += 1
        try:
            self.block(e.body, inner, c2, loop=True, new=False)
        finally:
            self.loop_level -= 1
        if as_value:
            return ListT(self.join(c2.sink, e.line, "this loop"))
        return VOID

    # ---- expressions
    def expr(self, e, sc, ctx, expect=None, assign_target=False):
        t = self._expr(e, sc, ctx, expect, assign_target)
        return t if t is not None else ANY

    def _expr(self, e, sc, ctx, expect, assign_target):
        k = e.kind
        if k == "Num":
            if e.unit is not None:
                return FloatT("float", e.unit)
            return FloatT() if isinstance(e.value, float) else INT
        if k == "Str":
            for p in e.parts:
                if hasattr(p, "kind"):
                    self.expr(p, sc, ctx)
            return TEXT
        if k == "Bool":
            return BOOL
        if k == "Null":
            return NULL
        if k == "Name":
            t = sc.find(e.name)
            if t is None:
                return ANY
            if isinstance(t, TypeRefT):
                return t
            return t
        if k == "List":
            items = []
            for el in e.elems:
                if el.kind == "Spread":
                    items.append(stream_elem(self.expr(el.value, sc, ctx)))
                else:
                    items.append(self.expr(el, sc, ctx, expect=stream_elem(expect) if expect is not None else None))
            spread = any(el.kind == "Spread" for el in e.elems)
            return ListT(self.join(items, e.line, "this list"), None if spread else len(e.elems))
        if k == "Record":
            want = strip(expect) if expect is not None else None
            fields = {}
            for f in e.fields:
                if f.kind == "Spread":
                    st = strip(self.expr(f.value, sc, ctx, expect=expect))
                    if isinstance(st, RecordT):
                        fields.update(st.fields)
                    elif expect is None:
                        return ANY
                    continue
                fw = want.fields.get(f.key) if isinstance(want, RecordT) else None
                fields[f.key] = self.expr(f.value, sc, ctx, expect=fw)
            return RecordT(fields)
        if k == "Field":
            return self.field(e, sc, ctx)
        if k == "Index":
            return self.index(e, sc, ctx)
        if k == "Call":
            return self.call(e, sc, ctx, expect)
        if k == "Bin":
            return self.bin(e, sc, ctx)
        if k == "Range":
            for side in (e.left, e.right):
                self.need_int(self.expr(side, sc, ctx), e.line, "a range `..`")
            return ListT(INT)
        if k == "Unary":
            vt = self.expr(e.value, sc, ctx)
            if e.op == "!":
                self.need_bool(vt, e.line, "`!`")
                return BOOL
            if not is_any(vt) and not is_num(vt):
                self.err("E005", e.line, f"`-` needs a number, but this is {vt.show()}", "Only numbers have a sign.", "Remove the `-`.")
            return vt
        if k == "As":
            vt = self.expr(e.value, sc, ctx)
            target = self.resolve(e.type, self.pkg)
            if isinstance(vt, ResultT):  # `as` passes an earlier error through (typ_as_passes_error)
                return ResultT(target, UnionT([vt.err, ErrorEnumT("ValidationError")]))
            return ResultT(target, ErrorEnumT("ValidationError"))
        if k == "Or":
            return self.or_expr(e, sc, ctx, expect)
        if k == "Is":
            vt = self.expr(e.value, sc, ctx)
            if e.target.kind == "IsVariant":
                self.bind_variant(e, vt, sc)
            return BOOL
        if k == "Lambda":
            return self.lam(e, sc, ctx, expect)
        if k == "For":
            return self.for_loop(e, sc, ctx, as_value=getattr(e, "as_value", True))
        if k == "Spread":
            return self.expr(e.value, sc, ctx)
        if k == "If":
            self.if_stmt(e, sc, ctx, False)
            return VOID
        for v in e.__dict__.values():
            if hasattr(v, "kind") and v.kind not in ("TName",):
                self.expr(v, sc, ctx)
        return ANY

    def bind_variant(self, e, vt, sc):
        tg = e.target
        ref = sc.find(tg.enum)
        payload = []
        if tg.enum in BUILTIN_VARIANTS:
            choices = BUILTIN_VARIANTS[tg.enum]
            if tg.variant not in choices:
                self.err(
                    "E005",
                    e.line,
                    f"{tg.enum} has no choice {tg.variant}",
                    f"{tg.enum} has: {', '.join(choices)}.",
                    "Use one of its choices.",
                )
            payload = choices.get(tg.variant, [])
        elif isinstance(ref, EnumRefT):
            v = next((x for x in ref.decl.variants if x.name == tg.variant), None)
            if v is None:
                self.err("E005", e.line, f"{tg.enum} has no choice {tg.variant}", "The enum lists its choices.", "Use one of its choices.")
            else:
                payload = [self.resolve(t, ref.pkg) for t in v.types]
        for i, b in enumerate(tg.binds):
            self.bind(b, payload[i] if i < len(payload) else ANY, sc, e.line)

    def or_expr(self, e, sc, ctx, expect):
        vt = self.expr(e.value, sc, ctx, expect=expect)
        if isinstance(vt, ResultT):
            base = vt.ok
        elif isinstance(vt, OptT):
            base = vt.inner
        else:
            base = vt
        if e.alts and isinstance(vt, ResultT) and isinstance(vt.err, EnumT) and self.pkg.level >= 2 and self.trial is None:
            # S-ERR-6: a default that hides a typed error
            self.warnings.append(
                CompileError(
                    "W001",
                    e.line,
                    f"the default after `or` hides the error {vt.err.show()}",
                    "A typed error says what went wrong. A default throws that away.",
                    "Check it with `is`, or use `or return` to pass it on.",
                    None,
                    self.file,
                )
            )
        for a in e.alts:
            at = self.expr(a, sc, ctx, expect=base)
            if not is_any(base):
                try:
                    self.assign(at, base)
                except Mismatch as m:
                    self.err(
                        m.code if m.code != "E006" else "E005",
                        a.line,
                        f"the value after `or` is {at.show()}, but the value before it is {base.show()}",
                        "Both sides of `or` give one value, so they need one type.",
                        "Use a default of the same type.",
                    )
            base = at if is_any(base) else base
        act = e.action
        if act is not None and getattr(act, "value", None) is not None:
            av = self.expr(act.value, sc, ctx)
            if act.kind == "Return":
                self.check_return(av, ctx, act.line)
        return base

    def lam(self, e, sc, ctx, expect):
        exp = expect if isinstance(expect, FnT) else None
        inner = sc.child()
        params = []
        for i, p in enumerate(e.params):
            if getattr(p, "type", None) is not None:
                pt = self.resolve(p.type, self.pkg)
            elif exp is not None and i < len(exp.params):
                pt = exp.params[i][0]
            else:
                pt = ANY
            self.bind(p.pat, pt, inner, p.line)
            params.append((pt, True, False))
        c2 = Fn(lam=True)
        c2.test = getattr(ctx, "test", None)
        if e.body.kind == "Block":
            self.block(e.body, inner, c2, loop=False, new=False)
            ret = c2.returns[0] if c2.returns else VOID
        else:
            ret = self.expr(e.body, inner, c2)
        return FnT(params, ret)

    def field(self, e, sc, ctx):
        base = e.value
        if base.kind == "Name":
            ref = sc.find(base.name)
            if isinstance(ref, EnumRefT):
                v = next((x for x in ref.decl.variants if x.name == e.name), None)
                if v is None:
                    self.err(
                        "E005", e.line, f"{base.name} has no choice {e.name}", "The enum lists its choices.", "Use one of its choices."
                    )
                    return ANY
                et = EnumT(ref.decl, ref.pkg)
                if v.types:
                    return FnT([(self.resolve(t, ref.pkg), True, False) for t in v.types], et, name=f"{base.name}.{e.name}")
                return et
            if isinstance(ref, ModuleT):
                return self.member(ref, e.name, e.line, base.name)
        vt = self.expr(base, sc, ctx)
        return self.field_of(vt, e.name, e.line)

    def member(self, mod, name, line, alias):
        if mod.std is not None:
            sigs = std_signatures()
            members = sigs.get(mod.std, {})
            if name not in members:
                self.err(
                    "E002", line, f"{alias}.{name} is not defined", f"{mod.std} has: {', '.join(sorted(members))}.", "Check the spelling."
                )
                return ANY
            return members[name]
        pkg = mod.pkg
        tc = getattr(pkg, "_tc", None)
        if tc is None:
            return ANY
        if name not in pkg.exports:
            exists = name in tc["fns"] or name in tc["types"] or name in tc["enums"]
            why = "It is private to its package. Only names with `export` are visible." if exists else "The package has no such name."
            self.err(
                "E002",
                line,
                f"{alias}.{name} is not defined",
                why,
                f"Add `export` to {name} in its package." if exists else "Check the spelling.",
            )
            return ANY
        if name in tc["fns"]:
            sigs = [self.signature(f, pkg) for f in tc["fns"][name]]
            return sigs[0] if len(sigs) == 1 else OverloadT(sigs)
        if name in tc["enums"]:
            return EnumRefT(tc["enums"][name], pkg)
        if name in tc["types"]:
            return TypeRefT(NamedT(self, tc["types"][name], pkg, []))
        done = tc.get("scope")  # an exported let: packages are checked after the packages they use
        found = done.find(name) if done is not None else None
        return found if found is not None else ANY

    def field_of(self, vt, name, line):
        if is_any(vt):
            return ANY
        if isinstance(vt, ResultT):
            self.err("E006", line, f"`.{name}` reads a result that can fail ({vt.show()})", "Check the error first.", "Add `or` or `is`.")
            return ANY
        if isinstance(vt, OptT):
            self.err(
                "E005",
                line,
                f"`.{name}` reads {vt.show()}, which can be null",
                "Check it with `is null` first.",
                "Add a check, or use `or` for a default.",
            )
            return ANY
        if isinstance(vt, ErrorEnumT):
            if name == "message" or (name == "path" and vt.name == "ValidationError"):
                return TEXT
            self.err(
                "E005",
                line,
                f"{vt.show()} has no field {name}",
                "A built-in error has `message`. ValidationError also has `path`.",
                "Use .message, or check the choice with `is`.",
            )
            return ANY
        s = strip(vt)
        if isinstance(s, RecordT):
            if name in s.fields:
                return s.fields[name]
            self.err(
                "E005",
                line,
                f"{vt.show()} has no field {name}",
                "A record only has the fields of its type.",
                f"Use one of: {', '.join(s.fields) or 'no fields'}.",
            )
            return ANY
        if isinstance(s, (IntT, FloatT, Prim)):
            self.err("E005", line, f"{vt.show()} has no field {name}", "Only records have fields.", "Remove `.{name}`.")
            return ANY
        return ANY

    def index(self, e, sc, ctx):
        vt = self.expr(e.value, sc, ctx)
        for i in e.items:
            if i.kind == "Slice":
                for part in (i.lo, i.hi):
                    if part is not None:
                        pt = self.expr(part, sc, ctx)
                        if not is_any(pt) and not isinstance(strip(pt), IntT):
                            self.err(
                                "E005", e.line, f"a slice bound must be int, not {pt.show()}", "Positions are whole numbers.", "Use an int."
                            )
            else:
                it = self.expr(i, sc, ctx)
                s = strip(vt)
                if isinstance(s, (ListT, StreamT)) or s == TEXT:
                    if not is_any(it) and not isinstance(strip(it), IntT):
                        self.err("E005", e.line, f"a position must be int, not {it.show()}", "Positions are whole numbers.", "Use an int.")
        if isinstance(vt, ResultT):
            self.err("E006", e.line, f"this indexes a result that can fail ({vt.show()})", "Check the error first.", "Add `or` or `is`.")
            return ANY
        if isinstance(vt, OptT):
            self.err("E005", e.line, f"this indexes {vt.show()}, which can be null", "Check it with `is null` first.", "Add a check.")
            return ANY
        s = strip(vt)
        if s == TEXT and len(e.items) == 1:
            return TEXT
        if isinstance(s, ListT):
            return self.index_axes(s, e)
        return ANY

    def index_axes(self, t, e):
        """S-TYP-34: one position per axis. An int picks one item. A slice keeps the axis."""
        dims, base = shape_of(t)
        if len(e.items) > len(dims):
            self.err(
                "E005",
                e.line,
                f"{t.show()} has {len(dims)} axes, but this uses {len(e.items)} positions",
                "Give one position for each axis, or fewer.",
                "Remove the extra positions.",
            )
            return ANY
        kept = []
        for i, item in enumerate(e.items):
            if item.kind == "Slice":
                whole = item.lo is None and item.hi is None
                kept.append(dims[i] if whole else None)
            elif item.kind == "Num" and isinstance(item.value, int) and dims[i] is not None and not 0 <= item.value < dims[i]:
                self.err(
                    "E005",
                    e.line,
                    f"position {item.value} is outside axis {i + 1} of {t.show()}",
                    f"That axis has {dims[i]} items, at positions 0 to {dims[i] - 1}.",
                    "Use a smaller position.",
                )
        rest = dims[len(e.items) :]
        inner = t
        for _ in e.items:
            inner = strip(inner.elem) if isinstance(inner, ListT) else inner
        return nest(kept + rest, base) if kept or rest else inner

    def call(self, e, sc, ctx, expect):
        fn = e.fn
        test = getattr(ctx, "test", None)
        if test is not None and fn.kind == "Field" and fn.value.kind == "Name" and isinstance(sc.find(fn.value.name), ModuleT):
            mod = sc.find(fn.value.name)
            from .testing import tier_of

            tier = tier_of(test) if test.kind == "Test" else "unit"
            if mod.std == "std/testing" and fn.name == "run" and tier != "e2e":
                self.err(
                    "E043",
                    e.line,
                    "testing.run starts a program, so this test must be marked @e2e",
                    "Tiers say what a test may touch.",
                    "Add @e2e above the test.",
                )
            if mod.std == "std/testing" and fn.name == "tempdir" and tier == "unit":
                self.err(
                    "E043",
                    e.line,
                    "testing.tempdir uses the file system, so this test must be @integration or @e2e",
                    "A unit test touches no files.",
                    "Add @integration above the test.",
                )
        if fn.kind == "Name" and sc.find(fn.name) is None:
            return self.builtin(fn.name, e, sc, ctx, expect)
        ft = self.expr(fn, sc, ctx)
        name = (
            fn.name
            if fn.kind == "Name"
            else (f"{fn.value.name}.{fn.name}" if fn.kind == "Field" and fn.value.kind == "Name" else "this function")
        )
        if isinstance(ft, ResultT):
            self.err("E006", e.line, "this calls a result that can fail", "Check the error first.", "Add `or` or `is`.")
            return ANY
        if isinstance(ft, (FnT, OverloadT)):
            sig = ft.fns[0] if isinstance(ft, OverloadT) else ft
            args = []
            for i, a in enumerate(e.args):
                pexp = sig.params[i][0] if i < len(sig.params) else None
                args.append(self.expr(a.value if a.kind == "Spread" else a, sc, ctx, expect=pexp))
            return self.call_fn(ft, args, e.args, e.line, sc, ctx, name, expect)
        for a in e.args:
            self.expr(a.value if a.kind == "Spread" else a, sc, ctx)
        if isinstance(ft, (IntT, FloatT, Prim, ListT, RecordT, NamedT, EnumT)):
            self.err("E005", e.line, f"{name} is {ft.show()}, not a function", "Only functions can be called.", "Remove the ( ).")
        return ANY

    def matmul(self, a, b, line):
        """matmul(a, b): an n x k array times a k x m array gives an n x m array."""
        sa, sb = strip(a), strip(b)
        if is_any(sa) or is_any(sb):
            return ANY
        (da, ea), (db, eb) = shape_of(sa), shape_of(sb)
        if len(da) != 2 or len(db) != 2:
            self.err(
                "E005",
                line,
                f"matmul needs two 2-axis arrays, not {a.show()} and {b.show()}",
                "matmul multiplies matrices.",
                "Use T[N, M] values.",
            )
            return ANY
        if da[1] is not None and db[0] is not None and da[1] != db[0]:
            self.err(
                "E005",
                line,
                f"matmul shapes do not fit: {a.show()} times {b.show()}",
                "The columns of the left side must match the rows of the right side.",
                "Check the shapes.",
            )
            return ANY
        base = self.binop("*", ea, eb, line)
        return ANY if is_any(base) else nest([da[0], db[1]], base)

    # ---- built-in functions
    def builtin(self, name, e, sc, ctx, expect):
        def arg(i, exp=None):
            if i >= len(e.args):
                return ANY
            a = e.args[i]
            return self.expr(a.value if a.kind == "Spread" else a, sc, ctx, expect=exp)

        n = len(e.args)
        if name == "matmul" and n == 2:
            return self.matmul(arg(0), arg(1), e.line)
        if name in ("map", "filter", "take", "collect", "first", "sort", "sum", "mean", "min", "max", "len"):
            src = arg(0)
            if isinstance(src, ResultT):
                self.err(
                    "E006", e.line, f"{name} reads a result that can fail ({src.show()})", "Check the error first.", "Add `or` or `is`."
                )
                src = ANY
            if isinstance(src, OptT) and name != "len":
                self.err("E005", e.line, f"{name} reads {src.show()}, which can be null", "Check it with `is null` first.", "Add a check.")
                src = ANY
            el = stream_elem(src)
            if name == "map":
                ft = arg(1, FnT([(el, True, False)], ANY))
                return StreamT(ft.ret if isinstance(ft, FnT) and ft.ret is not None else ANY)
            if name == "filter":
                ft = arg(1, FnT([(el, True, False)], BOOL))
                if isinstance(ft, FnT) and ft.ret is not None and not is_any(ft.ret) and ft.ret != BOOL:
                    self.err(
                        "E005",
                        e.line,
                        f"the test of filter gives {ft.ret.show()}, not bool",
                        "filter keeps the values that pass a test.",
                        "Return a comparison, like `n > 2`.",
                    )
                return StreamT(el)
            if name == "take":
                self.need_int(arg(1), e.line, "take")
                return StreamT(el)
            if name == "collect":
                return ListT(el)
            if name == "first":
                return OptT(el)
            if name == "sort":
                return ListT(el)
            if name == "len":
                return INT
            if name in ("sum", "min", "max"):
                if n >= 2:
                    others = [src] + [arg(i) for i in range(1, n)]
                    return self.join(others, e.line, name)
                return el if is_num(el) else ANY
            if name == "mean":
                return FloatT("float", strip(el).dims) if isinstance(strip(el), FloatT) else FLOAT
        if name == "div":
            a, b = arg(0), arg(1)
            for x in (a, b):
                if isinstance(x, ResultT):
                    self.err("E006", e.line, "div reads a result that can fail", "Check the error first.", "Add `or` or `is`.")
                elif not is_any(x) and not isinstance(strip(x), IntT):
                    self.err(
                        "E005", e.line, f"div needs whole numbers, but gets {x.show()}", "div is division for int.", "Use `/` for decimals."
                    )
            return INT
        if name in ("abs",):
            return arg(0)
        if name in ("sqrt",):
            a = arg(0)
            if isinstance(strip(a), IntT):
                self.err(
                    "E010",
                    e.line,
                    "sqrt needs a float, but gets int",
                    "PRPL never mixes whole numbers and decimals by itself.",
                    "Write sqrt(float(n)).",
                )
            return FLOAT if not isinstance(strip(a), FloatT) else FloatT("float", tuple((k, v // 2) for k, v in strip(a).dims))
        if name in ("round", "floor", "int", "now", "now_ms", "sizeof", "offsetof"):
            for i in range(n):
                arg(i)
            return INT
        if name == "float":
            arg(0)
            return FLOAT
        if name in ("upper", "lower"):
            arg(0)
            return TEXT
        if name == "range":
            for i in range(n):
                self.need_int(arg(i), e.line, "range")
            return ListT(INT)
        if name in ("assert", "assume"):
            self.need_bool(arg(0), e.line, name)
            for i in range(1, n):
                arg(i)
            return VOID
        if name == "any":
            if getattr(ctx, "test", None) is None:
                self.err(
                    "E005",
                    e.line,
                    "any() works only in test and prove blocks",
                    "Outside tests, values must be real.",
                    "Give the value directly.",
                )
            elif expect is None:
                self.err(
                    "E005",
                    e.line,
                    "any() needs a declared type",
                    "any() makes a value of the type it must have.",
                    "Write let x: int = any(), or { ...any(), field: value } with a typed let.",
                )
            return expect if expect is not None else ANY
        if name == "env":
            arg(0)
            return OptT(TEXT)
        if name == "read":
            arg(0)
            return ResultT(DataT(), ErrorEnumT("IoError"))
        if name in ("write", "write_csv"):
            for i in range(n):
                arg(i)
            return ResultT(VOID, ErrorEnumT("IoError"))
        if name in ("print", "sleep"):
            for i in range(n):
                arg(i)
            return VOID
        for i in range(n):
            arg(i)
        return ANY

    def need_int(self, t, line, what):
        if is_any(t) or isinstance(strip(t), IntT):
            return
        self.err("E005", line, f"{what} needs an int, but gets {t.show()}", "A count is a whole number.", "Use an int.")

    # ---- operators
    def bin(self, e, sc, ctx):
        op = e.op
        if op in ("&&", "||"):
            lt = self.expr(e.left, sc, ctx)
            self.need_bool(lt, e.line, f"`{op}`")
            rt = self.expr(e.right, sc, ctx)
            self.need_bool(rt, e.line, f"`{op}`")
            return BOOL
        lt = self.expr(e.left, sc, ctx)
        rt = self.expr(e.right, sc, ctx)
        return self.binop(op, lt, rt, e.line, e.right)

    def elementwise(self, op, a, b, lt, rt, line):
        """S-TYP-33: math on each element, with NumPy broadcasting. Known sizes that conflict are E005."""
        da, ea = shape_of(a)
        db, eb = shape_of(b)
        if is_any(ea) or is_any(eb):
            return ANY
        shape = broadcast(da, db)
        if shape is None:
            self.err(
                "E005",
                line,
                f"array shapes do not match: {lt.show()} {op} {rt.show()}",
                "Math on arrays works on each element. Each axis must have the same size, or size 1.",
                "Use arrays of the same shape. To join lists, write [...a, ...b].",
            )
            return ANY
        base = self.binop(op, ea, eb, line)
        return ANY if is_any(base) else nest(shape, base)

    def binop(self, op, lt, rt, line, right_node=None):
        for t in (lt, rt):
            if isinstance(t, ResultT):
                self.err(
                    "E006",
                    line,
                    f"`{op}` uses {t.show()}, which can fail",
                    "This value can be an error. PRPL makes you decide what happens then.",
                    "Add `or default`, `or return`, or check it with `is` first.",
                )
                return ANY
            if isinstance(t, OptT):
                self.err(
                    "E005",
                    line,
                    f"`{op}` uses {t.show()}, which can be null",
                    "Check it with `is null` first.",
                    "Add a check, or use `or` for a default.",
                )
                return ANY
        if is_any(lt) or is_any(rt):
            if op in ("==", "!=", "<", "<=", ">", ">="):
                return BOOL
            return ANY
        a, b = strip(lt), strip(rt)
        if op == "..":
            return ListT(INT)
        num = isinstance(a, (IntT, FloatT)) and isinstance(b, (IntT, FloatT))
        if num and type(a) is not type(b) and op != "^":
            self.err(
                "E010",
                line,
                f"`{op}` mixes {lt.show()} and {rt.show()}",
                "PRPL never mixes whole numbers and decimals by itself.",
                "Convert one side with float(n) or int(x).",
            )
            return ANY
        if op in ("==", "!="):
            if isinstance(a, FloatT) and isinstance(b, FloatT) and a.dims != b.dims:
                self.err(
                    "E012",
                    line,
                    f"`{op}` compares {lt.show()} and {rt.show()}",
                    "Both sides must have the same unit.",
                    "Convert one value to the other unit first.",
                )
            elif family(a) and family(b) and family(a) != family(b) and not num:
                self.err(
                    "E005",
                    line,
                    f"`{op}` compares {lt.show()} and {rt.show()}",
                    "Values of different types are never equal.",
                    "Compare values of one type.",
                )
            return BOOL
        if op in ("<", "<=", ">", ">="):
            if num:
                if isinstance(a, FloatT) and a.dims != b.dims:
                    self.err(
                        "E012",
                        line,
                        f"`{op}` compares {lt.show()} and {rt.show()}",
                        "Both sides must have the same unit.",
                        "Convert one value to the other unit first.",
                    )
                return BOOL
            if a == TEXT and b == TEXT:
                return BOOL
            self.err(
                "E005",
                line,
                f"`{op}` cannot compare {lt.show()} and {rt.show()}",
                "Only numbers and text have an order.",
                "Compare numbers or text.",
            )
            return BOOL
        if op == "+" and a == TEXT and b == TEXT:
            return TEXT
        if op in ("+", "-", "*", "/", "%", "^") and (isinstance(a, ListT) or isinstance(b, ListT)):
            return self.elementwise(op, a, b, lt, rt, line)
        if not num:
            self.err(
                "E005",
                line,
                f"`{op}` needs numbers, but gets {lt.show()} and {rt.show()}",
                "Math works on numbers only.",
                "Use numbers on both sides.",
            )
            return ANY
        if op == "^":
            if isinstance(b, FloatT) and isinstance(a, IntT):
                self.err(
                    "E010",
                    line,
                    f"`^` mixes {lt.show()} and {rt.show()}",
                    "PRPL never mixes whole numbers and decimals by itself.",
                    "Convert one side with float(n).",
                )
                return ANY
            if isinstance(a, FloatT):
                if a.dims:
                    power = getattr(right_node, "value", None) if right_node is not None and right_node.kind == "Num" else None
                    if isinstance(b, IntT) and isinstance(power, int):
                        return FloatT(a.name, {k: v * power for k, v in a.dims})
                    return ANY
                return FloatT(a.name)
            return a
        if op == "/" and isinstance(a, IntT):
            self.err(
                "E009",
                line,
                "int / int is not allowed",
                "Whole-number division hides the rounding.",
                "Use div(a, b) for whole numbers, or float(a) / float(b).",
            )
            return INT
        if op == "%":
            return a
        if isinstance(a, FloatT):
            if op in ("+", "-"):
                if a.dims != b.dims:
                    self.err(
                        "E012",
                        line,
                        f"`{op}` mixes {lt.show()} and {rt.show()}",
                        "Both sides must have the same unit.",
                        "Convert one value to the other unit first.",
                    )
                    return ANY
                return a
            if op == "*":
                return FloatT(a.name, mul_dims(a.dims, b.dims))
            if op == "/":
                return FloatT(a.name, mul_dims(a.dims, b.dims, -1))
        return a
