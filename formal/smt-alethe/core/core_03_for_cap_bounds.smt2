; PRPL Core Proof 3 (B-PRF-2): for/cap range bounds safety (expect: unsat)
; expect: unsat
(set-logic QF_LIA)
(declare-const i Int)
(declare-const start Int)
(declare-const end Int)
(assert (>= start 0))
(assert (>= i start))
(assert (< i end))
; Negated goal: loop index i is negative or >= end.
(assert (or (< i 0) (>= i end)))
(check-sat)
