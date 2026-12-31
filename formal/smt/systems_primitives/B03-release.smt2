; Exactly one release cannot underflow borrow count.
(set-option :timeout 10000)
(declare-const r Int)
(declare-const p Int)
(assert (and (> r 0) (>= p 0)))
(assert  (not (and (>= (- r 1) 0) (>= p 0))))
(check-sat)
