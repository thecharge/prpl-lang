; Induction along arbitrary path in a closed marked set proves completeness.
(set-option :timeout 15000)
(declare-const reached_parent Bool)
(declare-const edge Bool)
(declare-const marked_parent Bool)
(declare-const marked_child Bool)
(assert (and (=> reached_parent marked_parent) (=> (and marked_parent edge) marked_child)))
(assert (not (=> (and reached_parent edge) marked_child)))
(check-sat)
