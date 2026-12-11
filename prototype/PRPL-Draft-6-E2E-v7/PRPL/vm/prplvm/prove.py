"""`prove` blocks (S-VER-1 to S-VER-5): bounded symbolic execution, solved with Z3.

Whole numbers are exact bit-vectors (S-VER-3). Every +, -, and * adds an overflow obligation,
because an overflow is fault F002. Loops unroll up to the bound (S-VER-4).
"""

import copy
import z3

from .values import SIZED


class Unsupported(Exception):
    pass


class SInt:
    """A symbolic whole number with its PRPL type."""

    def __init__(self, e, ty="int"):
        self.e, self.ty = e, ty

    @property
    def signed(self):
        return not self.ty.startswith("u")


def width(ty):
    lo, hi = SIZED.get(ty, (-(2**63), 2**63 - 1))
    return (hi - lo).bit_length()


class State:
    def __init__(self):
        self.env, self.path, self.obligations = {}, [], []

    def fork(self):
        s = State()
        s.env = {k: (copy.copy(v[0]) if isinstance(v[0], (list, dict)) else v[0], v[1]) for k, v in self.env.items()}
        s.path = list(self.path)
        s.obligations = self.obligations  # shared list
        return s


class Prover:
    def __init__(self, pkg, bound=8):
        self.pkg, self.bound = pkg, bound
        self.fns = {}
        for _, prog in pkg.files:
            for item in prog.items:
                if item.kind == "FnDecl" and item.body is not None:
                    self.fns[item.name] = item
        self.symbols = []
        self.counter = 0
        self.bound_hit = False

    # ---- values
    def lit(self, v, ty="int"):
        if isinstance(v, bool):
            return z3.BoolVal(v)
        if isinstance(v, int):
            return SInt(z3.BitVecVal(v & ((1 << width(ty)) - 1), width(ty)), ty)
        if isinstance(v, float):
            return z3.FPVal(v, z3.Float64())
        raise Unsupported(f"the value {v!r}")

    def fresh(self, name, t):
        """A value that can be anything of type t, plus the limits of t as assumptions."""
        k = t.kind
        if k == "TLimits":
            v, cons = self.fresh(name, t.base)
            cons = list(cons)
            for bound, op in ((t.lo, "ge"), (t.hi, "le")):
                if bound is None or isinstance(bound, tuple):
                    continue
                b = self.lit(bound, v.ty).e
                if op == "ge":
                    cons.append(v.e >= b if v.signed else z3.UGE(v.e, b))
                else:
                    cons.append(v.e <= b if v.signed else z3.ULE(v.e, b))
            return v, cons
        if k == "TName":
            if t.name in ("int",) or t.name in SIZED:
                ty = t.name
                e = z3.BitVec(name, width(ty))
                self.symbols.append((name, e, ty))
                return SInt(e, ty), []
            if t.name == "bool":
                e = z3.Bool(name)
                self.symbols.append((name, e, "bool"))
                return e, []
            if t.name == "float":
                e = z3.FP(name, z3.Float64())
                self.symbols.append((name, e, "float"))
                return e, []
            decl = self.pkg.types.get(t.name) if hasattr(self.pkg, "types") and self.pkg.types else None
            if decl is None:
                for _, prog in self.pkg.files:
                    for item in prog.items:
                        if item.kind == "TypeDecl" and item.name == t.name:
                            decl = item
            if decl is not None:
                return self.fresh(name, decl.type)
        if k == "TRecord":
            out, cons = {}, []
            for f in t.fields:
                v, c = self.fresh(f"{name}.{f.name}", f.type)
                out[f.name] = v
                cons += c
            return out, cons
        if k == "TArray" and len(t.dims) == 1 and isinstance(t.dims[0], int):
            out, cons = [], []
            for i in range(t.dims[0]):
                v, c = self.fresh(f"{name}[{i}]", t.elem)
                out.append(v)
                cons += c
            return out, cons
        raise Unsupported(f"any() for the type {t.kind}")

    # ---- execution
    def exec_block(self, stmts, states):
        """Run statements on each state. Returns (running states, returned [(state, value)])."""
        returned = []
        for s in stmts:
            nxt = []
            for st in states:
                r, ret = self.exec_stmt(s, st)
                nxt += r
                returned += ret
            states = nxt
            if not states:
                break
        return states, returned

    def exec_stmt(self, s, st):
        k = s.kind
        if k == "Let":
            if s.value.kind == "Call" and s.value.fn.kind == "Name" and s.value.fn.name == "any":
                name = getattr(s.pat, "name", f"v{self.counter}")
                v, cons = self.fresh(name, s.type)
                st.path += cons
            else:
                out = []
                for st2, v in self.eval(s.value, st):
                    self.bind(s.pat, v, st2, s.mut)
                    out.append(st2)
                return out, []
            self.bind(s.pat, v, st, s.mut)
            return [st], []
        if k == "Assign":
            out = []
            for st2, v in self.eval(s.value, st):
                target = s.target
                if s.op != "=":
                    for st3, cur in self.eval(target, st2):
                        v = self.arith(s.op[0], cur, v, st3, s.line)
                if target.kind == "Name":
                    st2.env[target.name] = (v, True)
                elif target.kind == "Index" and target.value.kind == "Name":
                    idx = self.concrete(target.items[0], st2)
                    lst = list(st2.env[target.value.name][0])
                    lst[idx] = v
                    st2.env[target.value.name] = (lst, True)
                elif target.kind == "Field" and target.value.kind == "Name":
                    rec = dict(st2.env[target.value.name][0])
                    rec[target.name] = v
                    st2.env[target.value.name] = (rec, True)
                else:
                    raise Unsupported("this assignment")
                out.append(st2)
            return out, []
        if k == "ExprStmt":
            e = s.expr
            if e.kind == "Call" and e.fn.kind == "Name" and e.fn.name in ("assert", "assume"):
                out = []
                for st2, c in self.eval(e.args[0], st):
                    if e.fn.name == "assume":
                        st2.path.append(c)
                    else:
                        st2.obligations.append((list(st2.path), c, f"the assert on line {e.line}", e.line))
                    out.append(st2)
                return out, []
            if e.kind == "For":
                return self.exec_for(e, st)
            return [x[0] for x in self.eval(e, st)], []
        if k == "If":
            out, rets = [], []
            for st2, c in self.eval(s.cond, st):
                if isinstance(c, bool):
                    c = z3.BoolVal(c)
                a, b = st2.fork(), st2.fork()
                a.path.append(c)
                b.path.append(z3.Not(c))
                r1, ret1 = self.exec_block(s.then.stmts, [a])
                out += r1
                rets += ret1
                if s.els is not None:
                    stmts = [s.els] if s.els.kind == "If" else s.els.stmts
                    r2, ret2 = self.exec_block(stmts, [b])
                    out += r2
                    rets += ret2
                else:
                    out.append(b)
            return out, rets
        if k == "For":
            return self.exec_for(s, st)
        if k == "Return":
            if s.value is None:
                return [], [(st, None)]
            return [], [(st2, v) for st2, v in self.eval(s.value, st)]
        raise Unsupported(f"the statement {k}")

    def exec_for(self, e, st):
        if e.form == "each":
            items = self.concrete(e.iter, st)
            states, rets = [st], []
            for item in items:
                nxt = []
                for s2 in states:
                    s2 = s2.fork()
                    self.bind(e.pat, self.lit(item) if isinstance(item, int) else item, s2, False)
                    r, ret = self.exec_block(e.body.stmts, [s2])
                    nxt += r
                    rets += ret
                states = nxt
            return states, rets
        if e.form == "cond":
            states, done, rets = [st], [], []
            for _ in range(self.bound):
                nxt = []
                for s2 in states:
                    for s3, c in self.eval(e.cond, s2):
                        a, b = s3.fork(), s3.fork()
                        a.path.append(c)
                        b.path.append(z3.Not(c))
                        done.append(b)
                        r, ret = self.exec_block(e.body.stmts, [a])
                        nxt += r
                        rets += ret
                states = nxt
                if not states:
                    break
            if states:
                self.bound_hit = True
            return done, rets
        raise Unsupported("a forever loop")

    def bind(self, pat, v, st, mut):
        if pat.kind == "PName":
            st.env[pat.name] = (v, mut)
        elif pat.kind == "PRecord":
            for f in pat.fields:
                if f.kind == "PField":
                    self.bind(f.pat, v[f.key], st, mut)
        elif pat.kind == "PList":
            for i, el in enumerate(pat.elems):
                if el.kind == "PElem":
                    self.bind(el.pat, v[i], st, mut)
        else:
            raise Unsupported("this pattern")

    def concrete(self, e, st):
        if e.kind == "Num":
            return e.value
        if e.kind == "Range":
            return range(self.concrete(e.left, st), self.concrete(e.right, st))
        if e.kind == "Name" and e.name in st.env:
            v = st.env[e.name][0]
            if isinstance(v, SInt):
                v2 = z3.simplify(v.e)
                if z3.is_bv_value(v2):
                    return v2.as_signed_long() if v.signed else v2.as_long()
            if isinstance(v, list):
                return v
        raise Unsupported("a loop bound or index that is not a constant")

    # ---- expressions: each returns a list of (state, value)
    def eval(self, e, st):
        k = e.kind
        if k == "Num":
            return [(st, self.lit(e.value))]
        if k == "Bool":
            return [(st, z3.BoolVal(e.value))]
        if k == "Name":
            if e.name in st.env:
                return [(st, st.env[e.name][0])]
            raise Unsupported(f"the name {e.name}")
        if k == "List":
            vals = []
            for x in e.elems:
                ((st, v),) = self.eval(x, st)
                vals.append(v)
            return [(st, vals)]
        if k == "Record":
            rec = {}
            for f in e.fields:
                if f.kind == "Spread":
                    ((st, v),) = self.eval(f.value, st)
                    rec.update(v)
                else:
                    ((st, v),) = self.eval(f.value, st)
                    rec[f.key] = v
            return [(st, rec)]
        if k == "Field":
            return [(s2, v[e.name]) for s2, v in self.eval(e.value, st)]
        if k == "Index":
            out = []
            for s2, v in self.eval(e.value, st):
                idx = self.concrete(e.items[0], s2)
                out.append((s2, v[idx]))
            return out
        if k == "Unary":
            out = []
            for s2, v in self.eval(e.value, st):
                if e.op == "!":
                    out.append((s2, z3.Not(v)))
                else:
                    out.append((s2, self.arith("-", self.lit(0, v.ty), v, s2, e.line)))
            return out
        if k == "Bin":
            if e.op in ("&&", "||"):
                ((s2, a),) = self.eval(e.left, st)
                ((s2, b),) = self.eval(e.right, s2)
                return [(s2, z3.And(a, b) if e.op == "&&" else z3.Or(a, b))]
            ((s2, a),) = self.eval(e.left, st)
            ((s2, b),) = self.eval(e.right, s2)
            if e.op in ("==", "!="):
                eq = self.equal(a, b)
                return [(s2, eq if e.op == "==" else z3.Not(eq))]
            if e.op in ("<", "<=", ">", ">="):
                return [(s2, self.compare(e.op, a, b))]
            return [(s2, self.arith(e.op, a, b, s2, e.line))]
        if k == "Call":
            return self.call(e, st)
        raise Unsupported(f"the expression {k}")

    def equal(self, a, b):
        if isinstance(a, dict):
            return z3.And([self.equal(a[key], b[key]) for key in a]) if a else z3.BoolVal(True)
        if isinstance(a, list):
            if len(a) != len(b):
                return z3.BoolVal(False)
            return z3.And([self.equal(x, y) for x, y in zip(a, b, strict=True)]) if a else z3.BoolVal(True)
        a, b = self.align(a, b)
        return (a.e if isinstance(a, SInt) else a) == (b.e if isinstance(b, SInt) else b)

    def align(self, a, b):
        if isinstance(a, SInt) and isinstance(b, SInt) and a.e.size() != b.e.size():
            ty = a.ty if a.ty != "int" else b.ty
            if a.ty == "int":
                a = SInt(z3.Extract(width(ty) - 1, 0, a.e) if a.e.size() > width(ty) else z3.ZeroExt(width(ty) - a.e.size(), a.e), ty)
            else:
                b = SInt(z3.Extract(width(ty) - 1, 0, b.e) if b.e.size() > width(ty) else z3.ZeroExt(width(ty) - b.e.size(), b.e), ty)
        return a, b

    def compare(self, op, a, b):
        a, b = self.align(a, b)
        if isinstance(a, SInt):
            x, y, signed = a.e, b.e, a.signed and b.signed
            if signed:
                return {"<": x < y, "<=": x <= y, ">": x > y, ">=": x >= y}[op]
            return {"<": z3.ULT(x, y), "<=": z3.ULE(x, y), ">": z3.UGT(x, y), ">=": z3.UGE(x, y)}[op]
        return {"<": a < b, "<=": a <= b, ">": a > b, ">=": a >= b}[op]

    def arith(self, op, a, b, st, line):
        a, b = self.align(a, b)
        if not isinstance(a, SInt):
            rm = z3.RNE()
            return {"+": z3.fpAdd(rm, a, b), "-": z3.fpSub(rm, a, b), "*": z3.fpMul(rm, a, b), "/": z3.fpDiv(rm, a, b)}[op]
        x, y, signed, ty = a.e, b.e, a.signed and b.signed, a.ty if a.ty != "int" else b.ty
        msg = f"a whole-number overflow (F002) on line {line}"
        if op == "+":
            st.obligations.append(
                (
                    list(st.path),
                    z3.And(z3.BVAddNoOverflow(x, y, signed), z3.BVAddNoUnderflow(x, y) if signed else z3.BoolVal(True)),
                    msg,
                    line,
                )
            )
            return SInt(x + y, ty)
        if op == "-":
            st.obligations.append(
                (
                    list(st.path),
                    z3.And(z3.BVSubNoUnderflow(x, y, signed), z3.BVSubNoOverflow(x, y) if signed else z3.BoolVal(True)),
                    msg,
                    line,
                )
            )
            return SInt(x - y, ty)
        if op == "*":
            st.obligations.append(
                (
                    list(st.path),
                    z3.And(z3.BVMulNoOverflow(x, y, signed), z3.BVMulNoUnderflow(x, y) if signed else z3.BoolVal(True)),
                    msg,
                    line,
                )
            )
            return SInt(x * y, ty)
        if op == "%":
            st.obligations.append((list(st.path), y != 0, f"a division by zero (F004) on line {line}", line))
            return SInt(z3.SRem(x, y) if signed else z3.URem(x, y), ty)
        raise Unsupported(f"the operator {op}")

    def call(self, e, st):
        f = e.fn
        if f.kind == "Field" and f.value.kind == "Name" and f.value.name == "bits":
            args = []
            for a in e.args:
                ((st, v),) = self.eval(a, st)
                args.append(v)
            return [(st, self.bits(f.name, args))]
        if f.kind != "Name" or f.name not in self.fns:
            raise Unsupported(f"the call {getattr(f, 'name', '?')}")
        fn = self.fns[f.name]
        args = []
        for a in e.args:
            ((st, v),) = self.eval(a, st)
            args.append(v)
        inner = st.fork()
        inner.env = {}
        for p, v in zip(fn.params, args, strict=False):
            self.bind(p.pat, v, inner, p.mut)
        running, returned = self.exec_block(fn.body.stmts, [inner])
        if running and fn.ret is not None:
            pass
        if not returned:
            raise Unsupported(f"{fn.name} has no return that the prover can follow")
        base = len(st.path)
        value = returned[-1][1]
        for s2, v in reversed(returned[:-1]):
            cond = z3.And(s2.path[base:]) if len(s2.path) > base else z3.BoolVal(True)
            value = self.ite(cond, v, value)
        return [(st, value)]

    def ite(self, c, a, b):
        if isinstance(a, dict):
            return {k: self.ite(c, a[k], b[k]) for k in a}
        if isinstance(a, list):
            if len(a) != len(b):
                raise Unsupported("lists whose length depends on a condition")
            return [self.ite(c, x, y) for x, y in zip(a, b, strict=True)]
        if isinstance(a, SInt):
            a, b = self.align(a, b)
            return SInt(z3.If(c, a.e, b.e), a.ty)
        return z3.If(c, a, b)

    def bits(self, name, args):
        args = [self.align(SInt(a.e, "u64"), SInt(z3.BitVecVal(0, 64), "u64"))[0] if isinstance(a, SInt) else a for a in args]
        x = [a.e for a in args]
        if name == "wrap_add":
            return SInt(x[0] + x[1], "u64")
        if name == "wrap_sub":
            return SInt(x[0] - x[1], "u64")
        if name == "wrap_mul":
            return SInt(x[0] * x[1], "u64")
        if name == "add_carry":
            wide = z3.ZeroExt(2, x[0]) + z3.ZeroExt(2, x[1]) + z3.ZeroExt(2, x[2])
            return {"sum": SInt(z3.Extract(63, 0, wide), "u64"), "carry": SInt(z3.ZeroExt(62, z3.Extract(65, 64, wide)), "u64")}
        raise Unsupported(f"bits.{name}")


