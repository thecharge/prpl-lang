"""Built-in functions (Appendix A) and standard packages of the PRPL VM."""

from .fsutil import read_text
import copy
import csv
import html as htmllib
import itertools
import json
import math
import os
import sqlite3
import sys
import zlib

from .errors import CompileError, Fault, SkipSignal, StopSignal
from .values import VOID, Err, EnumVal, Record, Quantity, Data, Module, Builtin, SInt, show, unit_text

BLOCK = 4096


class AssumeFailed(Exception):
    """An `assume` was false in a property test, so this run does not count."""


def need_list(interp, v, line):
    if isinstance(v, Err):
        interp.unchecked(line)
    return interp.to_list(v, line)


def tree_sum(values):
    """S-CON-9: add floats in fixed blocks of 4,096, then in a fixed binary tree."""
    if not values:
        return 0.0
    blocks = []
    for i in range(0, len(values), BLOCK):
        acc = 0.0
        for x in values[i : i + BLOCK]:
            acc += x
        blocks.append(acc)
    while len(blocks) > 1:
        nxt = [blocks[i] + blocks[i + 1] for i in range(0, len(blocks) - 1, 2)]
        if len(blocks) % 2:
            nxt.append(blocks[-1])
        blocks = nxt
    return blocks[0]


def builtins(interp):
    B = {}

    def reg(name, waits=False):
        def deco(fn):
            B[name] = Builtin(name, fn, waits)
            return fn

        return deco

    @reg("print")
    def _print(it, args, line):
        for a in args:
            if isinstance(a, Err):
                it.unchecked(line)
        it.out.write(" ".join(show(a) for a in args) + "\n")

    @reg("len")
    def _len(it, args, line):
        v = args[0]
        if isinstance(v, Err):
            it.unchecked(line)
        if isinstance(v, (list, str, range, dict, bytes, bytearray)):
            return len(v)
        if isinstance(v, Data):
            return len(v.text)
        return len(it.to_list(v, line))

    @reg("sum")
    def _sum(it, args, line):
        xs = need_list(it, args[0], line)
        if not xs:
            return 0
        if all(isinstance(x, int) and not isinstance(x, bool) for x in xs):
            total = 0
            for x in xs:
                total = it.check_int(total + x, line, getattr(x, "ty", None))
            return total
        if all(isinstance(x, float) for x in xs):
            return tree_sum(xs)
        if all(isinstance(x, Quantity) for x in xs):
            dims = xs[0].dims
            if any(x.dims != dims for x in xs):
                raise CompileError(
                    "E012", line, "units do not match", "Every value in a sum needs the same unit.", "Convert the values first."
                )
            return Quantity(tree_sum([x.v for x in xs]), dims)
        raise CompileError(
            "E010", line, "sum needs all int or all float values", "PRPL never mixes int and float.", "Convert the values with float()."
        )

    @reg("mean")
    def _mean(it, args, line):
        xs = need_list(it, args[0], line)
        if not xs:
            raise Fault("F004", line, "the mean of no values is a division by zero")
        if any(not isinstance(x, float) for x in xs):
            raise CompileError(
                "E010", line, "mean needs float values", "PRPL never converts numbers on its own.", "Convert the values with float()."
            )
        return tree_sum(xs) / len(xs)

    def minmax(fn):
        def run(it, args, line):
            xs = need_list(it, args[0], line) if len(args) == 1 else list(args)
            if not xs:
                return None
            return fn(xs, key=lambda q: q.v if isinstance(q, Quantity) else q)

        return run

    B["min"] = Builtin("min", minmax(min))
    B["max"] = Builtin("max", minmax(max))

    @reg("abs")
    def _abs(it, args, line):
        v = args[0]
        if isinstance(v, Quantity):
            return Quantity(abs(v.v), v.dims)
        if isinstance(v, int):
            return it.check_int(abs(v), line, getattr(v, "ty", None))
        return abs(v)

    @reg("sqrt")
    def _sqrt(it, args, line):
        v = args[0]
        if isinstance(v, Quantity):
            if any(p % 2 for p in v.dims.values()):
                raise CompileError("E012", line, "sqrt needs even unit powers", f"The unit is {unit_text(v.dims)}.", "Check the formula.")
            return Quantity(math.sqrt(v.v), {k: p // 2 for k, p in v.dims.items()})
        if not isinstance(v, float):
            raise CompileError("E010", line, "sqrt needs a float", "PRPL never converts numbers on its own.", "Write sqrt(float(x)).")
        return math.sqrt(v)

    @reg("round")
    def _round(it, args, line):
        return int(math.floor(args[0] + 0.5))

    @reg("floor")
    def _floor(it, args, line):
        return int(math.floor(args[0]))

    @reg("int")
    def _int(it, args, line):
        v = args[0]
        if isinstance(v, float):
            if math.isnan(v) or math.isinf(v):
                raise Fault("F005", line, "this float has no whole-number value")
            return int(v)
        return int(v)

    @reg("float")
    def _float(it, args, line):
        v = args[0]
        if isinstance(v, bool) or not isinstance(v, (int, float)):
            raise CompileError("E005", line, "float() needs a number", f"The value is {show(v, True)}.", "Pass a number.")
        return float(v)

    @reg("div")
    def _div(it, args, line):
        a, b = args
        if b == 0:
            raise Fault("F004", line, "division by zero")
        q = abs(a) // abs(b)
        return q if (a >= 0) == (b >= 0) else -q

    @reg("upper")
    def _upper(it, args, line):
        return args[0].upper()

    @reg("lower")
    def _lower(it, args, line):
        return args[0].lower()

    def lazy(v):
        return not isinstance(v, (list, range, str))

    def apply(it, fn, x, line):
        return it.call_value(fn, [x], line)

    @reg("map")
    def _map(it, args, line):
        xs, fn = args

        def gen():
            for x in it.iterate(xs, line):
                try:
                    yield apply(it, fn, x, line)
                except SkipSignal:
                    continue
                except StopSignal:
                    return

        if lazy(xs):
            return gen()
        out = list(gen())
        it.alloc(out)
        return out

    @reg("filter")
    def _filter(it, args, line):
        xs, fn = args

        def gen():
            for x in it.iterate(xs, line):
                keep = apply(it, fn, x, line)
                it.need_bool(keep, line)
                if keep:
                    yield x

        if lazy(xs):
            return gen()
        out = list(gen())
        it.alloc(out)
        return out

    @reg("take")
    def _take(it, args, line):
        xs, n = args
        if lazy(xs):
            return itertools.islice(iter(xs), n)
        return list(xs)[:n]

    @reg("collect")
    def _collect(it, args, line):
        out = need_list(it, args[0], line)
        out = list(out)
        it.alloc(out)
        return out

    @reg("first")
    def _first(it, args, line):
        for x in it.iterate(args[0], line):
            return x
        return None

    @reg("sort")
    def _sort(it, args, line):
        out = sorted(need_list(it, args[0], line))
        it.alloc(out)
        return out

    @reg("range")
    def _range(it, args, line):
        return range(args[0], args[1])

    @reg("is_ok")
    def _is_ok(it, args, line):
        return args[0] is not None and not isinstance(args[0], Err)

    @reg("assert")
    def _assert(it, args, line):
        cond = args[0]
        it.need_bool(cond, line)
        if not cond:
            msg = args[1] if len(args) > 1 else "the condition is false"
            raise Fault("F001", line, f"assert failed: {msg}")

    @reg("assume")
    def _assume(it, args, line):
        if args[0] is False and it.test_mode:
            raise AssumeFailed()

    @reg("any")
    def _any(it, args, line):
        raise CompileError(
            "E005", line, "any() needs a declared type", "any() makes a value of the declared type.", "Write let x: int = any()."
        )

    @reg("env")
    def _env(it, args, line):
        return it.env_vars.get(args[0], os.environ.get(args[0]))

    @reg("now")
    def _now(it, args, line):
        return it.task.clock / 1000.0

    @reg("now_ms")
    def _now_ms(it, args, line):
        return int(it.task.clock)

    @reg("sleep", waits=True)
    def _sleep(it, args, line):
        it.task.clock += float(args[0])

    @reg("read", waits=True)
    def _read(it, args, line):
        path = args[0]
        from .testing import guard

        guard(it, f"the file system (read {path})", line)
        it.task.clock += 1
        try:
            with open(path, encoding="utf-8") as f:
                text = f.read()
        except OSError:
            return Err(EnumVal("IoError", "NotFound", [path]))
        ext = os.path.splitext(path)[1].lower()
        fmt = {".json": "json", ".csv": "csv", ".txt": "lines", ".lines": "lines"}.get(ext, "text")
        d = Data(text, fmt, path)
        it.alloc(text)
        return d

    @reg("read_line", waits=True)
    def _read_line(it, args, line):
        s = sys.stdin.readline()
        return s.rstrip("\n") if s else None

    @reg("write", waits=True)
    def _write(it, args, line):
        from .testing import guard

        guard(it, f"the file system (write {args[0]})", line)
        try:
            with open(args[0], "w", encoding="utf-8") as f:
                f.write(show(args[1]))
        except OSError:
            return Err(EnumVal("IoError", "WriteFailed", [args[0]]))
        return VOID

    @reg("write_csv", waits=True)
    def _write_csv(it, args, line):
        rows, path = args[0], args[1]
        from .testing import guard

        guard(it, f"the file system (write_csv {path})", line)
        rows = it.to_list(rows, line)
        try:
            with open(path, "w", newline="", encoding="utf-8") as f:
                w = None
                for r in rows:
                    if w is None:
                        w = csv.writer(f)
                        w.writerow(list(r.keys()))
                    w.writerow([x.v if isinstance(x, Quantity) else show(x) for x in r.values()])
        except OSError:
            return Err(EnumVal("IoError", "WriteFailed", [path]))
        return VOID

    @reg("open", waits=True)
    def _open(it, args, line):
        try:
            return open(args[0], encoding="utf-8")
        except OSError:
            return Err(EnumVal("IoError", "NotFound", [args[0]]))

    @reg("create", waits=True)
    def _create(it, args, line):
        try:
            return open(args[0], "w", encoding="utf-8")
        except OSError:
            return Err(EnumVal("IoError", "WriteFailed", [args[0]]))

    @reg("close")
    def _close(it, args, line):
        args[0].close()
        return VOID

    @reg("write_to", waits=True)
    def _write_to(it, args, line):
        args[1].write(args[0].read())
        return VOID

    @reg("matmul")
    def _matmul(it, args, line):
        a, b = args
        if len(a[0]) != len(b):  # sizes known only at run time (S-TYP-32 `_`): the checker could not see this
            raise Fault("F009", line, f"matmul shapes do not fit: {len(a)}x{len(a[0])} times {len(b)}x{len(b[0])}")
        return [[sum(a[i][k] * b[k][j] for k in range(len(b))) for j in range(len(b[0]))] for i in range(len(a))]

    @reg("alloc_bytes")
    def _alloc_bytes(it, args, line):
        buf = bytearray(args[0])
        it.alloc(buf)
        return buf

    @reg("sizeof")
    def _sizeof(it, args, line):
        return layout(args[0])[0]

    @reg("offsetof")
    def _offsetof(it, args, line):
        return layout(args[0])[1][args[1]]

    return B


SIZES = {
    "u8": 1,
    "i8": 1,
    "bool": 1,
    "u16": 2,
    "i16": 2,
    "f16": 2,
    "bf16": 2,
    "u32": 4,
    "i32": 4,
    "f32": 4,
    "u64": 8,
    "i64": 8,
    "int": 8,
    "float": 8,
    "f64": 8,
    "usize": 8,
    "isize": 8,
    "text": 16,
    "bytes": 16,
}


def layout(typeref):
    """S-TYP-7 and S-L3-3: C layout of a record type. Returns (size, offsets)."""
    decl = typeref.decl
    packed = any(d.name == "pack" for d in decl.decorators)
    align_dec = [d for d in decl.decorators if d.name == "align"]
    offs, off, max_align = {}, 0, 1
    for f in decl.type.fields:
        size = SIZES.get(getattr(f.type, "name", ""), 8)
        al = 1 if packed else size
        max_align = max(max_align, al)
        off = -(-off // al) * al
        offs[f.name] = off
        off += size
    if align_dec:
        max_align = max(max_align, align_dec[0].args[0].value)
    if not packed:
        off = -(-off // max_align) * max_align
    return off, offs


C_LIBRARY = {
    "crc32": lambda it, args, line: SInt(zlib.crc32(bytes(args[1][: args[2]]), args[0]) & 0xFFFFFFFF, "u32"),
}


class BoardObj:
    def __init__(self, name):
        self.name, self.data, self.version = name, {}, 0


class OnceObj:
    def __init__(self, make):
        self.make, self.done, self.value = make, False, None


def std_modules(interp):
    M = {}

    def module(name, **fns):
        M[name] = Module(name.split("/")[-1], {k: (v if isinstance(v, Builtin) else Builtin(k, v)) for k, v in fns.items()})

    fixtures = {}
    path = os.environ.get("PRPL_HTTP_FIXTURES")
    if path and os.path.exists(path):
        fixtures = json.loads(read_text(path))

    def http_get(it, args, line):
        url = args[0]
        from .testing import http_mock, guard

        mocked = http_mock(it, url)
        if mocked is not None:
            it.task.clock += 1
            return mocked
        guard(it, f"the network (http.get {url}) without testing.mock", line)
        fx = fixtures.get(url, {})
        it.task.clock += fx.get("ms", 50)
        if fx.get("down"):
            return Err(EnumVal("HttpError", "Down", [url]))
        body = fx.get("body", f"<html>{url}</html>")
        r = Record({"status": fx.get("status", 200), "body": body, "url": url})
        it.alloc(r)
        return r

    module("std/http", get=Builtin("get", http_get, waits=True))

    conn = sqlite3.connect(":memory:")

    def db_rows(it, sql, params, line):
        from .testing import guard

        guard(it, "a database", line)
        it.task.clock += 2
        try:
            cur = conn.execute(sql, params)
            conn.commit()
        except sqlite3.Error as e:
            return Err(EnumVal("DbError", "Failed", [str(e)]))
        cols = [c[0] for c in cur.description] if cur.description else []
        return [Record(zip(cols, row, strict=True)) for row in cur.fetchall()]

    module(
        "std/db",
        query=Builtin("query", lambda it, a, l: db_rows(it, a[0], [], l), waits=True),
        query_with=Builtin("query_with", lambda it, a, l: db_rows(it, a[0], list(a[1]), l), waits=True),
    )

    def board_get_or_make(it, args, line):
        b, key, make = args
        if key in b.data:
            return b.data[key]
        v = it.call_value(make, [], line)
        if v is None or isinstance(v, Err):
            return v
        b.data[key] = v
        b.version += 1
        return v

    def board_put(it, args, line):
        args[0].data[args[1]] = args[2]
        args[0].version += 1

    module(
        "std/board",
        open=lambda it, a, l: BoardObj(a[0]),
        get=lambda it, a, l: a[0].data.get(a[1]),
        put=board_put,
        get_or_make=Builtin("get_or_make", board_get_or_make, waits=True),
    )

    MASK = 2**64 - 1

    def u64(x):
        return SInt(x & MASK, "u64")

    module(
        "std/bits",
        wrap_add=lambda it, a, l: u64(a[0] + a[1]),
        wrap_sub=lambda it, a, l: u64(a[0] - a[1]),
        wrap_mul=lambda it, a, l: u64(a[0] * a[1]),
        add_carry=lambda it, a, l: Record({"sum": u64(a[0] + a[1] + a[2]), "carry": SInt((a[0] + a[1] + a[2]) >> 64, "u64")}),
        sub_borrow=lambda it, a, l: Record({"diff": u64(a[0] - a[1] - a[2]), "borrow": SInt(1 if a[0] - a[1] - a[2] < 0 else 0, "u64")}),
        mul_wide=lambda it, a, l: Record({"lo": u64(a[0] * a[1]), "hi": SInt((a[0] * a[1]) >> 64, "u64")}),
    )

    def gpu_run(it, args, line, cells):
        from .interp import Closure

        kernel, n = args[0], args[1]
        if not isinstance(kernel, Closure) or "gpu" not in kernel.decorators:
            raise CompileError(
                "E022", line, "gpu.run needs a function marked @gpu", "Only GPU kernels run on the GPU.", "Add @gpu to the kernel."
            )
        for i in range(n):
            it.call_closure(kernel, [SInt(i, "u32")] + list(args[2:]), line, [None] + list(cells[2:]))
        it.task.clock += 0.001 * n
        return VOID

    run = Builtin("run", gpu_run, waits=True)
    run.wants_cells = True
    module("std/gpu", run=run)

    module(
        "std/os",
        run=lambda it, a, l: Record({"code": 0, "out": f"(simulated) {' '.join(show(x) for x in a[0])}"}),
        exec=lambda it, a, l: Record({"code": 0, "out": f"(simulated) {a[0]}"}),
    )

    def safe_path(it, a, l):
        base, name = a
        if ".." in name.split("/") or name.startswith("/"):
            return Err(EnumVal("IoError", "BadPath", [name]))
        return os.path.join(base, name)

    module("std/fs", safe_path=safe_path)
    module("std/html", escape=lambda it, a, l: htmllib.escape(a[0]))

    def once_get(it, a, l):
        o = a[0]
        if not o.done:
            v = it.call_value(o.make, [], l)
            if v is None or isinstance(v, Err):
                return v
            o.done, o.value = True, v
        return o.value

    module("std/once", new=lambda it, a, l: OnceObj(a[0]), get=once_get)

    def write_report(it, a, l):
        return builtins_cache(it)["write_csv"].fn(it, [a[0], a[1]], l)

    module("std/csv", write_report=write_report)
    from .testing import make_module

    make_module(lambda **fns: module("std/testing", **fns))

    def mem_limit(it, a, line):
        """S-MEM-18: run f inside a memory boundary. Running out gives MemoryError.Full, and the boundary's memory is freed."""
        from .interp import Boundary, MemoryFull

        limit, f = a[0], a[1]
        mem = it.task.mem
        b = Boundary(limit)
        mem.bounds.append(b)
        mem.push()
        keep = None
        try:
            result = it.call_value(f, [], line)
            keep = result  # S-MEM-6: a result that fits moves out to the caller
            return result
        except MemoryFull as m:
            return Err(EnumVal("MemoryError", "Full", [m.needed, m.limit]))  # all of the boundary's memory is freed
        finally:
            mem.pop(keep)
            mem.bounds.remove(b)

    module("std/mem", limit=Builtin("limit", mem_limit))

    def ring_new(it, a, line):
        from .interp import RingObj

        if not isinstance(a[0], int) or a[0] < 1:
            raise Fault("F005", line, f"a limit failed: a ring needs a size of at least 1, not {show(a[0])}")
        r = RingObj(a[0], it.task.mem)
        it.task.mem.alloc(16 + 8 * a[0], r)  # the slot table
        return r

    def ring_push(it, a, line):
        """S-MEM-22: copy the value into a slot. A full ring overwrites its oldest value and gives it back."""
        from .interp import size_deep

        r, v = a
        v = copy.deepcopy(v)
        if len(r.items) < r.capacity:
            if len(r.items) == r.paid:  # a new slot is paid once; reused slots cost nothing
                r.mem.grow(r, size_deep(v))
                r.paid += 1
            r.items.append(v)
            return None
        old = r.items[r.start]
        r.items[r.start] = v
        r.start = (r.start + 1) % r.capacity
        return old

    def ring_pop(it, a, line):
        r = a[0]
        if not r.items:
            return None
        items = r.ordered()
        old = items.pop(0)
        r.items, r.start = items, 0  # the freed slot stays paid for, and the next push reuses it
        return old

    def ring_items(it, a, line):
        out = copy.deepcopy(a[0].ordered())
        it.alloc(out)
        return out

    module(
        "std/queue",
        ring=Builtin("ring", ring_new),
        push=Builtin("push", ring_push),
        pop=Builtin("pop", ring_pop),
        len=Builtin("len", lambda it, a, l: len(a[0].items)),
        items=Builtin("items", ring_items),
    )
    module(
        "std/stats",
        mean=lambda it, a, l: it.builtins["mean"].fn(it, a, l),
        median=lambda it, a, l: sorted(it.to_list(a[0], l))[len(it.to_list(a[0], l)) // 2],
    )
    return M


def builtins_cache(it):
    return it.builtins
