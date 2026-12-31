; SAT: using all-tail AND for invalidation misses a changed prerequisite.
(set-option :timeout 15000)
(declare-const a Bool)
(declare-const b Bool)
(declare-const d Bool)
(assert (and a (not b) (= d (and a b))))
(assert (not d))
(check-sat)
(get-model)
