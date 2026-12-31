; Unsigned×signed dot correction is algebraically exact.
(set-option :timeout 10000)
(declare-const a Int)
(declare-const b Int)
(assert (and (<= (- 128) a 127) (<= (- 128) b 127)))
(assert  (not (and (<= 0 (+ a 128) 255) (= (- (* (+ a 128) b) (* 128 b)) (* a b)))))
(check-sat)
