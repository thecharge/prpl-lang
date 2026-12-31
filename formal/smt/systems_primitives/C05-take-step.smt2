; Fused take cap never emits over limit and stops emitting when exhausted.
(set-option :timeout 10000)
(declare-const used Int)
(declare-const limit Int)
(declare-const i Int)
(declare-const keep Bool)
(assert (and (<= 0 used limit) (>= i 0)))
(assert  (not (and (<= 0 (ite (and keep (< used limit)) (+ used 1) used) limit) (=> (= used limit) (= (ite (and keep (< used limit)) (+ used 1) used) used)))))
(check-sat)
