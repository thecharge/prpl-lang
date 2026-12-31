; CSR prefix is monotone, bounded and fits i64.
(set-option :timeout 15000)
(declare-const v Int)
(declare-const n Int)
(declare-const o Int)
(define-fun root ((v Int)) Int (* (div v 32) 32))
(define-fun end ((v Int) (n Int)) Int (ite (< (+ (root v) 32) n) (+ (root v) 32) n))
(define-fun active ((v Int) (s Int)) Bool (and (= (root v) (root s)) (>= v s)))
(define-fun deg ((v Int) (n Int)) Int (ite (= v (root v)) (- (end v n) (root v) 1) (ite (< (+ v 1) (end v n)) 1 0)))
(define-fun edge ((u Int) (v Int)) Bool (and (> v (root v)) (or (= u (- v 1)) (= u (root v)))))

(assert (and (<= 0 v) (< v n) (<= 0 o (* 31 v)) (<= n 262144)))
(assert (not (and (<= 0 o (+ o (deg v n)) (* 31 (+ v 1))) (<= (+ o (deg v n)) 8126464))))
(check-sat)
