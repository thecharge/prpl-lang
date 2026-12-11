; Theorem P4: Wait-Effect Monotonicity (S-EXE-3) (expect: unsat)
; Wait levels: 0 = Sync, 1 = MayWait. Fixpoint requires caller >= callee.
; expect: unsat
(set-logic QF_LIA)
(declare-const caller_wait Int)
(declare-const callee_wait Int)
(assert (or (= caller_wait 0) (= caller_wait 1)))
(assert (or (= callee_wait 0) (= callee_wait 1)))
(assert (>= caller_wait callee_wait))
; Negated goal: Sync caller calls MayWait callee.
(assert (= caller_wait 0))
(assert (= callee_wait 1))
(check-sat)
