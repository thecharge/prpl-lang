; Eager staging performs positive temporary element traffic; fused generator-reduction needs no intermediate arrays under admitted schedule.
(set-option :timeout 15000)
(declare-const n Int)
(declare-const k Int)
(declare-const eager Int)
(declare-const fused Int)
(assert (and (> n 0) (<= 0 k n) (= eager (+ (* 2 n) (* 4 k))) (= fused 0)))
(assert (not (> eager fused)))
(check-sat)
