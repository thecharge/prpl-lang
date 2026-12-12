; Negative 64-bit bit-vector Translation Validation Witness:
; Off-by-one precondition (0 <= i <= len) does NOT prevent F003 (i == len faults!).
; MUST return SAT with concrete witness i == len.
(set-logic QF_BV)
(declare-const i (_ BitVec 64))
(declare-const len (_ BitVec 64))
(assert (bvsge i #x0000000000000000))
(assert (bvsle i len))
(assert (bvsge len #x0000000000000000))
; Source faults iff i < 0 || i >= len; buggy target never faults
(define-fun src_f003 () Bool (or (bvslt i #x0000000000000000) (bvsge i len)))
(assert src_f003)
(check-sat)
