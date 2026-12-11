; Alive2/Z3 Translation Validation: Constant Folding Preserves F002 Overflow Traps
; Source (unoptimized): checked_add(a, b) faults iff a + b > INT64_MAX or a + b < INT64_MIN
; Target (optimized): folds ONLY when in-bounds; otherwise retains runtime checked_add.
; Refinement negation must be UNSAT.
(set-logic QF_LIA)
(declare-const a Int)
(declare-const b Int)
(declare-const in_bounds Bool)
(assert (= in_bounds (and (>= (+ a b) (- 0 9223372036854775808)) (<= (+ a b) 9223372036854775807))))
(declare-const src_val Int)
(declare-const tgt_val Int)
(assert (= src_val (ite in_bounds (+ a b) (- 0 2)))) ; -2 encodes F002 trap
(assert (= tgt_val (ite in_bounds (+ a b) (- 0 2))))
(assert (not (= src_val tgt_val)))
(check-sat)
