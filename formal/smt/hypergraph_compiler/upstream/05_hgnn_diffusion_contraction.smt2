; Proof 05: HGNN Hypergraph Diffusion Range Preservation & Strict Contraction
; Verifies that deterministic damped normalized hypergraph message passing:
;   X^(k+1) = (1 - alpha) * X^(0) + alpha * P * X^(k)
; with damping factor alpha in (0, 1) and normalized diffusion operator P
; (convex neighbor aggregation on [0, 1], non-expansive |P(x - x*)| <= |x - x*|)
; satisfies:
;   (1) Range preservation: X^(0) in [0, 1] and P*X^(k) in [0, 1] => X^(k+1) in [0, 1].
;   (2) Strict error contraction: |e_(k+1)| <= alpha * |e_k| < |e_k| for any e_k != 0,
;       guaranteeing unique fixed-point convergence.
;   (3) Cold-path propagation: an unobserved node with X^(0) = 0 and neighbor
;       contribution P*X^(0) > 0 receives strictly positive bounded risk in (0, 1].
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_NRA)

; Damping parameter alpha in (0, 1)
(declare-const alpha Real)
(assert (and (> alpha 0.0) (< alpha 1.0)))

; --- Part A: Range preservation in [0, 1] ---
(declare-const x0 Real)
(declare-const px_k Real)
(declare-const x_next Real)

(assert (and (>= x0 0.0) (<= x0 1.0)))
(assert (and (>= px_k 0.0) (<= px_k 1.0)))
(assert (= x_next (+ (* (- 1.0 alpha) x0) (* alpha px_k))))

; --- Part B: Strict Banach error contraction ---
; Let e_k = x_k - x*, pe_k = P(x_k - x*) with non-expansive bound |pe_k| <= |e_k|.
; Then e_(k+1) = alpha * pe_k.
(declare-const e_k Real)
(declare-const pe_k Real)
(declare-const e_next Real)
(declare-const abs_ek Real)
(declare-const abs_enext Real)

(assert (= abs_ek (ite (>= e_k 0.0) e_k (- e_k))))
(assert (and (>= pe_k (- abs_ek)) (<= pe_k abs_ek)))
(assert (= e_next (* alpha pe_k)))
(assert (= abs_enext (ite (>= e_next 0.0) e_next (- e_next))))

; --- Part C: Cold-path risk propagation from hot neighbor ---
(declare-const p_cold Real)
(declare-const x_cold_next Real)
(assert (and (> p_cold 0.0) (<= p_cold 1.0)))
; x0_cold = 0.0 => x_cold_next = (1 - alpha)*0 + alpha*p_cold = alpha * p_cold
(assert (= x_cold_next (* alpha p_cold)))

; Assert negation of the conjunction of all three properties:
(assert (or
    ; Violation of (1): x_next leaves [0, 1]
    (< x_next 0.0)
    (> x_next 1.0)
    ; Violation of (2): contraction bound |e_next| <= alpha * |e_k| fails
    (> abs_enext (* alpha abs_ek))
    ; Violation of (2b): strict contraction fails when e_k != 0
    (and (> abs_ek 0.0) (>= abs_enext abs_ek))
    ; Violation of (3): cold-path risk is not strictly in (0, 1]
    (<= x_cold_next 0.0)
    (> x_cold_next 1.0)
))

(check-sat)
