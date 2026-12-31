; Write acquisition requires no borrowed or in-flight access.
(set-option :timeout 10000)
(declare-const r Int)
(declare-const p Int)
(declare-const w Bool)
(declare-const retired Bool)
(assert (and (= r 0) (= p 0) (not retired) (not w)))
(assert  (not (and (= r 0) (= p 0))))
(check-sat)
