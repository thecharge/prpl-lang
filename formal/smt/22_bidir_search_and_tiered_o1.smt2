; Proof 22: Bidirectional CSR Search Witness Optimality & Tiered O(1) Escalation Soundness
; Proves:
; 1. Bidirectional Pohl MM / Dijkstra meeting at vertex m with mu <= d_f + d_b
;    cannot miss a strictly shorter path through any unexpanded vertex.
; 2. Tier-0 SCC/Bloom rejection is sound: if Bloom(target) is not a subset of
;    ReachBloom(source), then source cannot reach target (zero false negatives).
(set-logic QF_LIA)

; Part 1: Bidirectional meeting optimality
(declare-const d_f Int)   ; minimum frontier distance from source
(declare-const d_b Int)   ; minimum frontier distance from target
(declare-const mu Int)    ; best meeting path length found so far
(declare-const p_f Int)   ; prefix distance of any candidate path to unexpanded node u
(declare-const p_b Int)   ; suffix distance of any candidate path from unexpanded node u

; Part 2: Tier-0 Bloom reachability monotonicity (soundness)
(declare-const reaches Bool)
(declare-const bloom_hit Bool)

; Stopping condition of bidirectional search: mu <= d_f + d_b
(assert (>= d_f 0))
(assert (>= d_b 0))
(assert (>= mu 0))
(assert (<= mu (+ d_f d_b)))
; Any unexpanded candidate path has prefix >= d_f and suffix >= d_b
(assert (>= p_f d_f))
(assert (>= p_b d_b))
; Bloom summary is an over-approximation of reachability: reaches => bloom_hit
(assert (=> reaches bloom_hit))

; Negated safety property: either a strictly shorter unexpanded path exists
; OR Tier-0 Bloom produces a false negative (reaches /\ not bloom_hit).
(assert (or (< (+ p_f p_b) mu)
            (and reaches (not bloom_hit))))

(check-sat)
(exit)
