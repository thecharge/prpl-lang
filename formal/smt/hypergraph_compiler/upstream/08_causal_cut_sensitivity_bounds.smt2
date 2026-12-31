; Proof 08: Counterfactual Edge-Cut Sensitivity Bounds & Criticality Equivalence
; Verifies that structural intervention do(cut(e)) over the dependency/call/sink
; hypergraph with sensitivity score:
;   S(e) = (|Reach(H)| - |Reach(H \ {e})|) / |Reach(H)|
; satisfies:
;   (1) Boundedness: 0 <= S(e) <= 1 for any non-empty reachable set |Reach(H)| > 0.
;   (2) Monotonicity under subgraph containment: if cut S2 leaves a smaller or equal
;       reachable subgraph than cut S1 (|Reach(H \ S2)| <= |Reach(H \ S1)|),
;       then S(S2) >= S(S1).
;   (3) Critical cut edge equivalence: S(e) > 0 <=> |Reach(H \ {e})| < |Reach(H)|.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_NRA)

; Reachable node counts before cut (R_total), after single cut e (R_cut1),
; and after a stronger/superset cut S2 (R_cut2).
(declare-const r_total Real)
(declare-const r_cut1 Real)
(declare-const r_cut2 Real)
(declare-const sens1 Real)
(declare-const sens2 Real)

; Non-empty baseline reachability; removing edges cannot increase reachability
(assert (> r_total 0.0))
(assert (and (>= r_cut1 0.0) (<= r_cut1 r_total)))
; Subgraph containment: Reach(H \ S2) subseteq Reach(H \ S1) => r_cut2 <= r_cut1
(assert (and (>= r_cut2 0.0) (<= r_cut2 r_cut1)))

; Sensitivity definitions: S(cut) = (r_total - r_cut) / r_total
(assert (= (* sens1 r_total) (- r_total r_cut1)))
(assert (= (* sens2 r_total) (- r_total r_cut2)))

; Assert negation of any of the three properties:
(assert (or
    ; Violation of (1): sensitivity leaves [0, 1]
    (< sens1 0.0)
    (> sens1 1.0)
    (< sens2 0.0)
    (> sens2 1.0)
    ; Violation of (2): monotonicity under subgraph containment fails
    (< sens2 sens1)
    ; Violation of (3a): critical cut edge (r_cut1 < r_total) has S(e) <= 0
    (and (< r_cut1 r_total) (<= sens1 0.0))
    ; Violation of (3b): non-critical edge (r_cut1 = r_total) has S(e) > 0
    (and (= r_cut1 r_total) (> sens1 0.0))
))

(check-sat)
