; Map is total and bounded on exact input domain.
(set-option :timeout 15000)
(declare-const x Int)
(declare-const w Int)
(assert (and (<= 0 x 1262143) (= w (+ (mod x 1024) 1))))
(assert (not (<= 1 w 1024)))
(check-sat)
