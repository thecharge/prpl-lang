; Theorem P1: Region Escape Freedom (expect: unsat)
; A pointer allocated in child region r_child (depth > r_parent) cannot be stored into r_parent.
; expect: unsat
(set-logic QF_LIA)
(declare-const depth_parent Int)
(declare-const depth_child Int)
(declare-const can_store Bool)
; Region discipline axiom: store allowed iff target depth >= source depth.
(assert (= can_store (>= depth_parent depth_child)))
; Hypothesis: child is strictly nested inside parent.
(assert (> depth_child depth_parent))
; Negated safety goal: assume an escaping store succeeds.
(assert can_store)
(check-sat)
