; Exact 64-bit bit-vector Translation Validation: Dead-Branch Pruning Refinement
; When condition folds to constant true/false, pruning the dead branch preserves
; exact return value and fault code across all 64-bit inputs.
(set-logic QF_BV)
(declare-const a (_ BitVec 64))
(declare-const b (_ BitVec 64))
(declare-const fa (_ BitVec 8))
(declare-const fb (_ BitVec 8))
(declare-const cond Bool)
(assert (= cond true))
(define-fun src_val () (_ BitVec 64) (ite cond a b))
(define-fun src_flt () (_ BitVec 8) (ite cond fa fb))
(assert (or (not (= src_val a)) (not (= src_flt fa))))
(check-sat)
