; Any signed i8 product fits i32 with absolute bound 16384.
(set-option :timeout 10000)
(declare-const a Int)
(declare-const b Int)
(assert (and (<= (- 128) a 127) (<= (- 128) b 127)))
(assert  (not (<= (- 16384) (* a b) 16384)))
(check-sat)
