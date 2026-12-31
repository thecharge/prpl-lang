; Every source element is nonnegative and fits signed-i64.
(set-option :timeout 15000)
(declare-const n Int)
(declare-const seed Int)
(declare-const i Int)
(declare-const x Int)
(assert (and (<= 1 n 262144) (<= 0 seed 1000000) (<= 0 i) (< i n) (= x (+ i seed))))
(assert (not (<= 0 x 1262143)))
(check-sat)
