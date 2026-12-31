; Checked generation prevents stale-handle equality until exhaustion; refuse wrap.
(set-option :timeout 10000)
(declare-const old Int)
(declare-const new Int)
(declare-const max Int)
(assert (and (<= 0 old) (< old max) (= new (+ old 1))))
(assert  (not (and (> new old) (<= new max) (not (= new old)))))
(check-sat)
