; Inductive exact i32 accumulation for dimension <=4096, independent of lane grouping.
(set-option :timeout 10000)
(declare-const n Int)
(declare-const prefix Int)
(declare-const a Int)
(declare-const b Int)
(assert (and (<= 0 n 4095) (<= (* (- 16384) n) prefix (* 16384 n)) (<= (- 128) a 127) (<= (- 128) b 127)))
(assert  (not (and (<= (* (- 16384) (+ n 1)) (+ prefix (* a b)) (* 16384 (+ n 1))) (<= (- 2147483648) (+ prefix (* a b)) 2147483647))))
(check-sat)
