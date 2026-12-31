; All n and seeds: suffix predicate is exact topological recurrence for OR-invalidation hyperedges.
(set-option :timeout 15000)
(declare-const v Int)
(declare-const s Int)
(declare-const n Int)
(define-fun root ((v Int)) Int (* (div v 32) 32))
(define-fun end ((v Int) (n Int)) Int (ite (< (+ (root v) 32) n) (+ (root v) 32) n))
(define-fun active ((v Int) (s Int)) Bool (and (= (root v) (root s)) (>= v s)))
(define-fun deg ((v Int) (n Int)) Int (ite (= v (root v)) (- (end v n) (root v) 1) (ite (< (+ v 1) (end v n)) 1 0)))
(define-fun edge ((u Int) (v Int)) Bool (and (> v (root v)) (or (= u (- v 1)) (= u (root v)))))

(assert (and (<= 1 n 262144) (<= 0 v) (< v n) (<= 0 s) (< s n)))
(assert (not (= (active v s) (or (= v s) (and (> v (root v)) (or (active (- v 1) s) (active (root v) s)))))))
(check-sat)
