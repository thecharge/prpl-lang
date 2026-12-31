; For k full materializing stages, intermediate writes are at least 2N bytes-width; fusion removes stage arrays, not final output.
(set-option :timeout 10000)
(declare-const n Int)
(declare-const k Int)
(declare-const w Int)
(assert (and (> n 0) (>= k 2) (> w 0)))
(assert  (not (>= (* k n w) (* 2 n w))))
(check-sat)
