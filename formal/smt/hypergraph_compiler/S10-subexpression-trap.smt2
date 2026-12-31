; SAT: (x+1)-(x+1) simplification erases overflowing operand evaluation under checked semantics.
(set-option :timeout 15000)
(declare-const x Int)
(declare-const v Int)
(assert (and (= x 9223372036854775807) (= v (+ x 1))))
(assert (> v 9223372036854775807))
(check-sat)
(get-model)
