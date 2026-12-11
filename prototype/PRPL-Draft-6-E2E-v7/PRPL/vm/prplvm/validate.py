"""Types as validators (S-TYP-6 to S-TYP-34): annotation checks, `as`, and random values for tests."""

import csv
import io
import json
import string

from .values import Record, EnumVal, Quantity, Data, SInt, SIZED, SIZED_FLOATS, Err, Builtin

ERROR_ENUMS = {"ValidationError", "IoError", "HttpError", "NodeError", "Fault", "DbError", "GpuError", "MemoryError"}


class ConformError(Exception):
    def __init__(self, kind, path, msg):
        super().__init__(msg)
        self.kind, self.path, self.msg = kind, path, msg


def validation_error(path, msg):
    return Err(EnumVal("ValidationError", "Invalid", [path or "value", msg]))


class TypeCtx:
    """Where a type is read: its package and the bound type and value parameters."""

    def __init__(self, interp, pkg, binds=None):
        self.interp, self.pkg, self.binds = interp, pkg, binds or {}

    def with_binds(self, pkg, binds):
        return TypeCtx(self.interp, pkg, binds)


def lookup_named(ctx, t):
    """Find a declared type or enum for a TName node. Returns (kind, decl, pkg)."""
    pkg = ctx.pkg
    if t.qual:
        mod = pkg.imports.get(t.qual) if pkg else None
        if mod is None:
            return None, None, None
        pkg = mod.pkg
        if t.name not in pkg.exports:
            return None, None, None
    if t.name in ctx.binds:
        return "bound", ctx.binds[t.name], pkg
    if pkg and t.name in pkg.types:
        return "type", pkg.types[t.name], pkg
    if pkg and t.name in pkg.enums:
        return "enum", pkg.enums[t.name], pkg
    return None, None, pkg


def resolve_limit(ctx, x):
    if isinstance(x, tuple) and x[0] == "param":
        v = ctx.binds.get(x[1])
        return v if not hasattr(v, "kind") else None
    return x


def type_name(t):
    k = t.kind
    if k == "TName":
        base = f"{t.qual}.{t.name}" if t.qual else t.name
        if t.args:
            base += "<" + ", ".join(type_name(a) for a in t.args) + ">"
        return base
    if k == "TList":
        return type_name(t.elem) + "[]"
    if k == "TArray":
        return type_name(t.elem) + "[" + ", ".join(str(d) for d in t.dims) + "]"
    if k == "TOpt":
        return type_name(t.inner) + "?"
    if k == "TUnion":
        return " | ".join(type_name(x) for x in t.types)
    if k == "TInter":
        return " & ".join(type_name(x) for x in t.types)
    if k == "TLimits":
        return type_name(t.base) + "(...)"
    if k == "TCheck":
        return type_name(t.base)
    if k == "TRecord":
        return "record"
    if k == "TFn":
        return "fn"
    if k == "TLit":
        return repr(t.value)
    if k == "TUnit":
        return "unit"
    return k


