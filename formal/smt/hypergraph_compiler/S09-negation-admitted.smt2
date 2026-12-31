; Double negation is valid when intermediate negation fits.
(set-option :timeout 15000)
(declare-const x Int)
(assert (<= (- 9223372036854775807) x 9223372036854775807))
(assert (not (and (<= (- 9223372036854775807) (- x) 9223372036854775807) (= (- (- x)) x))))
(check-sat)
