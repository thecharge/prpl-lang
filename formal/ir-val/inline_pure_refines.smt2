; Alive2/Z3 Translation Validation: Leaf Sync Inlining Refinement
; f(x) = x * 2 + 1 inlined at call site f(arg) produces identical result for all arg.
(set-logic QF_LIA)
(declare-const arg Int)
(declare-const src_res Int)
(declare-const tgt_res Int)
(assert (= src_res (+ (* arg 2) 1)))
(assert (= tgt_res (+ (* arg 2) 1)))
(assert (not (= src_res tgt_res)))
(check-sat)
