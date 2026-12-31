; SAT: removing double negation can erase an intermediate checked overflow for INT64_MIN.
(set-option :timeout 15000)
(declare-const x Int)
(assert (= x (- 9223372036854775808)))
(assert (> (- x) 9223372036854775807))
(check-sat)
(get-model)
