; Read acquisition preserves exclusive-writer exclusion.
(set-option :timeout 10000)
(declare-const r Int)
(declare-const p Int)
(declare-const w Bool)
(declare-const retired Bool)
(assert (and (>= r 0) (>= p 0) (=> w (= r 0)) (not retired) (not w)))
(assert  (not (and (>= (+ r 1) 0) (not w))))
(check-sat)
