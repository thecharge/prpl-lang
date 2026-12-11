"""Run-time values of the PRPL VM."""

import math

INT_MIN, INT_MAX = -(2**63), 2**63 - 1
SIZED = {
    "i8": (-(2**7), 2**7 - 1),
    "i16": (-(2**15), 2**15 - 1),
    "i32": (-(2**31), 2**31 - 1),
    "i64": (INT_MIN, INT_MAX),
    "isize": (INT_MIN, INT_MAX),
    "u8": (0, 2**8 - 1),
    "u16": (0, 2**16 - 1),
    "u32": (0, 2**32 - 1),
    "u64": (0, 2**64 - 1),
    "usize": (0, 2**64 - 1),
}
SIZED_FLOATS = {"f16", "bf16", "f32", "f64"}


class VoidType:
    """The success value of a `void or E` result. It is not `null`, so `or` does not act on it."""

    __slots__ = ()

    def __repr__(self):
        return "void"


VOID = VoidType()


class SInt(int):
    """A whole number with a sized type, such as u64 (S-L3-1)."""

    def __new__(cls, value, ty):
        obj = int.__new__(cls, value)
        obj.ty = ty
        return obj

    def __deepcopy__(self, _memo):
        return self

    def __copy__(self):
        return self


class Err:
    """The error side of a `T or E` value (S-ERR-1)."""

    __slots__ = ("value",)

    def __init__(self, value):
        self.value = value

    def __repr__(self):
        return f"Err({self.value!r})"


class EnumVal:
    __slots__ = ("enum", "variant", "args")

    def __init__(self, enum, variant, args=()):
        self.enum, self.variant, self.args = enum, variant, list(args)

    def __eq__(self, other):
        return isinstance(other, EnumVal) and (self.enum, self.variant, self.args) == (other.enum, other.variant, other.args)

    def __hash__(self):
        return hash((self.enum, self.variant))


class EnumType:
    def __init__(self, name, variants):
        self.name, self.variants = name, variants  # variants: {name: arity}


class Record(dict):
    """A record value (S-TYP-6). `tname` is the declared type name, if any."""

    tname = None


class Quantity:
    """A float with a unit (S-TYP-28)."""

    __slots__ = ("v", "dims")

    def __init__(self, v, dims):
        self.v, self.dims = float(v), {k: p for k, p in dims.items() if p}

    __hash__ = None  # a value with __eq__ is not hashable; this says so on purpose

    def __eq__(self, other):
        return isinstance(other, Quantity) and self.v == other.v and self.dims == other.dims


class Data:
    """File content that remembers its format (S-TYP-25)."""

    def __init__(self, text, fmt, path):
        self.text, self.fmt, self.path = text, fmt, path


class Module:
    def __init__(self, name, members, path=None):
        self.name, self.members, self.path = name, members, path


class Builtin:
    def __init__(self, name, fn, waits=False):
        self.name, self.fn, self.waits = name, fn, waits


class Cell:
    """A changeable binding. `mut` parameters share the caller's cell (S-VAL-5)."""

    __slots__ = ("value", "mutable", "name", "owner_task", "depth")

    def __init__(self, value, mutable, name, owner_task):
        self.value, self.mutable, self.name, self.owner_task = value, mutable, name, owner_task
        self.depth = 0  # the memory scope that holds the value (S-MEM-5)


def unit_text(dims):
    num = [f"{k}^{p}" if p != 1 else k for k, p in sorted(dims.items()) if p > 0]
    den = [f"{k}^{-p}" if p != -1 else k for k, p in sorted(dims.items()) if p < 0]
    text = "*".join(num) or "1"
    if den:
        text += "/" + "/".join(den)
    return text


def show(v, nested=False):
    """How `print` and text interpolation show a value."""
    if v is None:
        return "null"
    if v is VOID:
        return "void"
    if v is True:
        return "true"
    if v is False:
        return "false"
    if isinstance(v, int):
        return str(int(v))
    if isinstance(v, float):
        if math.isinf(v) or math.isnan(v):
            return str(v)
        return repr(v)
    if isinstance(v, str):
        return f'"{v}"' if nested else v
    if isinstance(v, Quantity):
        return f"{show(v.v)} {unit_text(v.dims)}"
    if isinstance(v, Record):
        inner = ", ".join(f"{k}: {show(x, True)}" for k, x in v.items())
        return "{ " + inner + " }" if inner else "{}"
    if isinstance(v, list):
        return "[" + ", ".join(show(x, True) for x in v) + "]"
    if isinstance(v, EnumVal):
        if v.args:
            return f"{v.enum}.{v.variant}(" + ", ".join(show(a, True) for a in v.args) + ")"
        return f"{v.enum}.{v.variant}"
    if isinstance(v, Err):
        return show(v.value, nested)
    if isinstance(v, Data):
        return v.text
    if isinstance(v, (bytes, bytearray)):
        return f"<{len(v)} bytes>"
    if isinstance(v, Module):
        return f"<package {v.name}>"
    return f"<{type(v).__name__}>"


def size_of(v):
    """Estimated bytes for the memory simulation (S-MEM-3)."""
    if isinstance(v, str):
        return 16 + len(v.encode())
    if isinstance(v, Record):
        return 16 + 8 * len(v)
    if isinstance(v, list):
        return 16 + 8 * len(v)
    if isinstance(v, (bytes, bytearray)):
        return 16 + len(v)
    return 0


def equal(a, b):
    if isinstance(a, Quantity) or isinstance(b, Quantity):
        return isinstance(a, Quantity) and isinstance(b, Quantity) and a == b
    if isinstance(a, bool) or isinstance(b, bool):
        return a is b
    if isinstance(a, Err) and isinstance(b, Err):
        return equal(a.value, b.value)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(equal(x, y) for x, y in zip(a, b, strict=True))
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(equal(a[k], b[k]) for k in a)
    return a == b
