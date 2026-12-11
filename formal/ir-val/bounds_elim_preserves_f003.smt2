; Alive2/Z3 Translation Validation: Bounds-Check Elimination Preserves F003
; Given loop invariant 0 <= i < n, eliminating runtime bounds check never suppresses F003.
(set-logic QF_LIA)
(declare-const i Int)
(declare-const n Int)
(assert (and (>= i 0) (< i n)))
(assert (or (< i 0) (>= i n))) ; negate bounds safety -> UNSAT
(check-sat)
