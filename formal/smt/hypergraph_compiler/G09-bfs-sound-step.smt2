; BFS discovery preserves reachability under exact adjacency.
(set-option :timeout 15000)
(declare-const reachable_parent Bool)
(declare-const edge Bool)
(declare-const reachable_child Bool)
(declare-const mark_new Bool)
(assert (and (=> (and reachable_parent edge) reachable_child) (= mark_new (and reachable_parent edge))))
(assert (not (=> mark_new reachable_child)))
(check-sat)
