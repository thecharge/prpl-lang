; Quantized candidate can be pruned only with valid error interval and strict cutoff; not a guarantee of ANN recall.
(set-option :timeout 10000)
(declare-const estimate Int)
(declare-const error Int)
(declare-const score Int)
(declare-const cut Int)
(assert (and (>= error 0) (<= (- estimate error) score (+ estimate error)) (< (+ estimate error) cut)))
(assert  (not (< score cut)))
(check-sat)
