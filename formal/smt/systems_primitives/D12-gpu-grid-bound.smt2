; Checked grid width times height at most 2^32 ensures flattened lane indices fit u32.
(set-option :timeout 10000)
(declare-const x Int)
(declare-const y Int)
(declare-const width Int)
(declare-const height Int)
(assert (and (> width 0) (> height 0) (<= 0 x) (< x width) (<= 0 y) (< y height) (<= (* width height) 4294967296)))
(assert  (not (and (<= 0 (+ x (* y width))) (< (+ x (* y width)) 4294967296))))
(check-sat)
