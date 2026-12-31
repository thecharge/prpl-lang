; Proof 01: SQ8 Quantization L-infinity and Inner-Product Error Bound
; Verifies that symmetric SQ8 quantization on [-1, 1] with step Delta = 1/127
; satisfies:
;   (1) Componentwise error bound: |x_hat - x| <= 1/254
;   (2) Inner-product error bound for d-dimensional unit vectors u, v:
;       |u_hat . v_hat - u . v| <= 2 * eps * sqrt(d) + eps^2 * d
;       Explicitly checked for d = 64 (< 0.064) and d = 128 (< 0.0911).
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_NRA)

(declare-const eps Real)
(assert (= eps (/ 1.0 254.0)))

; --- Part A: Exact componentwise rounding error bound ---
(declare-const x Real)
(declare-const q Real)
(declare-const x_hat Real)
(assert (and (>= x (- 1.0)) (<= x 1.0)))
; q = round(127 * x) implies |127 * x - q| <= 1/2
(assert (and (>= (- (* 127.0 x) q) (- 0.5))
             (<= (- (* 127.0 x) q) 0.5)))
(assert (= x_hat (/ q 127.0)))

; --- Part B: Inner-product perturbation bound for d = 64 ---
; Unit vectors ||u||_2 = 1, ||v||_2 = 1.
; Componentwise |e_u[i]| <= eps => ||e_u||_2 <= eps * sqrt(64) = 8 * eps.
; By Cauchy-Schwarz:
;   |u . e_v| <= ||u||_2 * ||e_v||_2 <= 8 * eps
;   |e_u . v| <= ||e_u||_2 * ||v||_2 <= 8 * eps
;   |e_u . e_v| <= ||e_u||_2 * ||e_v||_2 <= 64 * eps^2
(declare-const u_dot_ev Real)
(declare-const eu_dot_v Real)
(declare-const eu_dot_ev Real)
(declare-const dot_err_64 Real)

(assert (and (>= u_dot_ev (* (- 8.0) eps)) (<= u_dot_ev (* 8.0 eps))))
(assert (and (>= eu_dot_v (* (- 8.0) eps)) (<= eu_dot_v (* 8.0 eps))))
(assert (and (>= eu_dot_ev (* (- 64.0) (* eps eps))) (<= eu_dot_ev (* 64.0 (* eps eps)))))
(assert (= dot_err_64 (+ u_dot_ev (+ eu_dot_v eu_dot_ev))))

; --- Part C: Inner-product perturbation bound for d = 128 ---
; sqrt(128) < 11.3137085
(declare-const sqrt128 Real)
(assert (and (> sqrt128 0.0) (= (* sqrt128 sqrt128) 128.0)))

(declare-const u_dot_ev_128 Real)
(declare-const eu_dot_v_128 Real)
(declare-const eu_dot_ev_128 Real)
(declare-const dot_err_128 Real)

(assert (and (>= u_dot_ev_128 (* (- sqrt128) eps)) (<= u_dot_ev_128 (* sqrt128 eps))))
(assert (and (>= eu_dot_v_128 (* (- sqrt128) eps)) (<= eu_dot_v_128 (* sqrt128 eps))))
(assert (and (>= eu_dot_ev_128 (* (- 128.0) (* eps eps))) (<= eu_dot_ev_128 (* 128.0 (* eps eps)))))
(assert (= dot_err_128 (+ u_dot_ev_128 (+ eu_dot_v_128 eu_dot_ev_128))))

; Assert negation of the conjunction of all three bounds:
(assert (or
    (> (- x_hat x) eps)
    (< (- x_hat x) (- eps))
    (> dot_err_64 0.064)
    (< dot_err_64 (- 0.064))
    (> dot_err_128 0.0911)
    (< dot_err_128 (- 0.0911))
))

(check-sat)