def conform(ctx, v, t, path="", validate=False, allow_extra=None):
    """Check v against type t. Return the converted value or raise ConformError."""
    if allow_extra is None:
        allow_extra = validate
    k = t.kind
    if k == "TName":
        return conform_name(ctx, v, t, path, validate, allow_extra)
    if k == "TOpt":
        return None if v is None else conform(ctx, v, t.inner, path, validate, allow_extra)
    if k == "TList":
        if not isinstance(v, list):
            raise ConformError("type", path, f"expected a list of {type_name(t.elem)}")
        return [conform(ctx, x, t.elem, f"{path}[{i}]", validate, allow_extra) for i, x in enumerate(v)]
    if k == "TArray":
        return conform_array(ctx, v, t.elem, t.dims, path, validate)
    if k == "TUnion":
        last = None
        for alt in t.types:
            try:
                return conform(ctx, v, alt, path, validate, allow_extra)
            except ConformError as e:
                last = e
        raise ConformError("type", path, f"expected {type_name(t)}") if last is None or last.kind == "type" else last
    if k == "TInter":
        out = Record()
        for part in t.types:
            out.update(conform(ctx, v, part, path, validate, True))
        return out
    if k == "TRecord":
        return conform_record(ctx, v, t, path, validate, allow_extra)
    if k == "TLimits":
        v = conform(ctx, v, t.base, path, validate, allow_extra)
        lo, hi = resolve_limit(ctx, t.lo), resolve_limit(ctx, t.hi)
        size = len(v) if isinstance(v, (str, list)) else (v.v if isinstance(v, Quantity) else v)
        if (lo is not None and size < lo) or (hi is not None and size > hi):
            if t.msg:
                msg = t.msg
            elif isinstance(v, (str, list)):
                msg = f"length must be from {show_limit(lo)} to {show_limit(hi)}"
            else:
                msg = f"must be from {show_limit(lo)} to {show_limit(hi)}"
            raise ConformError("limit", path, msg)
        return v
    if k == "TCheck":
        v = conform(ctx, v, t.base, path, validate, allow_extra)
        fn = ctx.interp.eval_type_check_fn(t.fn, ctx)
        ok = ctx.interp.call_value(fn, [v], t.line)
        if ok is not True:
            raise ConformError("limit", path, t.msg)
        return v
    if k == "TFn":
        if not callable_value(v):
            raise ConformError("type", path, "expected a function")
        return v
    raise ConformError("type", path, f"cannot check type {type_name(t)}")


def show_limit(x):
    return "any" if x is None else str(x)


def callable_value(v):
    from .interp import Closure

    return isinstance(v, (Closure, Builtin, EnumVal)) or callable(v)


def conform_array(ctx, v, elem, dims, path, validate):
    if not isinstance(v, list):
        raise ConformError("type", path, "expected an array")
    d0 = dims[0]
    if isinstance(d0, int) and len(v) != d0:
        raise ConformError("type", path, f"expected exactly {d0} items, got {len(v)}")
    if len(dims) > 1:
        return [conform_array(ctx, x, elem, dims[1:], f"{path}[{i}]", validate) for i, x in enumerate(v)]
    return [conform(ctx, x, elem, f"{path}[{i}]", validate) for i, x in enumerate(v)]


def record_fields(ctx, t):
    """Fields of a record type, with spreads expanded: list of (field node, ctx)."""
    out = []
    for f in t.fields:
        if f.kind == "TSpread":
            kind, decl, pkg = lookup_named(ctx, f.type)
            if kind == "type" and decl.type.kind == "TRecord":
                out.extend(record_fields(ctx.with_binds(pkg, {}), decl.type))
        else:
            out.append((f, ctx))
    return out


def conform_record(ctx, v, t, path, validate, allow_extra):
    if not isinstance(v, dict):
        raise ConformError("type", path, "expected a record")
    out = Record()
    names = set()
    for f, fctx in record_fields(ctx, t):
        names.add(f.name)
        fpath = f"{path}.{f.name}" if path else f.name
        if f.name in v and v[f.name] is not None:
            out[f.name] = conform(fctx, v[f.name], f.type, fpath, validate)
        elif f.default is not None:
            out[f.name] = conform(fctx, ctx.interp.eval_const(f.default, fctx.pkg), f.type, fpath, validate)
        elif f.optional or f.type.kind == "TOpt":
            out[f.name] = None
        else:
            raise ConformError("type" if not validate else "limit", fpath, "is missing")
    extra = [key for key in v if key not in names]
    if extra and not allow_extra:
        raise ConformError("type", f"{path}.{extra[0]}" if path else extra[0], "is not a field of this type")
    if not validate:
        for key in extra:
            out[key] = v[key]
    return out


