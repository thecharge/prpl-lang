; Atomic admission transfers credits without violating global bound.
(set-option :timeout 10000)
(declare-const used Int)
(declare-const credits Int)
(declare-const n Int)
(declare-const cap Int)
(assert (and (>= cap 0) (= (+ used credits) cap) (>= used 0) (>= credits 0) (<= 0 n credits)))
(assert  (not (and (>= (- credits n) 0) (>= (+ used n) 0) (= (+ (+ used n) (- credits n)) cap))))
(check-sat)
