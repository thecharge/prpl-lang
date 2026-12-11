; Negative Translation Validation Witness: Unsound Wrapping Fold Violating F002
; MUST return SAT (counterexample a = INT64_MAX, b = 1).
(set-logic QF_LIA)
(declare-const a Int)
(declare-const b Int)
(assert (= a 9223372036854775807))
(assert (= b 1))
(declare-const src_traps Bool)
(declare-const tgt_traps Bool)
(assert (= src_traps (> (+ a b) 9223372036854775807)))
(assert (= tgt_traps false)) ; buggy optimization dropped overflow trap
(assert (not (= src_traps tgt_traps)))
(check-sat)
