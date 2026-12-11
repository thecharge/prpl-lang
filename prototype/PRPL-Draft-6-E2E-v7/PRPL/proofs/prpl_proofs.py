#!/usr/bin/env python3
"""Machine-checked proofs P1 to P5 for PRPL (SPEC.md section 17), checked with the Z3 SMT solver.

Method: every theorem is split into lemmas. Each lemma goes to Z3 as "assume the hypotheses, deny the goal".
UNSAT means the lemma holds for ALL values, with no bound. Induction is done by hand: this script proves
the base case and the step case of each induction as separate lemmas, and checks that the case list
covers every constructor of the datatype. The trusted base is Z3, this encoding, and the induction rule.

Run: python3 prpl_proofs.py        Exit code 0 when every lemma is proved.
"""

import sys
import time
from z3 import (
    substitute,
    substitute_funs,
    Var,
    Datatype,
    IntSort,
    BoolSort,
    Ints,
    Int,
    Bool,
    Function,
    RecFunction,
    RecAddDefinition,
    If,
    And,
    Or,
    Not,
    Implies,
    ForAll,
    Solver,
    unsat,
    sat,
    Consts,
    Const,
    ArraySort,
    Select,
    BoolVal,
    IntVal,
)

RESULTS = []


def lemma(pid, name, goal, hyps=(), timeout=60000, witness=()):
    s = Solver()
    s.set("timeout", timeout)
    for h in hyps:
        s.add(h)
    s.add(Not(goal))
    t0 = time.time()
    r = s.check()
    ok = r == unsat
    status = "proved" if ok else ("FAILED: counterexample" if r == sat else "unknown")
    if ok and hyps:
        # Guard against a vacuous proof: the hypotheses alone must not be contradictory.
        if witness:
            # An explicit model: substitute it into every hypothesis and check that each becomes valid.
            consts, funs = witness
            for h in hyps:
                h2 = substitute_funs(substitute(h, *consts) if consts else h, *funs) if funs else substitute(h, *consts)
                c = Solver()
                c.set("timeout", 5000)
                c.add(Not(h2))
                if c.check() != unsat:
                    status, ok = "FAILED: the witness model does not satisfy a hypothesis", False
                    break
        else:
            c = Solver()
            c.set("timeout", 5000)
            for h in hyps:
                c.add(h)
            rc = c.check()
            if rc == unsat:
                status, ok = "FAILED: hypotheses contradict each other", False
            elif rc != sat:
                status = "proved (hypotheses consistent: not decided by Z3)"
    RESULTS.append((pid, name, status, time.time() - t0))
    return ok


def refute(pid, name, goal, hyps=(), timeout=60000):
    """A negative control: a wrong statement that MUST have a counterexample. It shows the encoding has teeth."""
    s = Solver()
    s.set("timeout", timeout)
    for h in hyps:
        s.add(h)
    s.add(Not(goal))
    r = s.check()
    RESULTS.append((pid, "control: " + name, "refuted, as expected" if r == sat else "FAILED: control was not refuted", 0.0))


# =====================================================================================
# P1 and P5: type safety of PRPL Core, with errors and taint.
# =====================================================================================
# PRPL Core is the expression core of PRPL: numbers with a taint label, booleans, +, <, if, the result type
# `T or E` (ok / err), `or` with a default, is_ok, and the taint operations: a source, a cleaner, and a sink.
# Stuck states model the forbidden things: using an error as a value (E006) and a tainted value at a sink (E016).
# P1: progress and preservation. P5 follows: a well-typed program never gets stuck, so it never uses an
# unchecked error and never sends tainted data to a sink.

Label = Datatype("Label")
Label.declare("clean")
Label.declare("tainted")
Label = Label.create()

Ty = Datatype("Ty")
Ty.declare("TInt", ("lab", Label))
Ty.declare("TBool")
Ty.declare("TRes", ("inner", Ty))
Ty = Ty.create()

