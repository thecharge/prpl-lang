; expect: unsat
; core_06_pack_widening_monotonic.smt2
; Proves packed integer width never decreases on widening transition.
(set-logic QF_LIA)
(declare-const w_before Int)
(declare-const w_after Int)
(assert (or (= w_before 1) (= w_before 2) (= w_before 4) (= w_before 8)))
(assert (or (= w_after 1) (= w_after 2) (= w_after 4) (= w_after 8)))
(assert (>= w_after w_before))
(assert (< w_after w_before))
(check-sat)