def describe(model, symbols):
    parts = []
    for name, e, ty in symbols:
        v = model.eval(e, model_completion=True)
        if ty == "bool":
            parts.append(f"{name} = {str(v).lower()}")
        elif ty == "float":
            parts.append(f"{name} = {v}")
        else:
            n = v.as_long()
            if not ty.startswith("u") and n >= 2 ** (width(ty) - 1):
                n -= 2 ** width(ty)
            parts.append(f"{name} = {n}")
    return ", ".join(parts)


def prove_block(pkg, block, bound):
    p = Prover(pkg, bound)
    st = State()
    try:
        p.exec_block(block.body.stmts, [st])
    except Unsupported as u:
        return "unknown", f"The prover cannot follow {u}."
    for path, cond, what, _line in st.obligations:
        s = z3.Solver()
        s.set("timeout", 20000)
        s.add(*path)
        s.add(z3.Not(cond))
        r = s.check()
        if r == z3.sat:
            return (
                "counterexample",
                f"Counterexample: {describe(s.model(), p.symbols)}.\n{what[0].upper() + what[1:]} is false for these values."
                if what.startswith("the assert")
                else f"Counterexample: {describe(s.model(), p.symbols)}.\nThese values cause {what}.",
            )
        if r == z3.unknown:
            return "unknown", "The solver ran out of time."
    note = f" (loops checked up to {bound} rounds)" if p.bound_hit else ""
    return "proved", f"{len(st.obligations)} obligations{note}"


def prove_file(loader, entry, args):
    blocks = [item for _, prog in entry.files for item in prog.items if item.kind == "Prove"]
    failed = 0
    for b in blocks:
        status, detail = prove_block(entry, b, args.bound)
        if status == "proved":
            print(f"PROVED {b.name}: {detail}")
        else:
            failed += 1
            print(f"{'FAILED' if status == 'counterexample' else 'UNKNOWN'} {b.name} (line {b.line})\n{detail}")
            if status == "counterexample":
                print("Fix: add assume(...) for the values you expect, or fix the code.")
    print(f"{len(blocks) - failed} proved, {failed} not proved")
    return 0 if failed == 0 else 1
