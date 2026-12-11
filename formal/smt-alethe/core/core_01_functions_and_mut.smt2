; PRPL Core Proof 1 (B-PRF-2): Functions and let mut SSA monotonicity (expect: unsat)
; expect: unsat
(set-logic QF_LIA)
(declare-const x0 Int)
(declare-const x1 Int)
(declare-const delta Int)
(assert (> delta 0))
(assert (= x1 (+ x0 delta)))
; Negated goal: let mut x += delta with delta > 0 fails to strictly increase x.
(assert (<= x1 x0))
(check-sat)