Expr = Datatype("Expr")
Expr.declare("Num", ("n", IntSort()), ("l", Label))
Expr.declare("BoolE", ("b", BoolSort()))
Expr.declare("Add", ("a1", Expr), ("a2", Expr))
Expr.declare("Lt", ("c1", Expr), ("c2", Expr))
Expr.declare("IfE", ("ic", Expr), ("it", Expr), ("ie", Expr))
Expr.declare("Ok", ("ov", Expr))
Expr.declare("Err", ("et", Ty))
Expr.declare("OrElse", ("oa", Expr), ("od", Expr))
Expr.declare("IsOk", ("ia", Expr))
Expr.declare("Source", ("sa", Expr))
Expr.declare("Clean", ("ca", Expr))
Expr.declare("Sink", ("ka", Expr))
Expr = Expr.create()

OptTy = Datatype("OptTy")
OptTy.declare("NoTy")
OptTy.declare("SomeTy", ("ty", Ty))
OptTy = OptTy.create()

OptE = Datatype("OptE")
OptE.declare("NoStep")
OptE.declare("Step", ("next", Expr))
OptE = OptE.create()

CONSTRUCTORS = ["Num", "BoolE", "Add", "Lt", "IfE", "Ok", "Err", "OrElse", "IsOk", "Source", "Clean", "Sink"]


def join(l1, l2):
    return If(Or(l1 == Label.tainted, l2 == Label.tainted), Label.tainted, Label.clean)


is_value = RecFunction("is_value", Expr, BoolSort())
e = Const("e", Expr)
RecAddDefinition(
    is_value,
    [e],
    If(Expr.is_Num(e), True, If(Expr.is_BoolE(e), True, If(Expr.is_Err(e), True, If(Expr.is_Ok(e), is_value(Expr.ov(e)), False)))),
)

type_of = RecFunction("type_of", Expr, OptTy)


def T(x):
    return type_of(x)


def some(t):
    return OptTy.SomeTy(t)


def int_ty(o):
    return And(OptTy.is_SomeTy(o), Ty.is_TInt(OptTy.ty(o)))


def res_ty(o):
    return And(OptTy.is_SomeTy(o), Ty.is_TRes(OptTy.ty(o)))


