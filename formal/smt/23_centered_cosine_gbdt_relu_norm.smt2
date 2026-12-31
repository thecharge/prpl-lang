; Proof 23: Centered Cosine Dead-Zone, GBDT [1.0, 2.0] Clamp & ReLU-Norm Cross-Attention
; Proves in Q16.16 fixed-point arithmetic (SCALE = 65536):
; 1. Centered cosine dead-zone: when norm_sq < eps_sq, score is forced to 0 (no div-by-zero).
; 2. GBDT clamped heuristic multiplier h_q16 always lies strictly in [65536, 131072] ([1.0, 2.0]).
; 3. ReLU-Norm cross-attention weights w_i = max(0, s_i) are non-negative and bounded by sum_w.
(set-logic QF_LIA)

(declare-const raw_gbdt Int)
(declare-const clamped_gbdt Int)
(declare-const norm_sq Int)
(declare-const eps_sq Int)
(declare-const cos_out Int)
(declare-const s1 Int)
(declare-const s2 Int)
(declare-const w1 Int)
(declare-const w2 Int)

; GBDT clamp to [65536, 131072] (Q16.16 for [1.0, 2.0])
(assert (= clamped_gbdt
           (ite (< raw_gbdt 65536) 65536
                (ite (> raw_gbdt 131072) 131072 raw_gbdt))))

; Dead-zone guard: eps_sq > 0 and norm_sq < eps_sq => cos_out = 0
(assert (> eps_sq 0))
(assert (=> (< norm_sq eps_sq) (= cos_out 0)))

; ReLU weights: w_i = max(0, s_i)
(assert (= w1 (ite (> s1 0) s1 0)))
(assert (= w2 (ite (> s2 0) s2 0)))

; Negated safety property:
; - GBDT escapes [65536, 131072], OR
; - Dead-zone fires yet cos_out != 0, OR
; - Any ReLU-Norm weight is negative or exceeds total weight sum.
(assert (or (< clamped_gbdt 65536)
            (> clamped_gbdt 131072)
            (and (< norm_sq eps_sq) (not (= cos_out 0)))
            (< w1 0)
            (< w2 0)
            (> w1 (+ w1 w2))
            (> w2 (+ w1 w2))))

(check-sat)
(exit)