def conform_name(ctx, v, t, path, validate, allow_extra):
    n = t.name
    if not t.qual and n not in ctx.binds:
        if n == "int":
            if isinstance(v, str) and validate:
                try:
                    v = int(v.strip())
                except ValueError:
                    raise ConformError("limit", path, "must be a whole number") from None
            if isinstance(v, bool) or not isinstance(v, int):
                raise ConformError("type", path, "expected int")
            return int(v)
        if n in ("float",) or n in SIZED_FLOATS:
            if t.args and t.args[0].kind == "TUnit":
                dims = t.args[0].dims
                if isinstance(v, Quantity):
                    if v.dims != dims:
                        raise ConformError("type", path, "has the wrong unit")
                    return v
                if validate and isinstance(v, (int, float)) and not isinstance(v, bool):
                    return Quantity(float(v), dims)
                raise ConformError("type", path, "expected a value with a unit")
            if isinstance(v, str) and validate:
                try:
                    v = float(v.strip())
                except ValueError:
                    raise ConformError("limit", path, "must be a number") from None
            if validate and isinstance(v, int) and not isinstance(v, bool):
                v = float(v)
            if not isinstance(v, float):
                raise ConformError("type", path, "expected float")
            return v
        if n in SIZED:
            lo, hi = SIZED[n]
            if isinstance(v, str) and validate:
                v = int(v)
            if isinstance(v, bool) or not isinstance(v, int):
                raise ConformError("type", path, f"expected {n}")
            if not lo <= v <= hi:
                raise ConformError("limit", path, f"does not fit in {n}")
            return SInt(v, n)
        if n == "text":
            if isinstance(v, Data):
                return v.text
            if not isinstance(v, str):
                raise ConformError("type", path, "expected text")
            return v
        if n == "bool":
            if validate and v in ("true", "false"):
                return v == "true"
            if not isinstance(v, bool):
                raise ConformError("type", path, "expected bool")
            return v
        if n == "bytes":
            if not isinstance(v, (bytes, bytearray)):
                raise ConformError("type", path, "expected bytes")
            return v
        if n in ("null", "void"):
            if v is not None:
                raise ConformError("type", path, "expected null")
            return None
        if n in ERROR_ENUMS:
            inner = v.value if isinstance(v, Err) else v
            if isinstance(inner, EnumVal) and inner.enum == n:
                return v
            raise ConformError("type", path, f"expected {n}")
    kind, decl, pkg = lookup_named(ctx, t)
    if kind == "bound":
        if hasattr(decl, "kind"):
            return conform(ctx, v, decl, path, validate, allow_extra)
        return v
    if kind == "enum":
        inner = v.value if isinstance(v, Err) else v
        if isinstance(inner, EnumVal) and inner.enum == decl.name:
            return v
        if validate and isinstance(inner, str) and inner in decl.variants and decl.variants[inner] == 0:
            return EnumVal(decl.name, inner)
        raise ConformError("type", path, f"expected {decl.name}")
    if kind == "type":
        binds = {}
        for p, a in zip(decl.params, t.args, strict=False):
            if a.kind == "TLit":
                binds[p.name] = a.value
            elif a.kind == "TName" and not a.qual and a.name in ctx.binds:
                binds[p.name] = ctx.binds[a.name]
            elif p.vtype is not None and a.kind == "TName":
                binds[p.name] = None
            else:
                binds[p.name] = a
        out = conform(ctx.with_binds(pkg, binds), v, decl.type, path, validate, allow_extra)
        if isinstance(out, Record):
            out.tname = decl.name
        return out
    if t.name in ("Board", "Ring") and type(v).__name__ in ("BoardObj", "RingObj"):  # typed handles (S-MEM-14, S-MEM-22)
        if (t.name == "Board") == (type(v).__name__ == "BoardObj"):
            return v
        raise ConformError("type", path, f"expected {t.name}")
    if v is not None and t.name in ("Batch", "Weights", "Tile", "Image", "Row"):
        return v
    raise ConformError("type", path, f"unknown type {type_name(t)}")


def parse_input(v, t):
    """Turn file data or text into plain values before `as` checks them (S-TYP-25)."""
    if isinstance(v, Data):
        if is_text_type(t):
            return v.text
        if v.fmt == "json":
            try:
                return json.loads(v.text)
            except json.JSONDecodeError as e:
                raise ConformError("limit", "", f"is not valid JSON: {e.msg}") from None
        if v.fmt == "csv":
            return list(csv.DictReader(io.StringIO(v.text)))
        if v.fmt == "lines":
            return [line for line in v.text.splitlines() if line.strip()]
        return v.text
    if isinstance(v, str) and not is_text_type(t):
        s = v.strip()
        if s[:1] in "[{":
            try:
                return json.loads(s)
            except json.JSONDecodeError:
                pass
    return v