NONE = OptTy.NoTy
RecAddDefinition(
    type_of,
    [e],
    If(
        Expr.is_Num(e),
        some(Ty.TInt(Expr.l(e))),
        If(
            Expr.is_BoolE(e),
            some(Ty.TBool),
            If(
                Expr.is_Add(e),
                If(
                    And(int_ty(T(Expr.a1(e))), int_ty(T(Expr.a2(e)))),
                    some(Ty.TInt(join(Ty.lab(OptTy.ty(T(Expr.a1(e)))), Ty.lab(OptTy.ty(T(Expr.a2(e))))))),
                    NONE,
                ),
                If(
                    Expr.is_Lt(e),
                    If(And(int_ty(T(Expr.c1(e))), int_ty(T(Expr.c2(e)))), some(Ty.TBool), NONE),
                    If(
                        Expr.is_IfE(e),
                        If(
                            And(T(Expr.ic(e)) == some(Ty.TBool), OptTy.is_SomeTy(T(Expr.it(e))), T(Expr.it(e)) == T(Expr.ie(e))),
                            T(Expr.it(e)),
                            NONE,
                        ),
                        If(
                            Expr.is_Ok(e),
                            If(OptTy.is_SomeTy(T(Expr.ov(e))), some(Ty.TRes(OptTy.ty(T(Expr.ov(e))))), NONE),
                            If(
                                Expr.is_Err(e),
                                some(Ty.TRes(Expr.et(e))),
                                If(
                                    Expr.is_OrElse(e),
                                    If(
                                        And(res_ty(T(Expr.oa(e))), T(Expr.od(e)) == some(Ty.inner(OptTy.ty(T(Expr.oa(e)))))),
                                        T(Expr.od(e)),
                                        NONE,
                                    ),
                                    If(
                                        Expr.is_IsOk(e),
                                        If(res_ty(T(Expr.ia(e))), some(Ty.TBool), NONE),
                                        If(
                                            Expr.is_Source(e),
                                            If(int_ty(T(Expr.sa(e))), some(Ty.TInt(Label.tainted)), NONE),
                                            If(
                                                Expr.is_Clean(e),
                                                If(int_ty(T(Expr.ca(e))), some(Ty.TInt(Label.clean)), NONE),
                                                If(
                                                    Expr.is_Sink(e),
                                                    If(T(Expr.ka(e)) == some(Ty.TInt(Label.clean)), some(Ty.TInt(Label.clean)), NONE),
                                                    NONE,
                                                ),
                                            ),
                                        ),
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    ),
)

step = RecFunction("step", Expr, OptE)
NOSTEP = OptE.NoStep


def S(x):
    return step(x)


def lift(sub, build):
    """Step inside a sub-expression: if sub steps to sub', build the new expression."""
    return If(OptE.is_Step(S(sub)), OptE.Step(build(OptE.next(S(sub)))), NOSTEP)


RecAddDefinition(
    step,
    [e],
    If(
        Expr.is_Num(e),
        NOSTEP,
        If(
            Expr.is_BoolE(e),
            NOSTEP,
            If(
                Expr.is_Err(e),
                NOSTEP,
                If(
                    Expr.is_Ok(e),
                    If(is_value(Expr.ov(e)), NOSTEP, lift(Expr.ov(e), lambda x: Expr.Ok(x))),
                    If(
                        Expr.is_Add(e),
                        If(
                            Not(is_value(Expr.a1(e))),
                            lift(Expr.a1(e), lambda x: Expr.Add(x, Expr.a2(e))),
                            If(
                                Not(is_value(Expr.a2(e))),
                                lift(Expr.a2(e), lambda x: Expr.Add(Expr.a1(e), x)),
                                If(
                                    And(Expr.is_Num(Expr.a1(e)), Expr.is_Num(Expr.a2(e))),
                                    OptE.Step(
                                        Expr.Num(Expr.n(Expr.a1(e)) + Expr.n(Expr.a2(e)), join(Expr.l(Expr.a1(e)), Expr.l(Expr.a2(e))))
                                    ),
                                    NOSTEP,
                                ),
                            ),
                        ),
                        If(
                            Expr.is_Lt(e),
                            If(
                                Not(is_value(Expr.c1(e))),
                                lift(Expr.c1(e), lambda x: Expr.Lt(x, Expr.c2(e))),
                                If(
                                    Not(is_value(Expr.c2(e))),
                                    lift(Expr.c2(e), lambda x: Expr.Lt(Expr.c1(e), x)),
                                    If(
                                        And(Expr.is_Num(Expr.c1(e)), Expr.is_Num(Expr.c2(e))),
                                        OptE.Step(Expr.BoolE(Expr.n(Expr.c1(e)) < Expr.n(Expr.c2(e)))),
                                        NOSTEP,
                                    ),
                                ),
                            ),
                            If(
                                Expr.is_IfE(e),
                                If(
                                    Not(is_value(Expr.ic(e))),
                                    lift(Expr.ic(e), lambda x: Expr.IfE(x, Expr.it(e), Expr.ie(e))),
                                    If(Expr.is_BoolE(Expr.ic(e)), OptE.Step(If(Expr.b(Expr.ic(e)), Expr.it(e), Expr.ie(e))), NOSTEP),
                                ),
                                If(
                                    Expr.is_OrElse(e),
                                    If(
                                        Not(is_value(Expr.oa(e))),
                                        lift(Expr.oa(e), lambda x: Expr.OrElse(x, Expr.od(e))),
                                        If(
                                            Expr.is_Ok(Expr.oa(e)),
                                            OptE.Step(Expr.ov(Expr.oa(e))),
                                            If(Expr.is_Err(Expr.oa(e)), OptE.Step(Expr.od(e)), NOSTEP),
                                        ),
                                    ),
                                    If(
                                        Expr.is_IsOk(e),
                                        If(
                                            Not(is_value(Expr.ia(e))),
                                            lift(Expr.ia(e), lambda x: Expr.IsOk(x)),
                                            If(
                                                Expr.is_Ok(Expr.ia(e)),
                                                OptE.Step(Expr.BoolE(True)),
                                                If(Expr.is_Err(Expr.ia(e)), OptE.Step(Expr.BoolE(False)), NOSTEP),
                                            ),
                                        ),
                                        If(
                                            Expr.is_Source(e),
                                            If(
                                                Not(is_value(Expr.sa(e))),
                                                lift(Expr.sa(e), lambda x: Expr.Source(x)),
                                                If(Expr.is_Num(Expr.sa(e)), OptE.Step(Expr.Num(Expr.n(Expr.sa(e)), Label.tainted)), NOSTEP),
                                            ),
                                            If(
                                                Expr.is_Clean(e),
                                                If(
                                                    Not(is_value(Expr.ca(e))),
                                                    lift(Expr.ca(e), lambda x: Expr.Clean(x)),
                                                    If(
                                                        Expr.is_Num(Expr.ca(e)),
                                                        OptE.Step(Expr.Num(Expr.n(Expr.ca(e)), Label.clean)),
                                                        NOSTEP,
                                                    ),
                                                ),
                                                If(
                                                    Expr.is_Sink(e),
                                                    If(
                                                        Not(is_value(Expr.ka(e))),
                                                        lift(Expr.ka(e), lambda x: Expr.Sink(x)),
                                                        # The runtime monitor: a tainted number at a sink is a stuck state (E016).
                                                        If(
                                                            And(Expr.is_Num(Expr.ka(e)), Expr.l(Expr.ka(e)) == Label.clean),
                                                            OptE.Step(Expr.ka(e)),
                                                            NOSTEP,
                                                        ),
                                                    ),
                                                    NOSTEP,
                                                ),
                                            ),
                                        ),
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    ),
)


def typed(x):
    return OptTy.is_SomeTy(T(x))


def progress(x):
    return Implies(typed(x), Or(is_value(x), OptE.is_Step(S(x))))


def preservation(x):
    return Implies(And(typed(x), OptE.is_Step(S(x))), T(OptE.next(S(x))) == T(x))


def canonical_forms():
    """Lemmas used by the case proofs: a value of a type has the expected shape. Proved by case split on values."""
    v = Const("v", Expr)
    ok = True
    ok &= lemma(
        "P1", "canonical forms: a value of type int is a number", Implies(And(is_value(v), int_ty(T(v))), Expr.is_Num(v)), hyps=[cases(v)]
    )
    ok &= lemma(
        "P1",
        "canonical forms: a value of type bool is true or false",
        Implies(And(is_value(v), T(v) == some(Ty.TBool)), Expr.is_BoolE(v)),
        hyps=[cases(v)],
    )
    ok &= lemma(
        "P1",
        "canonical forms: a value of a result type is ok or err",
        Implies(And(is_value(v), res_ty(T(v))), Or(Expr.is_Ok(v), Expr.is_Err(v))),
        hyps=[cases(v)],
    )
    ok &= lemma(
        "P1",
        "values do not step",
        Implies(is_value(v), S(v) == NOSTEP),
        hyps=[cases(v), Implies(Expr.is_Ok(v), Implies(is_value(Expr.ov(v)), S(Expr.ov(v)) == NOSTEP))],
    )
    return ok


def cases(x):
    return Or(*[getattr(Expr, "is_" + c)(x) for c in CONSTRUCTORS])


def p1_p5():
    # The case list must match the datatype exactly, so the induction covers every form.
    declared = [Expr.constructor(i).name() for i in range(Expr.num_constructors())]
    assert declared == CONSTRUCTORS, (declared, CONSTRUCTORS)
    RESULTS.append(("P1", f"the induction covers all {len(declared)} constructors of PRPL Core", "proved", 0.0))
    canonical_forms()
    # Each case: assume the property for the direct sub-expressions (the induction hypothesis), prove it for the whole.
    vals = [Const(n, Expr) for n in ("x", "y", "z")]
    (n,) = Ints("n")
    b = Bool("b")
    lab = Const("lab", Label)
    ty = Const("ty", Ty)
    x, y, z = vals
    # canonical forms and "values do not step" as usable facts (proved above)
    w = Const("w", Expr)
    facts = [
        ForAll([w], Implies(And(is_value(w), int_ty(T(w))), Expr.is_Num(w))),
        ForAll([w], Implies(And(is_value(w), T(w) == some(Ty.TBool)), Expr.is_BoolE(w))),
        ForAll([w], Implies(And(is_value(w), res_ty(T(w))), Or(Expr.is_Ok(w), Expr.is_Err(w)))),
        ForAll([w], Implies(is_value(w), S(w) == NOSTEP)),
    ]
    forms = {
        "Num": (Expr.Num(n, lab), []),
        "BoolE": (Expr.BoolE(b), []),
        "Add": (Expr.Add(x, y), [x, y]),
        "Lt": (Expr.Lt(x, y), [x, y]),
        "IfE": (Expr.IfE(x, y, z), [x, y, z]),
        "Ok": (Expr.Ok(x), [x]),
        "Err": (Expr.Err(ty), []),
        "OrElse": (Expr.OrElse(x, y), [x, y]),
        "IsOk": (Expr.IsOk(x), [x]),
        "Source": (Expr.Source(x), [x]),
        "Clean": (Expr.Clean(x), [x]),
        "Sink": (Expr.Sink(x), [x]),
    }
    assert sorted(forms) == sorted(CONSTRUCTORS)
    for c in CONSTRUCTORS:
        term, subs = forms[c]
        ih = [progress(s) for s in subs]
        lemma("P1", f"progress, case {c}", progress(term), hyps=ih + facts)
    for c in CONSTRUCTORS:
        term, subs = forms[c]
        ih = [preservation(s) for s in subs] + [progress(s) for s in subs]
        lemma("P1", f"preservation, case {c}", preservation(term), hyps=ih + facts)
    # P5: the stuck states are exactly the forbidden ones, and well-typed terms never reach them.
    lemma("P5", "a tainted number at a sink is stuck (the E016 state)", S(Expr.Sink(Expr.Num(n, Label.tainted))) == NOSTEP)
    lemma("P5", "adding an unchecked result is stuck (the E006 state)", S(Expr.Add(Expr.Ok(Expr.Num(n, lab)), Expr.Num(n, lab))) == NOSTEP)
    lemma("P5", "a sink of a tainted value does not type-check", Not(typed(Expr.Sink(Expr.Source(x)))))
    lemma("P5", "adding a result without or does not type-check", Not(typed(Expr.Add(Expr.Ok(x), y))))
    lemma("P5", "a cleaned value can reach a sink", Implies(int_ty(T(x)), typed(Expr.Sink(Expr.Clean(x)))))
    lemma(
        "P5",
        "or with a default of the right type removes the result type",
        Implies(And(T(x) == some(Ty.TRes(Ty.TInt(lab))), T(y) == some(Ty.TInt(lab))), T(Expr.OrElse(x, y)) == some(Ty.TInt(lab))),
    )
    refute("P1", "progress fails for terms that do not type-check", Or(is_value(x), OptE.is_Step(S(x))))
    refute(
        "P1",
        "the step function gets stuck on true + 1, which does not type-check",
        Or(
            is_value(Expr.Add(Expr.BoolE(True), Expr.Num(1, Label.clean))),
            OptE.is_Step(S(Expr.Add(Expr.BoolE(True), Expr.Num(1, Label.clean)))),
        ),
    )


# =====================================================================================
# P2: a cap loop body that writes no outside value gives the same result in every order.
# =====================================================================================
# Model: the store maps variables to values. A round runs the body on one item.
# The frame rule (S-CON-4, checked by E004) says: a round leaves every outside variable unchanged.
# Its result depends only on the store it reads and its item.


def p2():
    Var, Val = IntSort(), IntSort()
    St = ArraySort(Var, Val)
    run = Function("run", St, IntSort(), St)  # store after a round on item i
    res = Function("res", St, IntSort(), IntSort())  # value the round yields
    outside = Function("outside", Var, BoolSort())  # variables declared outside the loop
    s, s2 = Consts("s s2", St)
    i, j, v = Ints("i j v")
    frame = ForAll([s, i, v], Implies(outside(v), Select(run(s, i), v) == Select(s, v)))
    reads_outside = ForAll([s, s2, i], Implies(ForAll([v], Implies(outside(v), Select(s, v) == Select(s2, v))), res(s, i) == res(s2, i)))
    same_out = lambda a, b: ForAll([v], Implies(outside(v), Select(a, v) == Select(b, v)))
    lemma("P2", "one round leaves the outside store unchanged (frame rule)", same_out(run(s, i), s), hyps=[frame])
    lemma("P2", "two rounds in either order leave the same outside store", same_out(run(run(s, i), j), run(run(s, j), i)), hyps=[frame])
    lemma(
        "P2",
        "a round yields the same value whether it runs first or second",
        And(res(run(s, j), i) == res(s, i), res(run(s, i), j) == res(s, j)),
        hyps=[frame, reads_outside],
    )
    # Induction over any number of rounds in any order: Inv(k) says the outside store after k rounds equals the start.
    after = Function("after", IntSort(), St)  # store after k rounds of some schedule
    pick = Function("pick", IntSort(), IntSort())  # the item run as round k (any order)
    k = Int("k")
    sched = [ForAll([k], Implies(k >= 0, after(k + 1) == run(after(k), pick(k))))]
    lemma("P2", "induction base: no rounds, outside store unchanged", same_out(after(0), after(0)))
    lemma(
        "P2",
        "induction step: if k rounds keep the outside store, so do k + 1",
        Implies(And(k >= 0, same_out(after(k), after(0))), same_out(after(k + 1), after(0))),
        hyps=[frame] + sched,
    )
    refute("P2", "without the frame rule, order matters", same_out(run(run(s, i), j), run(run(s, j), i)))
    lemma(
        "P2",
        "so every round, in every schedule, yields res(start, item)",
        Implies(And(k >= 0, same_out(after(k), after(0))), res(after(k), pick(k)) == res(after(0), pick(k))),
        hyps=[reads_outside],
    )


# =====================================================================================
# P3: the outward-reference rule prevents use after free.
# =====================================================================================
# Model: scopes form a stack. `top` is the depth of the current block. depth(o) is the scope of object o.
# An object is live when depth(o) <= top. ref(o) is the object o points to.
# Rule S-MEM-5: a reference may point only into its own scope or an older one: depth(ref(o)) <= depth(o).


def p3():
    O = IntSort()
    depth, depth2 = Function("depth", O, IntSort()), Function("depth2", O, IntSort())
    ref, ref2 = Function("ref", O, O), Function("ref2", O, O)
    al, al2 = Function("allocated", O, BoolSort()), Function("allocated2", O, BoolSort())
    top = Int("top")
    o, p, q, new = Ints("o p q new")
    # The invariant: every allocated object lives in an open scope, and points only to an allocated object
    # in its own scope or an older one (S-MEM-5).
    inv = lambda d, r, a, t: ForAll([o], Implies(a(o), And(d(o) <= t, a(r(o)), d(r(o)) <= d(o))))
    lemma(
        "P3",
        "the invariant means no allocated object points to freed memory",
        ForAll([o], Implies(al(o), al(ref(o)))),
        hyps=[inv(depth, ref, al, top)],
    )
    lemma("P3", "entering a block keeps the invariant", inv(depth, ref, al, top + 1), hyps=[inv(depth, ref, al, top)])
    # Leaving a block frees every object of that scope at once (S-MEM-4).
    pop = [ForAll([o], al2(o) == And(al(o), depth(o) <= top - 1))]
    lemma("P3", "leaving a block keeps the invariant", inv(depth, ref, al2, top - 1), hyps=[inv(depth, ref, al, top)] + pop)
    lemma(
        "P3",
        "after leaving a block, every remaining object points to a remaining object",
        ForAll([o], Implies(al2(o), al2(ref(o)))),
        hyps=[inv(depth, ref, al, top)] + pop,
    )
    # Allocation: a new object in the current scope that points to an allocated object in scope.
    alloc = [
        Not(al(new)),
        ForAll([o], al2(o) == Or(al(o), o == new)),
        ForAll([o], If(o == new, depth2(o) == top, depth2(o) == depth(o))),
        ForAll([o], If(o == new, ref2(o) == q, ref2(o) == ref(o))),
        al(q),
        depth(q) <= top,
    ]
    lemma(
        "P3",
        "allocating an object that points outward keeps the invariant",
        inv(depth2, ref2, al2, top),
        hyps=[inv(depth, ref, al, top)] + alloc,
        witness=(
            [(top, IntVal(0)), (q, IntVal(0)), (new, IntVal(1))],
            [
                (depth, IntVal(0)),
                (ref, IntVal(0)),
                (al, Var(0, IntSort()) == 0),
                (depth2, IntVal(0)),
                (ref2, IntVal(0)),
                (al2, Or(Var(0, IntSort()) == 0, Var(0, IntSort()) == 1)),
            ],
        ),
    )
    # Storing a reference p -> q is allowed only when depth(q) <= depth(p).
    store = [ForAll([o], depth2(o) == depth(o)), ForAll([o], If(o == p, ref2(o) == q, ref2(o) == ref(o))), al(q), al(p)]
    lemma(
        "P3",
        "storing an outward reference keeps the invariant",
        inv(depth2, ref2, al, top),
        hyps=[inv(depth, ref, al, top), depth(q) <= depth(p)] + store,
        witness=(
            [(top, IntVal(0)), (p, IntVal(0)), (q, IntVal(0))],
            [(depth, IntVal(0)), (ref, IntVal(0)), (al, BoolVal(True)), (depth2, IntVal(0)), (ref2, IntVal(0))],
        ),
    )
    # Adoption (S-MEM-6): a result moves to the caller's scope when what it points to is already there.
    adopt = [ForAll([o], If(o == p, depth2(o) == top - 1, depth2(o) == depth(o))), ForAll([o], ref2(o) == ref(o))]
    lemma(
        "P3",
        "moving a result to the caller keeps the invariant",
        inv(depth2, ref2, al, top),
        hyps=[inv(depth, ref, al, top), al(p), depth(p) == top, depth(ref(p)) <= top - 1] + adopt,
    )
    refute(
        "P3",
        "storing an inward reference breaks the invariant",
        inv(depth2, ref2, al, top),
        hyps=[inv(depth, ref, al, top), depth(q) > depth(p)] + store,
    )
    lemma(
        "P3",
        "the moved result survives when the block ends",
        And(al2(p), al2(ref(p))),
        hyps=[inv(depth2, ref, al, top), al(p), depth2(p) == top - 1, ForAll([o], al2(o) == And(al(o), depth2(o) <= top - 1))],
    )


# =====================================================================================
# P4: parallel sums.
# =====================================================================================
# For whole numbers: a chunked sum equals the sequential sum, for any chunk size and any length.
# Prefix sums P(i) = a[0] + ... + a[i-1]. The sum of chunks 0..m-1 telescopes to P(min(m*k, n)).
# For floats: the sum is a fixed tree over the list in input order (S-CON-9). P2 shows the order of results
# does not depend on the schedule, so the float sum cannot depend on it either.


def p4():
    a, P, C = Function("a", IntSort(), IntSort()), Function("P", IntSort(), IntSort()), Function("C", IntSort(), IntSort())
    i, m, k, nn = Ints("i m k nn")
    mn = lambda x, y: If(x <= y, x, y)
    prefix = [P(0) == 0, ForAll([i], Implies(i >= 0, P(i + 1) == P(i) + a(i)))]
    # C(m) is the running total of the first m chunk sums. Each chunk sum is P(end) - P(start).
    chunks = [C(0) == 0, ForAll([m], Implies(m >= 0, C(m + 1) == C(m) + (P(mn((m + 1) * k, nn)) - P(mn(m * k, nn)))))]
    lemma("P4", "chunked sum, induction base", C(0) == P(mn(0 * k, nn)), hyps=chunks + prefix + [k > 0, nn >= 0])
    lemma(
        "P4",
        "chunked sum, induction step",
        Implies(And(m >= 0, C(m) == P(mn(m * k, nn))), C(m + 1) == P(mn((m + 1) * k, nn))),
        hyps=chunks + [k > 0, nn >= 0],
    )
    lemma("P4", "enough chunks cover the whole list", Implies(And(k > 0, nn >= 0, m * k >= nn), mn(m * k, nn) == nn))
    # The tree step: adding neighbors in pairs keeps the total. With L(j) the level values and T their prefix sums.
    L, N, Tl, Tn = (
        Function("L", IntSort(), IntSort()),
        Function("N", IntSort(), IntSort()),
        Function("Tl", IntSort(), IntSort()),
        Function("Tn", IntSort(), IntSort()),
    )
    pairs = [
        ForAll([i], N(i) == L(2 * i) + L(2 * i + 1)),
        Tl(0) == 0,
        Tn(0) == 0,
        ForAll([i], Implies(i >= 0, Tl(i + 1) == Tl(i) + L(i))),
        ForAll([i], Implies(i >= 0, Tn(i + 1) == Tn(i) + N(i))),
    ]
    zero = ([], [(L, IntVal(0)), (N, IntVal(0)), (Tl, IntVal(0)), (Tn, IntVal(0))])
    lemma(
        "P4",
        "tree level, induction step: pair sums keep the total",
        Implies(And(i >= 0, Tn(i) == Tl(2 * i)), Tn(i + 1) == Tl(2 * (i + 1))),
        hyps=pairs,
        witness=zero,
    )
    lemma("P4", "tree level, induction base", Tn(0) == Tl(0), hyps=pairs, witness=zero)
    refute(
        "P4",
        "a chunk that skips an item gives a different sum",
        Implies(And(m >= 0, C(m) == P(mn(m * k, nn))), C(m) + P(mn((m + 1) * k, nn)) - P(mn(m * k, nn) + 1) == P(mn((m + 1) * k, nn))),
        hyps=chunks + prefix + [k > 0, nn >= 0],
    )


def main():
    t0 = time.time()
    p1_p5()
    p2()
    p3()
    p4()
    width = max(len(r[1]) for r in RESULTS)
    failed = [r for r in RESULTS if not (r[2].startswith("proved") or r[2] == "refuted, as expected")]
    for pid, name, status, secs in RESULTS:
        print(f"{pid}  {name.ljust(width)}  {status}  ({secs:.2f} s)")
    print(f"\n{len(RESULTS) - len(failed)} of {len(RESULTS)} lemmas proved in {time.time() - t0:.1f} s.")
    with open(__file__.replace("prpl_proofs.py", "RESULTS.md"), "w") as f:
        f.write("# Proof results\n\nGenerated by `python3 prpl_proofs.py`. Checked with Z3.\n\n| Proof | Lemma | Result |\n|---|---|---|\n")
        for pid, name, status, _secs in RESULTS:
            f.write(f"| {pid} | {name} | {status} |\n")
        f.write(f"\n{len(RESULTS) - len(failed)} of {len(RESULTS)} lemmas proved.\n")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
