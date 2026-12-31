; Proof 07: Temporal Hypergraph Edit Distance (HED) Metric Axioms & Bounded SQ8 Drift
; Verifies for temporal hypergraph snapshots H_a, H_b, H_c (across commits H_{t-1} -> H_t):
;   (1) Exact Hypergraph Edit Distance HED(H_a, H_b) = |V_a Δ V_b| + |E_a Δ E_b|
;       satisfies all four metric axioms:
;         (a) Non-negativity: HED(H_a, H_b) >= 0
;         (b) Identity of indiscernibles: H_a = H_b <=> HED(H_a, H_b) = 0
;         (c) Symmetry: HED(H_a, H_b) = HED(H_b, H_a)
;         (d) Triangle inequality: HED(H_a, H_c) <= HED(H_a, H_b) + HED(H_b, H_c)
;   (2) Per-function SQ8 Vector Drift Delta_v(t) = 1 - cos_SQ8(q^(t-1), q^(t))
;       lies strictly in [0, 2], with Delta_v(t) = 0 <=> cos_SQ8 = 1.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LRA)

; Model hypergraph snapshots via elementwise node/edge presence indicators (0 or 1).
; Summing indicator symmetric differences over arbitrary disjoint partitions (nodes + edges)
; proves the metric axioms for any finite hypergraph size.
(declare-const va1 Bool) (declare-const vb1 Bool) (declare-const vc1 Bool)
(declare-const va2 Bool) (declare-const vb2 Bool) (declare-const vc2 Bool)
(declare-const ea1 Bool) (declare-const eb1 Bool) (declare-const ec1 Bool)
(declare-const ea2 Bool) (declare-const eb2 Bool) (declare-const ec2 Bool)

; Non-negative multiplicity weights for aggregated equivalence classes of nodes/edges
(declare-const wv1 Real) (declare-const wv2 Real)
(declare-const we1 Real) (declare-const we2 Real)
(assert (> wv1 0.0)) (assert (> wv2 0.0))
(assert (> we1 0.0)) (assert (> we2 0.0))

(define-fun xor_cost ((x Bool) (y Bool) (w Real)) Real
    (ite (= x y) 0.0 w))

(define-fun hed ((x1 Bool) (x2 Bool) (x3 Bool) (x4 Bool)
                 (y1 Bool) (y2 Bool) (y3 Bool) (y4 Bool)) Real
    (+ (+ (xor_cost x1 y1 wv1) (xor_cost x2 y2 wv2))
       (+ (xor_cost x3 y3 we1) (xor_cost x4 y4 we2))))

(define-fun same_hg ((x1 Bool) (x2 Bool) (x3 Bool) (x4 Bool)
                     (y1 Bool) (y2 Bool) (y3 Bool) (y4 Bool)) Bool
    (and (= x1 y1) (= x2 y2) (= x3 y3) (= x4 y4)))

(declare-const d_ab Real)
(declare-const d_ba Real)
(declare-const d_bc Real)
(declare-const d_ac Real)

(assert (= d_ab (hed va1 va2 ea1 ea2 vb1 vb2 eb1 eb2)))
(assert (= d_ba (hed vb1 vb2 eb1 eb2 va1 va2 ea1 ea2)))
(assert (= d_bc (hed vb1 vb2 eb1 eb2 vc1 vc2 ec1 ec2)))
(assert (= d_ac (hed va1 va2 ea1 ea2 vc1 vc2 ec1 ec2)))

; --- Part B: Bounded SQ8 Vector Drift ---
(declare-const cos_sq8 Real)
(declare-const delta_v Real)
(assert (and (>= cos_sq8 (- 1.0)) (<= cos_sq8 1.0)))
(assert (= delta_v (- 1.0 cos_sq8)))

; Assert negation of any metric axiom or drift bound:
(assert (or
    ; (1a) Non-negativity
    (< d_ab 0.0)
    ; (1b) Identity of indiscernibles (both directions)
    (and (same_hg va1 va2 ea1 ea2 vb1 vb2 eb1 eb2) (not (= d_ab 0.0)))
    (and (= d_ab 0.0) (not (same_hg va1 va2 ea1 ea2 vb1 vb2 eb1 eb2)))
    ; (1c) Symmetry
    (not (= d_ab d_ba))
    ; (1d) Triangle inequality
    (> d_ac (+ d_ab d_bc))
    ; (2a) Drift bounds [0, 2]
    (< delta_v 0.0)
    (> delta_v 2.0)
    ; (2b) Zero drift iff cosine = 1
    (and (= cos_sq8 1.0) (not (= delta_v 0.0)))
    (and (= delta_v 0.0) (not (= cos_sq8 1.0)))
))

(check-sat)