def is_text_type(t):
    while t.kind in ("TLimits", "TCheck"):
        t = t.base
    return t.kind == "TName" and t.name == "text" and not t.qual


def check_as(ctx, v, t):
    """`v as t` (S-TYP-22 to S-TYP-24). Returns the value or a ValidationError result."""
    if isinstance(v, Err):
        return v
    try:
        return conform(ctx, parse_input(v, t), t, "", validate=True)
    except ConformError as e:
        return validation_error(e.path, e.msg)


# ---------------------------------------------------------------- random values for tests (S-TST-2)


def any_value(ctx, t, rng, depth=0):
    for _ in range(200):
        try:
            v = gen(ctx, t, rng, depth)
            return conform(ctx, v, t, "", validate=False, allow_extra=True)
        except ConformError:
            continue
    raise ConformError("limit", "", "no random value fits this type")


def gen(ctx, t, rng, depth):
    k = t.kind
    if k == "TLimits":
        lo, hi = resolve_limit(ctx, t.lo), resolve_limit(ctx, t.hi)
        base = t.base
        while base.kind == "TCheck":
            base = base.base
        if base.kind == "TName" and base.name in ("text",):
            n = rng.randint(lo or 0, hi if hi is not None else (lo or 0) + 12)
            return "".join(rng.choice(string.ascii_letters) for _ in range(n))
        if base.kind == "TList":
            n = rng.randint(lo or 0, hi if hi is not None else (lo or 0) + 4)
            return [gen(ctx, base.elem, rng, depth + 1) for _ in range(n)]
        if base.kind == "TName" and base.name in ("float",) or (base.kind == "TName" and base.name in SIZED_FLOATS):
            a = lo if lo is not None else -1e6
            b = hi if hi is not None else 1e6
            return rng.uniform(a, b)
        a = lo if lo is not None else -(10**6)
        b = hi if hi is not None else 10**6
        return rng.randint(int(a), int(b))
    if k == "TCheck":
        return gen(ctx, t.base, rng, depth)
    if k == "TOpt":
        return None if rng.random() < 0.3 else gen(ctx, t.inner, rng, depth)
    if k == "TList":
        return [gen(ctx, t.elem, rng, depth + 1) for _ in range(rng.randint(0, 4))]
    if k == "TArray":

        def build(dims):
            n = dims[0] if isinstance(dims[0], int) else 3
            if len(dims) > 1:
                return [build(dims[1:]) for _ in range(n)]
            return [gen(ctx, t.elem, rng, depth + 1) for _ in range(n)]

        return build(t.dims)
    if k == "TUnion":
        return gen(ctx, rng.choice(t.types), rng, depth)
    if k == "TRecord":
        out = {}
        for f, fctx in record_fields(ctx, t):
            out[f.name] = gen(fctx, f.type, rng, depth + 1)
        return out
    if k == "TName":
        n = t.name
        if n == "int":
            return rng.choice([0, 1, -1, rng.randint(-(10**6), 10**6)])
        if n == "float" or n in SIZED_FLOATS:
            return rng.uniform(-1e6, 1e6)
        if n in SIZED:
            lo, hi = SIZED[n]
            return rng.choice([lo, hi, rng.randint(lo, hi)])
        if n == "text":
            return "".join(rng.choice(string.ascii_letters) for _ in range(rng.randint(0, 12)))
        if n == "bool":
            return rng.random() < 0.5
        kind, decl, pkg = lookup_named(ctx, t)
        if kind == "type":
            binds = {}
            for p, a in zip(decl.params, t.args, strict=False):
                binds[p.name] = a.value if a.kind == "TLit" else a
            return gen(ctx.with_binds(pkg, binds), decl.type, rng, depth)
        if kind == "enum":
            vname = rng.choice(list(decl.variants))
            return EnumVal(decl.name, vname, [rng.randint(0, 9) for _ in range(decl.variants[vname])])
        if kind == "bound" and hasattr(decl, "kind"):
            return gen(ctx, decl, rng, depth)
    raise ConformError("type", "", f"cannot make a random {type_name(t)}")
