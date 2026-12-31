; Every dependency is forward and confined to its 32-node component.
(set-option :timeout 15000)
(declare-const u Int)
(declare-const v Int)
(declare-const n Int)
(define-fun root ((v Int)) Int (* (div v 32) 32))
(define-fun end ((v Int) (n Int)) Int (ite (< (+ (root v) 32) n) (+ (root v) 32) n))
(define-fun active ((v Int) (s Int)) Bool (and (= (root v) (root s)) (>= v s)))
(define-fun deg ((v Int) (n Int)) Int (ite (= v (root v)) (- (end v n) (root v) 1) (ite (< (+ v 1) (end v n)) 1 0)))
(define-fun edge ((u Int) (v Int)) Bool (and (> v (root v)) (or (= u (- v 1)) (= u (root v)))))

(assert (and (<= 0 u) (< u n) (<= 0 v) (< v n) (edge u v)))
(assert (not (and (< u v) (= (root u) (root v)))))
(check-sat)
