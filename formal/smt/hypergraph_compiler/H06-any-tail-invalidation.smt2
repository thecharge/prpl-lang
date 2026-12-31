; Any changed prerequisite invalidates a computation edge; not AND of changed tails.
(set-option :timeout 15000)
(declare-const dirty_a Bool)
(declare-const dirty_b Bool)
(declare-const dirty_c Bool)
(declare-const dirty_head Bool)
(assert (= dirty_head (or dirty_a dirty_b dirty_c)))
(assert (not (and (=> dirty_a dirty_head) (=> dirty_b dirty_head) (=> dirty_c dirty_head))))
(check-sat)
