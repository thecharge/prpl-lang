; Subtraction-first cap avoids overflow and maintains quota.
(set-option :timeout 10000)
(declare-const used Int)
(declare-const n Int)
(declare-const budget Int)
(assert (and (<= 0 used budget) (<= 0 n (- budget used))))
(assert  (not (<= 0 (+ used n) budget)))
(check-sat)
