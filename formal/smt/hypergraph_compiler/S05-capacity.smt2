; Filter writes at most once per input; capacity n suffices.
(set-option :timeout 15000)
(declare-const i Int)
(declare-const n Int)
(declare-const j Int)
(assert (and (<= 0 j i) (< i n)))
(assert (not (and (< j n) (<= (+ j 1) (+ i 1)))))
(check-sat)
