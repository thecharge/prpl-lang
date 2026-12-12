; PRPL Core Proof 1 (B-PRF-2): Functions and let mut SSA monotonicity + frame preservation (expect: unsat)
; Models a 2-step function call mutating x (x0 -> x1 -> x2) while preserving unmodified y (y1 = y0).
; expect: unsat
(set-logic QF_LIA)
(declare-const x0 Int)
(declare-const x1 Int)
(declare-const x2 Int)
(declare-const y0 Int)
(declare-const y1 Int)
(declare-const delta1 Int)
(declare-const delta2 Int)
(assert (> delta1 0))
(assert (>= delta2 0))
(assert (= x1 (+ x0 delta1)))
(assert (= x2 (+ x1 delta2)))
(assert (= y1 y0))
; Negated safety goal: x fails to strictly increase OR unmodified frame binding y changed.
(assert (or (<= x2 x0) (not (= y1 y0))))
(check-sat)
