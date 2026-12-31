; Mark-before-enqueue of new distinct component vertex keeps queue within 32; uniqueness premise.
(set-option :timeout 15000)
(declare-const qsize Int)
(declare-const component Int)
(declare-const newsize Int)
(assert (and (<= 1 component 32) (<= 0 qsize) (< qsize component) (= newsize (+ qsize 1))))
(assert (not (<= newsize component 32)))
(check-sat)
