; Proof 24: Cluster Hot/Cold Layout Disjointness & Debt Modularity Mutual Exclusion
; Proves:
; 1. Every function belongs to exactly one section: hot (.text.hot.c<id>) iff cluster_id > 0,
;    cold (.text.cold) iff cluster_id == 0 (no overlap, no unplaced function).
; 2. Debt advisor SPLIT and JOIN recommendations are mutually exclusive:
;    SPLIT requires conductance phi > phi_max AND modularity gain dQ_split > 0;
;    JOIN requires cut ratio gamma > gamma_max AND conductance phi <= phi_max.
(set-logic QF_LIA)

(declare-const cluster_id Int)
(declare-const is_hot Bool)
(declare-const is_cold Bool)

(declare-const phi Int)
(declare-const phi_max Int)
(declare-const dq_split Int)
(declare-const gamma Int)
(declare-const gamma_max Int)
(declare-const recommend_split Bool)
(declare-const recommend_join Bool)

(assert (>= cluster_id 0))
(assert (= is_hot (> cluster_id 0)))
(assert (= is_cold (= cluster_id 0)))

(assert (= recommend_split (and (> phi phi_max) (> dq_split 0))))
(assert (= recommend_join (and (<= phi phi_max) (> gamma gamma_max))))

; Negated safety property:
; - Function placed in both hot and cold, or neither, OR
; - Both SPLIT and JOIN recommended simultaneously.
(assert (or (and is_hot is_cold)
            (and (not is_hot) (not is_cold))
            (and recommend_split recommend_join)))

(check-sat)
(exit)
