; Negative control for P5: unindexed shared mutation breaks commutativity (expect: sat)
; expect: sat
(set-logic QF_LIA)
(declare-const r0 Int)
(declare-const r1 Int)
(assert (not (= r0 r1)))
(check-sat)
