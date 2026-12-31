; Proof 19 (HyperVec Proof 13): Unified Multi-Domain Strategy-Pipeline Soundness & Bounds
; Verifies the formal specification of `prpl_query::unified_analyzer`:
;   (1) Shared-Context Revision Lock: `AnalysisContext` builds Packed CSR once (builds == 1)
;       with rev_csr == rev_db; all registered strategies observe the identical revision,
;       and any revision mismatch rejects the pipeline report fail-closed.
;   (2) Severity Dominance: Critical (4) and High (3) exact graph findings strictly
;       dominate HyperVec semantic clone advisories (Low = 1) and Info summaries (0).
;   (3) Pre-Mutation Test-Gap Completeness: any production file with mut_sites > 0 and
;       zero linked tests / coverage edges emits a finding (High iff mut_sites >= T_high,
;       Medium iff 1 <= mut_sites < T_high) for any configured threshold T_high >= 1.
;   (4) Spec Traceability Coverage Bounds: 0 <= coverage_pct_x10 <= 1000 and monotone
;       under linking an additional requirement.
;   (5) Bounded Single-Pass Comparison Budget: bucket-capped SQ8 clone verification
;       performs at most B*(B-1)/2 <= 780 comparisons per bucket (B <= 40), avoiding
;       unbounded O(N^2) blowup.
;   (6) Additive Strategy Composition: registering or enabling an additional strategy
;       never reduces the count of exact findings emitted by existing strategies.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_NIA)

; (1) Shared-Context Revision-locked projection guard
(declare-const rev_db Int)
(declare-const rev_csr Int)
(declare-const context_builds Int)
(assert (>= rev_db 0))
(assert (>= rev_csr 0))
(assert (= context_builds 1))

(define-fun report_accepted ((rd Int) (rc Int) (builds Int)) Bool
    (and (= rd rc) (= builds 1)))

; (2) Severity ranks (Critical=4, High=3, Medium=2, Low=1, Info=0)
(define-fun sev_critical () Int 4)
(define-fun sev_high () Int 3)
(define-fun sev_medium () Int 2)
(define-fun sev_low () Int 1)
(define-fun sev_info () Int 0)

(declare-const exact_sev Int)
(declare-const vec_sev Int)
(assert (or (= exact_sev sev_critical) (= exact_sev sev_high)))
(assert (or (= vec_sev sev_low) (= vec_sev sev_info)))

; (3) Configurable Pre-mutation test-gap classification
(declare-const mut_sites Int)
(declare-const linked_tests Int)
(declare-const has_cover_edge Bool)
(declare-const cfg_high_mut_threshold Int)
(assert (>= mut_sites 0))
(assert (>= linked_tests 0))
(assert (>= cfg_high_mut_threshold 1))

(define-fun emits_mut_gap ((ms Int) (lt Int) (cov Bool)) Bool
    (and (> ms 0) (= lt 0) (not cov)))

(define-fun mut_gap_sev ((ms Int) (thr Int)) Int
    (ite (>= ms thr) sev_high sev_medium))

; (4) Spec traceability coverage bounds & monotonicity
(declare-const req_total Int)
(declare-const req_linked Int)
(declare-const req_unlinked Int)
(assert (>= req_total 0))
(assert (>= req_linked 0))
(assert (>= req_unlinked 0))
(assert (= (+ req_linked req_unlinked) req_total))

(define-fun cov_x10 ((linked Int) (total Int)) Int
    (ite (= total 0) 0 (div (* linked 1000) total)))

; (5) Bounded bucket-capped SQ8 comparisons (B_max = 40)
(declare-const bucket_sz Int)
(assert (and (>= bucket_sz 0) (<= bucket_sz 40)))
(define-fun bucket_pairs ((b Int)) Int
    (div (* b (- b 1)) 2))

; (6) Additive strategy composition in AnalysisPipeline
(declare-const base_exact_findings Int)
(declare-const extra_strategy_findings Int)
(assert (>= base_exact_findings 0))
(assert (>= extra_strategy_findings 0))

; Attempt to falsify any of invariants (1)-(6)
(assert (or
    ; Violation of (1): stale revision accepted
    (and (not (= rev_db rev_csr)) (report_accepted rev_db rev_csr context_builds))
    ; Violation of (2): HyperVec advisory equals or outranks an exact Critical/High finding
    (<= exact_sev vec_sev)
    ; Violation of (3a): uncovered mutable production file missed
    (and (> mut_sites 0) (= linked_tests 0) (not has_cover_edge)
         (not (emits_mut_gap mut_sites linked_tests has_cover_edge)))
    ; Violation of (3b): high-site untested file fails to escalate to High
    (and (>= mut_sites cfg_high_mut_threshold)
         (not (= (mut_gap_sev mut_sites cfg_high_mut_threshold) sev_high)))
    ; Violation of (3c): low-site untested file gets wrong severity
    (and (> mut_sites 0) (< mut_sites cfg_high_mut_threshold)
         (not (= (mut_gap_sev mut_sites cfg_high_mut_threshold) sev_medium)))
    ; Violation of (4a): coverage out of [0, 1000]
    (< (cov_x10 req_linked req_total) 0)
    (> (cov_x10 req_linked req_total) 1000)
    ; Violation of (4b): linking one more requirement decreases coverage
    (and (> req_unlinked 0)
         (< (cov_x10 (+ req_linked 1) req_total) (cov_x10 req_linked req_total)))
    ; Violation of (5): bucket comparison count exceeds 780
    (> (bucket_pairs bucket_sz) 780)
    ; Violation of (6): adding a strategy suppresses existing exact findings
    (< (+ base_exact_findings extra_strategy_findings) base_exact_findings)
))

(check-sat)
