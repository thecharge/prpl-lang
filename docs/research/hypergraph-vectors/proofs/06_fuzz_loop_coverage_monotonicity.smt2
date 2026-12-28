; Proof 06: Closed-Loop Guided Fuzzer Coverage Monotonicity & Fail-Closed Dominance
; Verifies that ingesting run:fuzz_trace coverage and crash records back into
; the HyperVec hypergraph satisfies:
;   (1) Strict monotonic reduction of unobserved high-risk mass when a top-ranked
;       unobserved edge (weight 0 -> weight >= 1) is exercised by the fuzzer.
;   (2) Non-negativity of remaining unobserved risk mass after update.
;   (3) Fail-closed dominance: any fuzzer-triggered crash or exact violation
;       always blocks CI and strictly outranks heuristic unobserved fuzz targets.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIRA)

; --- Part A: Unobserved high-risk mass reduction ---
; M_before = M_rest + r_target, where r_target > 0 is the diffused risk of
; the selected unobserved edge e*, and M_rest >= 0 is the remaining mass.
(declare-const m_rest Real)
(declare-const r_target Real)
(declare-const m_before Real)
(declare-const m_after Real)
(declare-const w_before Int)
(declare-const w_after Int)

(assert (>= m_rest 0.0))
(assert (and (> r_target 0.0) (<= r_target 1.0)))
(assert (= w_before 0))
(assert (>= w_after 1))
(assert (= m_before (+ m_rest r_target)))
; Once w_after >= 1, edge e* transitions from obs:unobserved to observed:
(assert (= m_after (ite (>= w_after 1) m_rest m_before)))

; --- Part B: Fail-closed dominance of crashes and exact violations ---
(declare-const crash_x Bool)
(declare-const exact_x Bool)
(declare-const crash_y Bool)
(declare-const exact_y Bool)
(declare-const fuzz_score_x Real)
(declare-const fuzz_score_y Real)

; Heuristic fuzz ranking score in [0, 1] (combining centrality + diffused risk + SQ8 anomaly)
(assert (and (>= fuzz_score_x 0.0) (<= fuzz_score_x 1.0)))
(assert (and (>= fuzz_score_y 0.0) (<= fuzz_score_y 1.0)))

(define-fun confirmed_fault ((cr Bool) (ex Bool)) Bool (or cr ex))

; Fail-closed gate: any crash or exact violation blocks
(define-fun blocked_fuzz ((cr Bool) (ex Bool)) Bool (confirmed_fault cr ex))

; Unified triage priority:
;   - Confirmed crash / exact violation: 2.5 + fuzz_score in [2.5, 3.5]
;   - Unobserved heuristic fuzz target:  1.0 + fuzz_score in [1.0, 2.0]
(define-fun fuzz_priority ((cr Bool) (ex Bool) (score Real)) Real
    (ite (confirmed_fault cr ex)
        (+ 2.5 score)
        (+ 1.0 score)))

; Assert negation of the conjunction of all invariants:
(assert (or
    ; Violation of (1): unobserved high-risk mass did not strictly decrease
    (>= m_after m_before)
    ; Violation of (2): remaining unobserved mass became negative
    (< m_after 0.0)
    ; Violation of (3a): a crash or exact violation failed to block
    (and (confirmed_fault crash_x exact_x) (not (blocked_fuzz crash_x exact_x)))
    ; Violation of (3b): a crash/exact violation did not strictly outrank a heuristic target
    (and (confirmed_fault crash_x exact_x)
         (not (confirmed_fault crash_y exact_y))
         (<= (fuzz_priority crash_x exact_x fuzz_score_x)
             (fuzz_priority crash_y exact_y fuzz_score_y)))
))

(check-sat)
