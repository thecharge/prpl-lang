; A fixed component exceeding 10% of baseline prevents 10x even if all other work vanishes.
(set-option :timeout 10000)
(declare-const old Int)
(declare-const fixed Int)
(declare-const optimized Int)
(declare-const new Int)
(assert (and (> old 0) (>= optimized 0) (= new (+ fixed optimized)) (> (* 10 fixed) old)))
(assert  (not (> (* 10 new) old)))
(check-sat)
