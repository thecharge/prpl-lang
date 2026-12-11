"""The PRPL VM: a reference interpreter for the normative spec.

Concurrency model: `cap` rounds run one after another on a simulated clock with N workers.
Proof P2 shows that this order gives the same results as any parallel order (S-CON-5).
"""

import copy
import math
import random
import threading

from .errors import CompileError, Fault, ReturnSignal, SkipSignal, StopSignal, ExitSignal
from .values import (
    VOID,
    Err,
    EnumVal,
    EnumType,
    Record,
    Quantity,
    Data,
    Module,
    Builtin,
    Cell,
    SInt,
    SIZED,
    INT_MIN,
    INT_MAX,
    show,
    size_of,
    equal,
)
from .validate import TypeCtx, conform, ConformError, check_as, any_value, ERROR_ENUMS

AUTO_WORKERS = 8


class Closure:
    def __init__(self, name, params, body, env, pkg, ret=None, err=None, is_gen=False, decorators=(), node=None, lam=False):
        self.name, self.params, self.body, self.env, self.pkg = name, params, body, env, pkg
        self.ret, self.err, self.is_gen, self.node, self.lam = ret, err, is_gen, node, lam
        self.decorators = {d.name: d for d in decorators}
        self.stage = None
        self.isolate = "isolate" in self.decorators
        self.tparams = {p.name for p in (node.tparams if node is not None and hasattr(node, "tparams") else [])}


class TypeRef:
    """A declared type used as a value, as in sizeof(Header)."""

    def __init__(self, decl, pkg):
        self.decl, self.pkg = decl, pkg


class Overloads(list):
    """Functions that share a name and differ in their first parameter type (S-FN-5)."""


class Scope:
    __slots__ = ("vars", "parent", "pkg")

    def __init__(self, parent=None, pkg=None):
        self.vars, self.parent = {}, parent
        self.pkg = pkg if pkg is not None else (parent.pkg if parent else None)

    def find(self, name):
        s = self
        while s is not None:
            if name in s.vars:
                return s.vars[name]
            s = s.parent
        return None

    def declare(self, name, value, mutable, task):
        self.vars[name] = Cell(value, mutable, name, task)


class MemoryFull(Exception):  # noqa: N818
    """Memory ran out. The nearest memory boundary turns this into MemoryError.Full (S-MEM-17 to S-MEM-21)."""

    def __init__(self, needed, limit):
        super().__init__(f"needed {needed} bytes, limit {limit}")
        self.needed, self.limit = needed, limit


class RingObj:
    """A ring queue from std/queue (S-MEM-22). Its slots are filled once, then reused in place."""

    def __init__(self, capacity, mem):
        self.capacity, self.items, self.mem = capacity, [], mem
        self.start = 0  # the position of the oldest item, once the ring is full
        self.paid = 0  # slots whose memory is already counted

    def ordered(self):
        return self.items[self.start :] + self.items[: self.start]


def size_deep(v):
    """Bytes of a value and everything inside it."""
    n = size_of(v)
    if isinstance(v, list):
        n += sum(size_deep(x) for x in v)
    elif isinstance(v, dict):
        n += sum(size_deep(x) for x in v.values())
    return n


class Boundary:
    """One `mem.limit` call: its byte limit, and the bytes alive inside it."""

    def __init__(self, limit):
        self.limit, self.used = limit, 0


class TaskMem:
    """Memory simulation for one task (S-MEM-3 to S-MEM-6, S-MEM-9).

    Scope 0 is the task's base. Each value records the scope that owns it. When a value is stored in an
    older scope, or returned, it moves there with everything it points to (S-MEM-5, S-MEM-6).
    """

    def __init__(self, program=None):
        self.scopes, self.current, self.peak, self.peak_slab, self.total = [0], 0, 0, 0, 0
        self.objs = [{}]  # per scope: id -> value, which also keeps ids from being reused
        self.owner = {}  # id(value) -> (scope, bytes)
        self.program = program  # shared live-byte counter and budget, for zero-storage mode
        self.bounds = []  # the mem.limit boundaries this task runs inside, outermost first

    @property
    def depth(self):
        return len(self.scopes) - 1

    def push(self):
        self.scopes.append(0)
        self.objs.append({})

    def pop(self, keep=None):
        """Free the youngest scope. `keep` is a result that moves to the caller's scope first (S-MEM-6)."""
        if len(self.scopes) <= 1:
            return
        if keep is not None:
            self.promote(keep, self.depth - 1)
        n = self.scopes.pop()
        for i in self.objs.pop():
            self.owner.pop(i, None)
        self.current -= n
        if self.program is not None:
            self.program.live -= n
        for b in self.bounds:
            b.used = max(0, b.used - n)

    def promote(self, value, depth):
        """Move `value` and what it points to into scope `depth`, if they are younger (S-MEM-5)."""
        depth = max(0, min(depth, self.depth))
        stack, seen = [value], set()
        while stack:
            v = stack.pop()
            if id(v) in seen:
                continue
            seen.add(id(v))
            entry = self.owner.get(id(v))
            if entry is not None and entry[0] > depth:
                src, n = entry
                self.scopes[src] -= n
                self.scopes[depth] += n
                self.objs[depth][id(v)] = self.objs[src].pop(id(v))
                self.owner[id(v)] = (depth, n)
            elif entry is not None:
                continue  # already old enough; by S-MEM-5 what it points to is too
            if isinstance(v, list):
                stack.extend(v)
            elif isinstance(v, dict):
                stack.extend(v.values())

    def hand_over(self, dst, value):
        """Move `value` from this task to task memory `dst`, into its youngest scope (S-MEM-19).

        The bytes stay alive, so the program total and the shared boundaries do not change."""
        if dst is self:
            return
        stack, seen = [value], set()
        while stack:
            v = stack.pop()
            if id(v) in seen:
                continue
            seen.add(id(v))
            entry = self.owner.pop(id(v), None)
            if entry is not None:
                src, n = entry
                self.scopes[src] -= n
                self.current -= n
                obj = self.objs[src].pop(id(v))
                dst.scopes[-1] += n
                dst.current += n
                dst.peak = max(dst.peak, dst.current)
                if id(v) not in dst.owner:
                    dst.owner[id(v)] = (dst.depth, n)
                    dst.objs[-1][id(v)] = obj
            if isinstance(v, list):
                stack.extend(v)
            elif isinstance(v, dict):
                stack.extend(v.values())

    def grow(self, obj, n):
        """Add n bytes to a value that already has an owner, such as a ring filling a slot (S-MEM-22)."""
        entry = self.owner.get(id(obj))
        if entry is None or not n:
            return
        p = self.program
        if p is not None:
            for b in reversed(self.bounds):
                if b.used + n > b.limit:
                    raise MemoryFull(n, b.limit)
            if p.budget is not None and p.live + n > p.budget:
                raise MemoryFull(n, p.budget)
            p.live += n
            for b in self.bounds:
                b.used += n
        depth, size = entry
        self.owner[id(obj)] = (depth, size + n)
        self.scopes[depth] += n
        self.current += n
        self.total += n
        self.peak = max(self.peak, self.current)

    def replace(self, old, new):
        """`new` is a copy of `old` (for example after a type check): it takes over old's place in memory."""
        stack = [(old, new)]
        while stack:
            a, b = stack.pop()
            if a is b:
                continue
            entry = self.owner.get(id(a))
            if entry is not None and id(b) not in self.owner:
                del self.owner[id(a)]
                self.objs[entry[0]].pop(id(a), None)
                self.owner[id(b)] = entry
                self.objs[entry[0]][id(b)] = b
            if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
                stack.extend(zip(a, b, strict=True))
            elif isinstance(a, dict) and isinstance(b, dict):
                stack.extend((a[k], b[k]) for k in a if k in b)

    def alloc(self, n, value=None):
        if not n:
            return
        p = self.program
        if p is not None:
            for b in reversed(self.bounds):  # the innermost boundary that is passed reports it
                if b.used + n > b.limit:
                    raise MemoryFull(n, b.limit)
            if p.budget is not None and p.live + n > p.budget:
                raise MemoryFull(n, p.budget)
            p.live += n
            for b in self.bounds:
                b.used += n
        self.scopes[-1] += n
        # a shared constant keeps its first owner
        if isinstance(value, (list, dict, str, bytes, bytearray, RingObj)) and id(value) not in self.owner:
            self.owner[id(value)] = (self.depth, n)
            self.objs[-1][id(value)] = value
        self.current += n
        self.total += n
        self.peak = max(self.peak, self.current)
        slab = sum(slab_round(s) for s in self.scopes)
        self.peak_slab = max(self.peak_slab, slab)


