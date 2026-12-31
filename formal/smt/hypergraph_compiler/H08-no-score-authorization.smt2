; Vector rank cannot itself authorize a rewrite.
(set-option :timeout 15000)
(declare-const score Int)
(declare-const level Int)
(declare-const legal Bool)
(declare-const selected Bool)
(assert (and (<= 0 score 1000) (<= 0 level 4) (= selected (and (= level 4) legal))))
(assert (not (=> (or (< level 4) (not legal)) (not selected))))
(check-sat)
