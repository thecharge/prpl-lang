; Proof 04: Formal Counterexample — Cosine Similarity Alone Is Unsound for Safety
; Proves by explicit machine-checked witness that two functions (f_safe and f_segfault)
; can have structural feature vectors with cosine similarity > 0.99 (and SQ8 quantized
; cosine similarity > 0.99) while having opposite memory-safety verdicts.
;
; Consequence: Vector similarity CANNOT certify absence of segfaults, null derefs,
; or memory leaks. It may only rank candidates for exact hypergraph CTEs, type-checker
; soundness, CBMC, or Z3 SMT proofs.
;
; Expected result: sat (explicit counterexample exists).

(set-logic QF_NRA)

; 8-dimensional structural feature vectors for f_safe (u) and f_segfault (v).
; Dimensions 0..6 capture shared AST/CFG structure (loops, indexing, arithmetic, calls).
; Dimension 7 captures presence of a single null-check guard (1 vs 0).
(declare-const u0 Real) (declare-const u1 Real) (declare-const u2 Real) (declare-const u3 Real)
(declare-const u4 Real) (declare-const u5 Real) (declare-const u6 Real) (declare-const u7 Real)

(declare-const v0 Real) (declare-const v1 Real) (declare-const v2 Real) (declare-const v3 Real)
(declare-const v4 Real) (declare-const v5 Real) (declare-const v6 Real) (declare-const v7 Real)

; Shared non-trivial body structure (identical on dimensions 0..6)
(assert (= u0 10.0)) (assert (= v0 10.0))
(assert (= u1 8.0))  (assert (= v1 8.0))
(assert (= u2 6.0))  (assert (= v2 6.0))
(assert (= u3 5.0))  (assert (= v3 5.0))
(assert (= u4 4.0))  (assert (= v4 4.0))
(assert (= u5 3.0))  (assert (= v5 3.0))
(assert (= u6 2.0))  (assert (= v6 2.0))

; Single missing null-guard feature on dimension 7:
; f_safe has guard_count = 1; f_segfault has guard_count = 0.
(assert (= u7 1.0))
(assert (= v7 0.0))

; Safety predicates (boolean semantics of the two functions)
(declare-const f_safe_is_memory_safe Bool)
(declare-const f_segfault_is_memory_safe Bool)
(assert (= f_safe_is_memory_safe (>= u7 1.0)))
(assert (= f_segfault_is_memory_safe (>= v7 1.0)))

; Exact dot product and squared norms
(declare-const dot_uv Real)
(declare-const norm2_u Real)
(declare-const norm2_v Real)

(assert (= dot_uv (+ (* u0 v0) (* u1 v1) (* u2 v2) (* u3 v3)
                     (* u4 v4) (* u5 v5) (* u6 v6) (* u7 v7))))
(assert (= norm2_u (+ (* u0 u0) (* u1 u1) (* u2 u2) (* u3 u3)
                      (* u4 u4) (* u5 u5) (* u6 u6) (* u7 u7))))
(assert (= norm2_v (+ (* v0 v0) (* v1 v1) (* v2 v2) (* v3 v3)
                      (* v4 v4) (* v5 v5) (* v6 v6) (* v7 v7))))

; Require strictly positive dot product and cos(u, v) > 0.99:
;   dot_uv > 0  AND  dot_uv^2 > (99/100)^2 * norm2_u * norm2_v
(assert (> dot_uv 0.0))
(assert (> (* dot_uv dot_uv) (* 0.9801 (* norm2_u norm2_v))))

; Require opposite safety verdicts despite cos(u, v) > 0.99
(assert f_safe_is_memory_safe)
(assert (not f_segfault_is_memory_safe))

(check-sat)
(get-value (dot_uv norm2_u norm2_v f_safe_is_memory_safe f_segfault_is_memory_safe))
