; Theorem P2: No Use-After-Free via Granule Generation Counter (expect: unsat)
; expect: unsat
(set-logic QF_LIA)
(declare-const ptr_gen Int)
(declare-const slot_gen Int)
(declare-const freed Bool)
(declare-const access_ok Bool)
; Free increments slot generation strictly above old ptr_gen.
(assert (=> freed (> slot_gen ptr_gen)))
; Dereference requires matching generation.
(assert (= access_ok (= ptr_gen slot_gen)))
; Negated goal: slot is freed yet dereference succeeds.
(assert freed)
(assert access_ok)
(check-sat)
