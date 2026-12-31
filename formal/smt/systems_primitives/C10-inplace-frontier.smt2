; Read element i before write at written <= i; no later source element overwritten by stable compaction.
(set-option :timeout 10000)
(declare-const i Int)
(declare-const written Int)
(declare-const n Int)
(assert (and (<= 0 written i) (< i n)))
(assert  (not (and (<= written i) (<= (+ written 1) (+ i 1)) (< written n))))
(check-sat)