def rank(v):
    """The number of axes of nested lists. A number has 0."""
    r = 0
    while isinstance(v, list):
        r += 1
        v = v[0] if v else None
    return r


def slab_round(n):
    if n == 0:
        return 0
    if n <= 4096:
        return 4096
    return -(-n // 65536) * 65536


class Program:
    """Memory shared by all tasks: bytes alive now, and the zero-storage budget."""

    def __init__(self):
        self.live, self.budget = 0, None


class TaskCtx:
    _ids = 0
    program = None  # set by the interpreter, so every task shares one Program

    def __init__(self, kind, bounds=None):
        TaskCtx._ids += 1
        self.id, self.kind = TaskCtx._ids, kind
        self.clock = 0.0
        self.hooks = []
        self.mem = TaskMem(TaskCtx.program)
        if bounds:
            self.mem.bounds = list(bounds)  # S-MEM-19: a cap round or generator runs inside its creator's boundaries


class GenStream:
    """A generator call (S-STR-1). The body runs in its own task and only when pulled (S-STR-2)."""

    def __init__(self, interp, closure, scope):
        self.interp, self.closure, self.scope = interp, closure, scope
        self.req, self.resp = threading.Semaphore(0), threading.Semaphore(0)
        self.started = self.done = False
        self.bounds = list(interp.task.mem.bounds)
        self.val = self.exc = None
        self.consumer = None

    def __iter__(self):
        return self

    def __next__(self):
        if self.done:
            raise StopIteration
        self.consumer = self.interp.task  # yielded values move to the task that pulls them (S-MEM-19)
        if not self.started:
            self.started = True
            threading.Thread(target=self.run, daemon=True).start()
        else:
            self.req.release()
        self.resp.acquire()
        if self.exc is not None:
            exc, self.exc = self.exc, None
            self.done = True
            raise exc
        if self.done:
            raise StopIteration
        return self.val

    def on_yield(self, v):
        self.interp.task.mem.hand_over(self.consumer.mem, v)
        self.val = v
        self.resp.release()
        self.req.acquire()

    def run(self):
        interp = self.interp
        task = TaskCtx("generator", self.bounds)
        task.hooks.append(self.on_yield)
        interp.set_task(task)
        interp.stats["tasks"] += 1
        try:
            interp.exec_body(self.closure.body, self.scope)
        except ReturnSignal:
            pass
        except BaseException as e:  # passed to the consumer
            self.exc = e
        self.done = True
        self.resp.release()


def is_any_call(e):
    return e.kind == "Call" and e.fn.kind == "Name" and e.fn.name == "any" and not e.args


class Interp:
    def __init__(self, out, err_out, level=1, memory="auto", seed=0, trace=False, fail_stage=None, env_vars=None, files=None):
        self.out, self.err_out, self.level, self.memory = out, err_out, level, memory
        self.trace_on, self.trace = trace, []
        self.fail_stage = fail_stage
        self.env_vars = env_vars or {}
        self.local = threading.local()
        # A seeded generator for the scheduler and for any() test values. It is not used for security.
        self.rng = random.Random(seed)  # nosec B311
        self.test_mode = False
        self.cov = None  # S-TST-5: ids of statements that ran
        self.deleted = None  # S-TST-6: statements removed by a mutant
        self.step_limit, self.steps = None, 0  # S-TST-6: a mutant that loops forever is killed
        self.stats = {"tasks": 1, "functions": {}, "peak": 0, "peak_slab": 0, "cap_loops": 0, "packages": {}}
        self.program = Program()
        TaskCtx.program = self.program
        self.sched_mode, self.cores, self.telemetry = "work_stealing", None, None
        self.main = TaskCtx("main")
        self.set_task(self.main)
        self.files = files or {}
        from . import stdlib

        self.builtins = stdlib.builtins(self)
        self.std = stdlib.std_modules(self)

    # ---- task context
    def set_task(self, task):
        self.local.task = task

    @property
    def task(self):
        t = getattr(self.local, "task", None)
        if t is None:
            t = self.main
            self.local.task = t
        return t

    def alloc(self, v):
        n = size_of(v)
        if n:
            mem = self.task.mem
            mem.alloc(n, v)
            self.stats["peak"] = max(self.stats["peak"], mem.peak)
            self.stats["peak_slab"] = max(self.stats["peak_slab"], mem.peak_slab)
            fn = getattr(self.local, "fn", None)
            if fn:
                self.stats["functions"].setdefault(fn, {"calls": 0, "ms": 0.0, "bytes": 0})["bytes"] += n
            pkg = getattr(self.local, "pkg", None)
            if pkg:
                self.stats["packages"].setdefault(pkg, {"bytes": 0})["bytes"] += n

    # ---- loading
    def load_package(self, pkg, run_top=False):
        g = pkg.globals
        for item in pkg.all_items():
            if item.kind == "EnumDecl":
                et = EnumType(item.name, {v.name: len(v.types) for v in item.variants})
                pkg.enums[item.name] = et
                g.declare(item.name, et, False, 0)
            elif item.kind == "TypeDecl":
                pkg.types[item.name] = item
                g.declare(item.name, TypeRef(item, pkg), False, 0)
        for item in pkg.all_items():
            if item.kind == "FnDecl":
                if item.extern:
                    clo = self.extern_fn(item)
                else:
                    clo = Closure(item.name, item.params, item.body, g, pkg, item.ret, item.err, item.is_gen, item.decorators, item)
                    if "stage" in clo.decorators:
                        clo.stage = self.const_args(clo.decorators["stage"], pkg)[0]
                cell = g.vars.get(item.name)
                if cell and isinstance(cell.value, (Closure, Overloads)):
                    group = cell.value if isinstance(cell.value, Overloads) else Overloads([cell.value])
                    group.append(clo)
                    cell.value = group
                else:
                    g.declare(item.name, clo, False, 0)
        for item in pkg.all_items():
            if item.kind == "FnDecl" and not item.extern:
                self.apply_user_decorators(item, pkg)
        if not run_top:
            for item in pkg.all_items():
                if item.kind == "Let":
                    self.exec_stmt(item, g)

    def run_entry(self, pkg):
        g = pkg.globals
        for item in pkg.entry_items():
            if item.kind in ("EnumDecl", "TypeDecl", "FnDecl", "Use", "Test", "Prove"):
                continue
            self.exec_stmt(item, g)

    def const_args(self, dec, pkg):
        return [self.eval(a, pkg.globals) for a in dec.args]

    def eval_const(self, expr, pkg):
        return self.eval(expr, pkg.globals if pkg else Scope())

    def eval_type_check_fn(self, fn_node, ctx):
        scope = Scope(ctx.pkg.globals if ctx.pkg else None, ctx.pkg)
        for k, v in ctx.binds.items():
            if not hasattr(v, "kind"):
                scope.declare(k, v, False, 0)
        return self.eval(fn_node, scope)

    def extern_fn(self, item):
        from .stdlib import C_LIBRARY

        impl = C_LIBRARY.get(item.name)
        if impl is None:

            def missing(interp, args, line):
                raise Fault("F006", line, f"the C function {item.name} is not in the VM's C library")

            return Builtin(item.name, missing)
        return Builtin(item.name, impl)

    def apply_user_decorators(self, item, pkg):
        g = pkg.globals
        for dec in reversed(item.decorators):
            target = g.find(dec.name)
            if target and isinstance(target.value, Closure) and "decorator" in target.value.decorators:
                cell = g.vars[item.name]
                original = cell.value
                args = [self.eval(a, g) for a in dec.args]
                wrapped = self.call_value(target.value, args + [original], dec.line)
                if isinstance(wrapped, Closure):
                    wrapped.name = item.name
                    wrapped.decorators.update(original.decorators)
                    wrapped.err = wrapped.err or original.err
                cell.value = wrapped

    # ---- statements
    def exec_body(self, block, scope):
        """Run a block in the given scope (function bodies)."""
        mem = self.task.mem
        mem.push()
        deferred, keep = [], None
        try:
            for s in block.stmts:
                self.exec_stmt(s, scope, deferred)
        except ReturnSignal as r:
            keep = r.value  # S-MEM-6: the result moves to the caller
            raise
        finally:
            self.run_defers(deferred)
            mem.pop(keep)

    def exec_block(self, block, parent):
        self.exec_body(block, Scope(parent))

    def run_defers(self, deferred):
        first = None
        for expr, scope in reversed(deferred):
            try:
                self.eval(expr, scope)
            except BaseException as e:
                first = first or e
        if first:
            raise first

    def exec_stmt(self, s, env, deferred=None):
        k = s.kind
        if self.cov is not None:
            self.cov.add(id(s))
        if self.step_limit is not None:
            self.steps += 1
            if self.steps > self.step_limit:
                raise Fault("F006", s.line, "the step limit was reached")
            if self.deleted is not None and id(s) in self.deleted:
                return
        if k == "ExprStmt":
            v = self.eval(s.expr, env)
            if isinstance(v, Err) and s.expr.kind == "Call":
                self.unchecked(s.line)
            return
        if k == "Let":
            self.exec_let(s, env)
            return
        if k == "Assign":
            self.exec_assign(s, env)
            return
        if k == "If":
            cond_scope = Scope(env)
            c = self.eval(s.cond, cond_scope)
            if c is True:
                self.exec_block(s.then, cond_scope)
            elif c is False:
                if s.els is not None:
                    if s.els.kind == "If":
                        self.exec_stmt(s.els, env, deferred)
                    else:
                        self.exec_block(s.els, env)
            else:
                self.need_bool(c, s.line)
            return
        if k == "For":
            self.exec_for(s, env)
            return
        if k == "Return":
            raise ReturnSignal(None if s.value is None else self.eval(s.value, env))
        if k == "Yield":
            self.do_yield(self.eval(s.value, env), s.line)
            return
        if k == "Defer":
            if deferred is None:
                raise CompileError("E001", s.line, "defer needs a block", "defer runs when a block ends.", "Put defer inside a block.")
            deferred.append((s.expr, env))
            return
        if k == "Exit":
            self.do_exit(None if s.value is None else self.eval(s.value, env))
        if k == "Skip":
            raise SkipSignal()
        if k == "Stop":
            raise StopSignal()
        if k in ("FnDecl", "TypeDecl", "EnumDecl", "Use", "Test", "Prove"):
            return
        raise CompileError("E001", s.line, f"cannot run {k} here")

    def do_exit(self, v):
        if v is None:
            raise ExitSignal(None, 0)
        raise ExitSignal(show(v), 1)

    def do_yield(self, v, line):
        hooks = self.task.hooks
        if not hooks or hooks[-1] is None:
            raise CompileError(
                "E032",
                line,
                "yield has no place to go",
                "yield works in a generator or in a for loop used as a value.",
                "Use the for loop as a value, or add : yield T to the function.",
            )
        hooks[-1](v)

    def exec_let(self, s, env):
        task = self.task.id
        if s.value.kind == "Call" and s.value.fn.kind == "Name" and s.value.fn.name == "any" and not s.value.args:
            if not self.test_mode:
                raise CompileError(
                    "E005",
                    s.line,
                    "any() works only in test and prove blocks",
                    "Outside tests, values must be real.",
                    "Give the value directly.",
                )
            if s.type is None:
                raise CompileError(
                    "E005", s.line, "any() needs a type", "any() makes a value of the declared type.", "Write let x: int = any()."
                )
            v = any_value(TypeCtx(self, env.pkg), s.type, self.rng)
        else:
            factory = (
                s.type is not None
                and self.test_mode
                and s.value.kind == "Record"
                and any(f.kind == "Spread" and is_any_call(f.value) for f in s.value.fields)
            )
            saved = getattr(self, "any_type", None)
            self.any_type = (s.type, env) if factory else None
            try:
                v = self.eval(s.value, env)
            finally:
                self.any_type = saved
            if s.type is not None:
                v = self.check_type(v, s.type, env, s.line)
        if s.mut:
            v = copy.deepcopy(v) if isinstance(v, (list, dict)) else v
        self.bind(s.pat, v, env, s.mut, task, s.line)

    def check_type(self, v, t, env, line, binds=None):
        if isinstance(v, Err):
            self.unchecked(line)
        try:
            out = conform(TypeCtx(self, env.pkg, binds), v, t, "", validate=False)
        except ConformError as e:
            where = f" at {e.path}" if e.path else ""
            if e.kind == "limit":
                raise Fault("F005", line, f"a limit failed{where}: {e.msg}") from None
            raise CompileError(
                "E005", line, f"wrong type{where}: {e.msg}", "The value does not have the declared type.", "Change the value or the type."
            ) from None
        if out is not v:
            self.task.mem.replace(v, out)  # the checked copy takes the place of the value in memory
        return out

    def bind(self, pat, v, env, mutable, task, line):
        k = pat.kind
        if k == "PName":
            if pat.name != "_":
                env.declare(pat.name, v, mutable, task)
                env.vars[pat.name].depth = self.task.mem.depth
            return
        if k == "PRecord":
            if not isinstance(v, dict):
                raise CompileError("E005", line, "only a record can be split into fields", "The value is not a record.", "Check the value.")
            used = set()
            for f in pat.fields:
                if f.kind == "PRest":
                    rest = Record({key: x for key, x in v.items() if key not in used})
                    self.alloc(rest)
                    env.declare(f.name, rest, mutable, task)
                    continue
                used.add(f.key)
                x = v.get(f.key)
                if x is None and f.default is not None:
                    x = self.eval(f.default, env)
                self.bind(f.pat, x, env, mutable, task, line)
            return
        if k == "PList":
            items = self.to_list(v, line)
            idx = 0
            for e in pat.elems:
                if e.kind == "PRest":
                    rest = list(items[idx:])
                    self.alloc(rest)
                    env.declare(e.name, rest, mutable, task)
                    idx = len(items)
                    continue
                x = items[idx] if idx < len(items) else None
                if x is None and e.default is not None:
                    x = self.eval(e.default, env)
                self.bind(e.pat, x, env, mutable, task, line)
                idx += 1
            return

    def exec_assign(self, s, env):
        target = s.target
        root = target
        path = []
        while root.kind in ("Field", "Index"):
            path.append(root)
            root = root.value
        if root.kind != "Name":
            raise CompileError("E001", s.line, "cannot assign here")
        cell = env.find(root.name)
        if cell is None:
            raise CompileError("E002", s.line, f"{root.name} is not defined")
        if not cell.mutable:
            raise CompileError(
                "E003",
                s.line,
                f"{root.name} cannot change",
                "You made it with let. A let value stays the same.",
                f"Write let mut {root.name}.",
            )
        if s.op == "=":
            new = self.eval(s.value, env)
        else:
            cur = self.eval(target, env)
            new = self.binop(s.op[0], cur, self.eval(s.value, env), s.line)
        if isinstance(new, Err):
            self.unchecked(s.line)
        mem = self.task.mem
        if cell.depth < mem.depth:
            mem.promote(new, cell.depth)  # S-MEM-5: a value stored in an older scope lives there
        if not path:
            cell.value = new
            return
        cell.value = self.set_path(cell.value, list(reversed(path)), new, env, s.line)

    def set_path(self, container, path, new, env, line):
        node = path[0]
        if node.kind == "Field":
            if not isinstance(container, dict):
                raise CompileError("E005", line, "only records have fields")
            out = Record(container)
            out.tname = getattr(container, "tname", None)
            out[node.name] = new if len(path) == 1 else self.set_path(container[node.name], path[1:], new, env, line)
            return out
        idx = self.eval(node.items[0], env)
        if not isinstance(container, list):
            raise CompileError("E005", line, "only lists have items")
        if not isinstance(idx, int) or not 0 <= idx < len(container):
            raise Fault("F003", line, f"index {show(idx)} is outside the list of {len(container)} items")
        out = list(container)
        out[idx] = new if len(path) == 1 else self.set_path(container[idx], path[1:], new, env, line)
        return out

    # ---- loops
    def exec_for(self, s, env, collect=None):
        if s.form == "each":
            items = self.eval(s.iter, env)
            if isinstance(items, Err):
                self.unchecked(s.line)
            if s.cap is not None:
                return self.run_cap(s, self.to_list(items, s.line), env, collect)
            if isinstance(items, GenStream):
                return self.each_pulled(s, items, env)
            for item in self.iterate(items, s.line):
                scope = Scope(env)
                self.bind(s.pat, item, scope, False, self.task.id, s.line)
                if not self.round(s.body, scope):
                    break
            return
        while True:
            if s.form == "cond":
                c = self.eval(s.cond, env)
                if c is not True:
                    if c is not False:
                        self.need_bool(c, s.line)
                    return
            if not self.round(s.body, Scope(env)):
                return

    def each_pulled(self, s, stream, env):
        """A loop over a generator. Each pulled item lives in the memory of its own round (S-MEM-19)."""
        mem = self.task.mem
        while True:
            mem.push()
            keep = None
            try:
                try:
                    item = next(stream)
                except StopIteration:
                    return
                scope = Scope(env)
                self.bind(s.pat, item, scope, False, self.task.id, s.line)
                going = self.round(s.body, scope)
            except ReturnSignal as r:
                keep = r.value
                raise
            finally:
                mem.pop(keep)
            if not going:
                return

    def round(self, body, scope):
        """One round of a loop. Returns False when the loop must stop."""
        try:
            self.exec_body(body, scope)
        except SkipSignal:
            pass
        except StopSignal:
            return False
        return True

    def run_cap(self, s, items, env, collect):
        """S-CON-2 to S-CON-6 on a simulated clock."""
        self.stats["cap_loops"] += 1
        n = len(items)
        workers = [0.0] * ((self.cores or AUTO_WORKERS) if s.cap == "auto" else s.cap)
        workers = workers[: max(1, min(len(workers), n))] if n else workers[:1]
        parent = self.task
        start = parent.clock
        results = [None] * n
        failure, fail_time = None, math.inf
        last = {}  # worker -> (end time, peak bytes) of its latest round: S-MEM-19, rounds alive at once share memory
        used = [0] * len(workers)
        for idx, item in enumerate(items):
            if self.sched_mode == "pinned":  # S-SET-5: round i always runs on worker i mod n
                w = idx % len(workers)
            else:  # work stealing: the first free worker takes the next round. At a tie, the least used one.
                w = min(range(len(workers)), key=lambda j: (workers[j], used[j]))
            used[w] += 1
            t0 = workers[w]
            if t0 >= fail_time:
                self.trace_event(s.line, idx, w, t0, t0, "cancelled")
                continue
            task = TaskCtx("cap-round", parent.mem.bounds)
            self.stats["tasks"] += 1
            held = sum(peak for v, (end, peak) in last.items() if v != w and end >= t0)
            added = 0
            bucket = []
            task.hooks.append(self.hand_to(task, parent, bucket) if collect is not None else None)
            self.set_task(task)
            status = "done"
            try:
                added = held
                self.hold(task, held)
                scope = Scope(env)
                self.bind(s.pat, item, scope, False, task.id, s.line)
                self.exec_body(s.body, scope)
            except SkipSignal:
                status = "skipped"
            except StopSignal:
                status = "stopped"
                fail_time = min(fail_time, t0 + task.clock)
            except (ReturnSignal, ExitSignal, Fault, CompileError, MemoryFull) as e:
                status = "failed"
                if failure is None or t0 + task.clock < fail_time:
                    failure = e
                fail_time = min(fail_time, t0 + task.clock)
            finally:
                self.set_task(parent)
                self.hold(task, -added)
            last[w] = (t0 + task.clock, task.mem.peak)
            workers[w] = t0 + task.clock
            results[idx] = bucket
            self.trace_event(s.line, idx, w, t0, workers[w], status)
            if self.telemetry is not None:
                self.telemetry.span("cap round", start + t0, start + workers[w], None, line=s.line, round=idx, worker=w + 1, status=status)
        parent.clock = start + max(workers)
        if failure is not None:
            raise failure
        if collect is not None:
            for bucket in results:
                if bucket:
                    collect.extend(bucket)

    def hand_to(self, task, parent, bucket):
        """A round's yield: the value moves to the creator's memory, then into the results (S-MEM-19)."""

        def put(v):
            task.mem.hand_over(parent.mem, v)
            bucket.append(v)

        return put

    def hold(self, task, n):
        """Count memory that rounds on other workers still hold while this round runs."""
        if not n:
            return
        self.program.live += n
        for b in task.mem.bounds:
            b.used += n
        if n > 0:
            p = self.program
            for b in reversed(task.mem.bounds):
                if b.used > b.limit:
                    raise MemoryFull(n, b.limit)
            if p.budget is not None and p.live > p.budget:
                raise MemoryFull(n, p.budget)

    def trace_event(self, line, idx, worker, t0, t1, status):
        if self.trace_on:
            self.trace.append(f"cap loop line {line}: round {idx} on worker {worker + 1}, {t0:.0f} to {t1:.0f} ms, {status}")

    def iterate(self, items, line):
        if isinstance(items, (list, range, GenStream)) or hasattr(items, "__next__"):
            return items
        if isinstance(items, str):
            return list(items)
        if isinstance(items, Data):
            return items.text.splitlines()
        raise CompileError("E005", line, "for needs a list, a range, or a stream", f"The value is {show(items)}.", "Loop over a list.")

    def to_list(self, v, line):
        if isinstance(v, list):
            return v
        if isinstance(v, (range, GenStream)) or hasattr(v, "__next__"):
            return list(v)
        if v is None:
            return []
        raise CompileError("E005", line, "expected a list", f"The value is {show(v)}.", "Use a list here.")

    # ---- expressions
    def eval(self, e, env):
        return getattr(self, "e_" + e.kind)(e, env)

    def e_Num(self, e, env):
        if e.unit is not None:
            return Quantity(e.value, e.unit)
        return e.value

    def e_Str(self, e, env):
        if all(isinstance(p, str) for p in e.parts):
            return "".join(e.parts)
        out = []
        for p in e.parts:
            if isinstance(p, str):
                out.append(p)
            else:
                v = self.eval(p, env)
                if isinstance(v, Err):
                    self.unchecked(e.line)
                out.append(show(v))
        s = "".join(out)
        self.alloc(s)
        return s

    def e_Bool(self, e, env):
        return e.value

    def e_Null(self, e, env):
        return None

    def e_Name(self, e, env):
        cell = env.find(e.name)
        if cell is not None:
            return cell.value
        if e.name in self.builtins:
            return self.builtins[e.name]
        if env.pkg is not None and e.name in env.pkg.imports:
            return env.pkg.imports[e.name]
        raise CompileError(
            "E002",
            e.line,
            f"{e.name} is not defined",
            "PRPL does not know this name here.",
            f"Declare {e.name} with let, or check the spelling.",
        )

    def e_List(self, e, env):
        out = []
        for x in e.elems:
            if x.kind == "Spread":
                out.extend(self.to_list(self.eval(x.value, env), x.line))
            else:
                v = self.eval(x, env)
                if isinstance(v, Err):
                    self.unchecked(x.line)
                out.append(v)
        self.alloc(out)
        return out

    def e_Record(self, e, env):
        out = Record()
        for f in e.fields:
            if f.kind == "Spread":
                if is_any_call(f.value) and getattr(self, "any_type", None) is not None:
                    # S-TST-8: a factory. any() makes a valid value of the declared type; later fields fix some parts.
                    t, tenv = self.any_type
                    out.update(any_value(TypeCtx(self, tenv.pkg), t, self.rng))
                    continue
                v = self.eval(f.value, env)
                if not isinstance(v, dict):
                    raise CompileError("E005", f.line, "only a record can be spread into a record")
                out.update(v)
            else:
                v = self.eval(f.value, env)
                if isinstance(v, Err):
                    self.unchecked(f.line)
                out[f.key] = v
        self.alloc(out)
        return out

    def e_Lambda(self, e, env):
        snap = Scope(None, env.pkg)
        s = env
        chain = []
        while s is not None:
            chain.append(s)
            s = s.parent
        for sc in reversed(chain):
            for name, cell in sc.vars.items():
                snap.vars[name] = Cell(cell.value, False, name, cell.owner_task)
        return Closure("lambda", e.params, e.body, snap, env.pkg, lam=True)

    def e_For(self, e, env):
        collect = []
        if e.form == "each" and e.cap is not None:
            items = self.eval(e.iter, env)
            if isinstance(items, Err):
                self.unchecked(e.line)
            self.run_cap(e, self.to_list(items, e.line), env, collect)
        else:
            self.task.hooks.append(collect.append)
            try:
                self.exec_for(e, env)
            finally:
                self.task.hooks.pop()
        self.alloc(collect)
        return collect

    def e_Field(self, e, env):
        v = self.eval(e.value, env)
        if isinstance(v, Err):
            self.unchecked(e.line)
        if isinstance(v, (Record, dict)):
            if e.name not in v:
                raise CompileError(
                    "E005",
                    e.line,
                    f"the record has no field {e.name}",
                    f"Its fields are: {', '.join(v.keys()) or 'none'}.",
                    "Use one of these fields.",
                )
            return v[e.name]
        if isinstance(v, Module) or type(v).__name__ == "PkgModule":
            if e.name not in v.members:
                raise CompileError(
                    "E002",
                    e.line,
                    f"{v.name}.{e.name} is not defined",
                    f"The package {v.name} does not export {e.name}.",
                    f"Export {e.name} in {v.name}, or check the spelling.",
                )
            m = v.members[e.name]
            return m.value if isinstance(m, Cell) else m
        if isinstance(v, EnumType):
            if e.name not in v.variants:
                raise CompileError(
                    "E002",
                    e.line,
                    f"{v.name} has no choice {e.name}",
                    f"Its choices are: {', '.join(v.variants)}.",
                    "Use one of these choices.",
                )
            arity = v.variants[e.name]
            if arity == 0:
                return EnumVal(v.name, e.name)
            return Builtin(f"{v.name}.{e.name}", lambda interp, args, line, en=v.name, vn=e.name: EnumVal(en, vn, args))
        if isinstance(v, EnumVal) and e.name in ("path", "message") and v.enum == "ValidationError":
            return v.args[0] if e.name == "path" else v.args[1]
        if isinstance(v, EnumVal) and e.name == "message" and v.enum in ERROR_ENUMS:
            if v.enum == "MemoryError":
                return f"memory is full: {v.args[0]} more bytes were needed, and the limit is {v.args[1]}"
            return f"{v.enum}.{v.variant}" + (": " + ", ".join(show(a) for a in v.args) if v.args else "")
        if isinstance(v, Data) and e.name == "text":
            return v.text
        raise CompileError("E005", e.line, f"{show(v)} has no field {e.name}", "Only records and packages have fields.", "Check the value.")

    def e_Index(self, e, env):
        v = self.eval(e.value, env)
        if isinstance(v, Err):
            self.unchecked(e.line)
        return self.index(v, e.items, env, e.line)

    def index(self, v, items, env, line):
        """S-TYP-34: one index or slice per axis."""
        if not items:
            return v
        item = items[0]
        if item.kind == "Slice":
            lo = 0 if item.lo is None else self.eval(item.lo, env)
            hi = None if item.hi is None else self.eval(item.hi, env)
            return [self.index(x, items[1:], env, line) for x in v[lo:hi]]
        idx = self.eval(item, env)
        if isinstance(v, (list, str, range)):
            if not isinstance(idx, int) or isinstance(idx, bool) or not 0 <= idx < len(v):
                raise Fault("F003", line, f"index {show(idx)} is outside the list of {len(v)} items")
            return self.index(v[idx], items[1:], env, line)
        if isinstance(v, dict):
            return self.index(v.get(idx), items[1:], env, line)
        raise CompileError("E005", line, "only lists have items")

    def e_Unary(self, e, env):
        v = self.eval(e.value, env)
        if isinstance(v, Err):
            self.unchecked(e.line)
        if e.op == "!":
            self.need_bool(v, e.line)
            return not v
        if isinstance(v, Quantity):
            return Quantity(-v.v, v.dims)
        if isinstance(v, bool) or not isinstance(v, (int, float)):
            raise CompileError("E005", e.line, "only numbers can be negative")
        if isinstance(v, int):
            return self.check_int(-v, e.line, getattr(v, "ty", None))
        return -v

    def e_Bin(self, e, env):
        if e.op in ("&&", "||"):
            left = self.eval(e.left, env)
            self.need_bool(left, e.line)
            if e.op == "&&" and not left:
                return False
            if e.op == "||" and left:
                return True
            right = self.eval(e.right, env)
            self.need_bool(right, e.line)
            return right
        left = self.eval(e.left, env)
        right = self.eval(e.right, env)
        return self.binop(e.op, left, right, e.line)

    def binop(self, op, a, b, line):
        if isinstance(a, Err) or isinstance(b, Err):
            self.unchecked(line)
        if op == "==":
            return equal(a, b)
        if op == "!=":
            return not equal(a, b)
        if isinstance(a, list) or isinstance(b, list):
            return self.elementwise(op, a, b, line)
        if isinstance(a, Quantity) or isinstance(b, Quantity):
            return self.quantity_op(op, a, b, line)
        if isinstance(a, str) and isinstance(b, str):
            if op == "+":
                s = a + b
                self.alloc(s)
                return s
            if op in ("<", "<=", ">", ">="):
                return {"<": a < b, "<=": a <= b, ">": a > b, ">=": a >= b}[op]
            raise CompileError("E005", line, f"text does not support {op}")
        if isinstance(a, bool) or isinstance(b, bool) or not isinstance(a, (int, float)) or not isinstance(b, (int, float)):
            raise CompileError(
                "E005", line, f"{op} needs numbers", f"The values are {show(a, True)} and {show(b, True)}.", "Use numbers on both sides."
            )
        ai, bi = isinstance(a, int), isinstance(b, int)
        if op == "^" and isinstance(a, float) and bi:
            return a**b
        if ai != bi:
            raise CompileError(
                "E010",
                line,
                "int and float are mixed",
                "PRPL never converts numbers on its own.",
                "Write float(x) to turn an int into a float.",
            )
        if op in ("<", "<=", ">", ">="):
            return {"<": a < b, "<=": a <= b, ">": a > b, ">=": a >= b}[op]
        if ai:
            ty = getattr(a, "ty", None) or getattr(b, "ty", None)
            if op == "/":
                raise CompileError(
                    "E009",
                    line,
                    "int / int is not allowed",
                    "Whole-number division can lose the fraction.",
                    "Write div(a, b), or float(a) / float(b).",
                )
            if op == "%":
                if b == 0:
                    raise Fault("F004", line, "division by zero")
                r = int(math.fmod(a, b))
            elif op == "+":
                r = a + b
            elif op == "-":
                r = a - b
            elif op == "*":
                r = a * b
            elif op == "^":
                if b < 0:
                    raise CompileError(
                        "E005",
                        line,
                        "a whole-number power must not be negative",
                        "The result would not be a whole number.",
                        "Use float values.",
                    )
                r = a**b
            else:
                raise CompileError("E005", line, f"unknown operator {op}")
            return self.check_int(r, line, ty)
        if op == "+":
            return a + b
        if op == "-":
            return a - b
        if op == "*":
            return a * b
        if op == "/":
            if b == 0:
                return math.copysign(math.inf, a) if a else math.nan
            return a / b
        if op == "%":
            return math.fmod(a, b)
        if op == "^":
            return a**b
        raise CompileError("E005", line, f"unknown operator {op}")

    def check_int(self, r, line, ty=None):
        lo, hi = SIZED.get(ty, (INT_MIN, INT_MAX))
        if not lo <= r <= hi:
            raise Fault("F002", line, f"whole-number overflow: the result does not fit in {ty or 'int'}")
        return SInt(r, ty) if ty else r

    def quantity_op(self, op, a, b, line):
        qa = a if isinstance(a, Quantity) else Quantity(a, {}) if isinstance(a, float) else None
        qb = b if isinstance(b, Quantity) else Quantity(b, {}) if isinstance(b, float) else None
        if op == "^" and isinstance(a, Quantity) and isinstance(b, int):
            return Quantity(a.v**b, {k: p * b for k, p in a.dims.items()})
        if qa is None or qb is None:
            raise CompileError(
                "E010",
                line,
                "int and a unit value are mixed",
                "Values with units are floats.",
                "Write the number with a fraction, such as 2.0.",
            )
        if op in ("+", "-", "<", "<=", ">", ">="):
            if qa.dims != qb.dims:
                from .values import unit_text

                raise CompileError(
                    "E012",
                    line,
                    "units do not match",
                    f"The left side is {unit_text(qa.dims)}. The right side is {unit_text(qb.dims)}.",
                    "Change one side so the units match.",
                )
            if op == "+":
                return Quantity(qa.v + qb.v, qa.dims)
            if op == "-":
                return Quantity(qa.v - qb.v, qa.dims)
            return {"<": qa.v < qb.v, "<=": qa.v <= qb.v, ">": qa.v > qb.v, ">=": qa.v >= qb.v}[op]
        if op == "*":
            dims = dict(qa.dims)
            for k, p in qb.dims.items():
                dims[k] = dims.get(k, 0) + p
            return Quantity(qa.v * qb.v, dims)
        if op == "/":
            dims = dict(qa.dims)
            for k, p in qb.dims.items():
                dims[k] = dims.get(k, 0) - p
            return Quantity(qa.v / qb.v, dims)
        raise CompileError("E005", line, f"{op} does not work on units")

    def elementwise(self, op, a, b, line):
        """S-TYP-33: math on each element, with NumPy broadcasting. Sizes that conflict are fault F009."""
        ra, rb = rank(a), rank(b)
        if ra > rb:  # the smaller shape lines up with the last axes of the larger one
            out = [self.binop(op, x, b, line) for x in a]
        elif rb > ra:
            out = [self.binop(op, a, y, line) for y in b]
        elif len(a) == len(b):
            out = [self.binop(op, x, y, line) for x, y in zip(a, b, strict=True)]
        elif len(a) == 1:
            out = [self.binop(op, a[0], y, line) for y in b]
        elif len(b) == 1:
            out = [self.binop(op, x, b[0], line) for x in a]
        else:
            raise Fault(
                "F009",
                line,
                f"array shapes do not match: an axis has {len(a)} items on the left and {len(b)} on the right",
            )
        self.alloc(out)
        return out

    def e_Range(self, e, env):
        lo, hi = self.eval(e.left, env), self.eval(e.right, env)
        if not all(isinstance(x, int) and not isinstance(x, bool) for x in (lo, hi)):
            raise CompileError("E005", e.line, "a range needs whole numbers", "a..b counts whole numbers.", "Use int values.")
        return range(int(lo), int(hi))

    def e_Is(self, e, env):
        v = self.eval(e.value, env)
        t = e.target
        if t.kind == "IsNull":
            return v is None
        inner = v.value if isinstance(v, Err) else v
        if t.kind == "IsType":
            n = t.type
            if n in ("int",):
                return isinstance(v, int) and not isinstance(v, bool)
            if n == "float":
                return isinstance(v, float)
            if n == "text":
                return isinstance(v, str)
            if n == "bool":
                return isinstance(v, bool)
            if isinstance(inner, EnumVal) and inner.enum == n:
                self.narrow(e.value, inner, env)
                return True
            if env.pkg is not None and n in env.pkg.types and not isinstance(v, Err):
                try:
                    conform(TypeCtx(self, env.pkg), v, env.pkg.types[n].type, "")
                    return True
                except ConformError:
                    return False
            return False
        if isinstance(inner, EnumVal) and inner.enum == t.enum and inner.variant == t.variant:
            self.narrow(e.value, inner, env)
            for pat, arg in zip(t.binds, inner.args, strict=False):
                self.bind(pat, arg, env, False, self.task.id, e.line)
            return True
        return False

    def narrow(self, node, inner, env):
        """S-CTL-3: inside the `if` block, a checked error value is the error itself."""
        if node.kind == "Name":
            cell = env.find(node.name)
            if cell is not None and isinstance(cell.value, Err):
                env.declare(node.name, inner, False, self.task.id)

    def e_As(self, e, env):
        v = self.eval(e.value, env)
        out = check_as(TypeCtx(self, env.pkg), v, e.type)
        if not isinstance(out, Err):
            self.alloc(out)
        return out

    def e_Or(self, e, env):
        v = self.eval(e.value, env)
        if v is not None and not isinstance(v, Err):
            return v
        for alt in e.alts:
            v2 = self.eval(alt, env)
            if v2 is not None and not isinstance(v2, Err):
                return v2
            v = v2
        a = e.action
        if a is None:
            return v
        if a.kind == "Return":
            raise ReturnSignal(v if a.value is None else self.eval(a.value, env))
        if a.kind == "Exit":
            self.do_exit(None if a.value is None else self.eval(a.value, env))
        if a.kind == "Skip":
            raise SkipSignal()
        if a.kind == "Stop":
            raise StopSignal()

    def e_Call(self, e, env):
        fn = self.eval(e.fn, env)
        args, cells = [], []
        for a in e.args:
            if a.kind == "Spread":
                args.extend(self.to_list(self.eval(a.value, env), a.line))
                cells.extend([None] * (len(args) - len(cells)))
            else:
                args.append(self.eval(a, env))
                cells.append(env.find(a.name) if a.kind == "Name" else None)
        return self.call_value(fn, args, e.line, cells)

    def call_value(self, fn, args, line, cells=None):
        if isinstance(fn, Overloads):
            fn = self.pick_overload(fn, args, line)
        if isinstance(fn, Builtin):
            if getattr(fn, "wants_cells", False):
                return fn.fn(self, args, line, cells or [None] * len(args))
            return fn.fn(self, args, line)
        if isinstance(fn, Closure):
            return self.call_closure(fn, args, line, cells)
        if isinstance(fn, Err):
            self.unchecked(line)
        raise CompileError(
            "E005", line, f"{show(fn)} is not a function", "Only functions can be called.", "Check the name before the parentheses."
        )

    def pick_overload(self, group, args, line):
        for clo in group:
            if not clo.params or not args:
                return clo
            t = clo.params[0].type
            if self.is_generic(t, clo):
                return clo
            try:
                conform(TypeCtx(self, clo.pkg), args[0], t, "")
                return clo
            except ConformError:
                continue
        raise CompileError(
            "E005", line, "no function fits this first argument", "Functions with this name take other types.", "Check the first argument."
        )

    def call_closure(self, c, args, line, cells=None):
        if c.stage is not None and self.fail_stage == c.stage:
            return Err(EnumVal("NodeError", "Unreachable", [c.stage]))
        scope = Scope(c.env, c.pkg)
        task = self.task.id
        params = c.params
        i = 0
        for _k, p in enumerate(params):
            if p.rest:
                rest = list(args[i:])
                scope.declare(p.pat.name, rest, False, task)
                i = len(args)
                continue
            if i < len(args):
                v = args[i]
                if p.mut:
                    cell = cells[i] if cells and i < len(cells) else None
                    if cell is None or not cell.mutable:
                        raise CompileError(
                            "E003",
                            line,
                            f"the input {p.pat.name} needs a let mut value",
                            "A mut input can change the caller's value.",
                            "Pass a value made with let mut.",
                        )
                    scope.vars[p.pat.name] = cell
                    i += 1
                    continue
            elif p.default is not None:
                v = self.eval(p.default, scope)
            elif p.optional or c.lam:
                v = None
            else:
                raise CompileError(
                    "E005",
                    line,
                    f"{c.name} needs the input {getattr(p.pat, 'name', '?')}",
                    f"{c.name} takes {len(params)} inputs.",
                    "Pass every input.",
                )
            i += 1
            if isinstance(v, Err):
                self.unchecked(line)
            if p.type is not None and v is not None and not self.is_generic(p.type, c):
                v = self.check_type(v, p.type, scope, line)
            self.bind(p.pat, v, scope, False, task, line)
        if c.is_gen:
            return GenStream(self, c, scope)
        prev_fn = getattr(self.local, "fn", None)
        prev_pkg = getattr(self.local, "pkg", None)
        self.local.pkg = c.pkg.name if c.pkg is not None else prev_pkg
        name = c.name
        st = self.stats["functions"].setdefault(name, {"calls": 0, "ms": 0.0, "bytes": 0})
        st["calls"] += 1
        t0 = self.task.clock
        self.local.fn = name
        self.task.hooks.append(None)
        result = None
        try:
            if c.lam and c.body.kind != "Block":
                result = self.eval(c.body, scope)
            else:
                try:
                    self.exec_body(c.body, scope)
                    if c.ret is not None and not self.is_void(c.ret):
                        raise CompileError(
                            "E007",
                            c.node.end_line if c.node is not None else line,
                            f"{name} can end without return",
                            "A function with a result type must return on every path.",
                            "Add a return at the end.",
                        )
                except ReturnSignal as r:
                    result = r.value
        except Fault as f:
            if c.isolate:
                result = Err(EnumVal("Fault", "Fault", [f.code, f.message]))
            else:
                raise
        finally:
            self.task.hooks.pop()
            self.local.fn = prev_fn
            self.local.pkg = prev_pkg
            st["ms"] += self.task.clock - t0
            if self.telemetry is not None and not c.lam:
                self.telemetry.span(f"fn {name}", t0, self.task.clock, None, package=self.local.pkg or "")
        return self.wrap_result(c, result, line)

    def is_void(self, t):
        return t.kind == "TName" and t.name == "void"

    def is_generic(self, t, c):
        names = c.tparams
        if not names:
            return False
        stack = [t]
        while stack:
            x = stack.pop()
            if x.kind == "TName" and (x.name in names or any(a.kind == "TName" and a.name in names for a in x.args)):
                return True
            for attr in ("elem", "inner", "base"):
                if hasattr(x, attr):
                    stack.append(getattr(x, attr))
            for attr in ("types", "params"):
                stack.extend(y for y in getattr(x, attr, []) if hasattr(y, "kind"))
        return False

    def wrap_result(self, c, v, line):
        if isinstance(v, Err):
            return v
        if v is None and c.err is not None and c.ret is not None and self.is_void(c.ret):
            return VOID
        if c.err is not None and self.is_error_value(v, c.err, c.pkg):
            return Err(v)
        if c.ret is not None and v is not None and not c.lam and not self.is_generic(c.ret, c) and not c.is_gen:
            v = self.check_type(v, c.ret, Scope(c.env, c.pkg), line)
        return v

    def is_error_value(self, v, t, pkg):
        if not isinstance(v, EnumVal):
            return False
        names = []
        stack = [t]
        while stack:
            x = stack.pop()
            if x.kind == "TUnion":
                stack.extend(x.types)
            elif x.kind == "TName":
                names.append(x.name)
        return v.enum in names or v.enum in ERROR_ENUMS and v.enum in names

    def need_bool(self, v, line):
        if not isinstance(v, bool):
            if isinstance(v, Err):
                self.unchecked(line)
            raise CompileError(
                "E005", line, "a condition must be true or false", f"The value is {show(v, True)}.", "Compare the value, for example x > 0."
            )

    def unchecked(self, line):
        raise CompileError(
            "E006",
            line,
            "this value can fail and is not checked",
            "It comes from a call or check that can fail.",
            "Add or after it, or check it with if ... is.",
        )
