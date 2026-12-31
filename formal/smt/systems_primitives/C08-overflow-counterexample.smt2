; SAT: eliminating +1-1 can eliminate an observable overflow fault.
(set-option :timeout 10000)
(declare-const x Int)
(assert (= x 9223372036854775807))
(assert (and (> (+ x 1) 9223372036854775807) (= (- (+ x 1) 1) x)))
(check-sat)
(get-model)
