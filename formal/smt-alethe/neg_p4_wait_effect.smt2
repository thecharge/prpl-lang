; Negative control for P4: MayWait caller calling MayWait callee IS allowed (expect: sat)
; expect: sat
(set-logic QF_LIA)
(declare-const caller_wait Int)
(declare-const callee_wait Int)
(assert (= caller_wait 1))
(assert (= callee_wait 1))
(assert (>= caller_wait callee_wait))
(check-sat)
