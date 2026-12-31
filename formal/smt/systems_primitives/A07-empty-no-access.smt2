; An empty view has no accessible element even if base is null.
(set-option :timeout 10000)
(declare-const n Int)
(declare-const i Int)
(assert (and (= n 0) (<= 0 i)))
(assert  (not (not (< i n))))
(check-sat)
