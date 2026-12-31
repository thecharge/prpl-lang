; ============================================================================
; Hypergraph Policy Engine Formal Verification Proofs
; (`formal/smt/policy_engine_proofs.smt2`)
; ============================================================================
; Proves 6 obligations simultaneously (each check-sat must return unsat):
;   1. Fail-Closed Halt Soundness (Enforce + Stoppable + Fail/Error => Halt)
;   2. Locked-Policy Non-Weakening (overlay cannot downgrade locked root policy)
;   3. Composition Monotonicity (Halt-overrides, commutative, associative, monotonic)
;   4. Monotonic Release Ratchet Soundness (higher/lower-is-better zero silent pass)
;   5. Ratchet Transitivity Across Releases (strict_ratchet = true => no drift)
;   6. STRIDE Threat Closure (failing locked STRIDE control cannot allow release)
; ============================================================================

(set-logic ALL)

; Shared Policy Engine Domain Constants
; Mode lattice: OFF(0) < AUDIT(1) < WARN(2) < ENFORCE(3)
(define-fun MODE_OFF () Int 0)
(define-fun MODE_AUDIT () Int 1)
(define-fun MODE_WARN () Int 2)
(define-fun MODE_ENFORCE () Int 3)

; Verdict domain: PASS(0), WARN(1), FAIL(2), ERROR(3)
(define-fun VERDICT_PASS () Int 0)
(define-fun VERDICT_WARN () Int 1)
(define-fun VERDICT_FAIL () Int 2)
(define-fun VERDICT_ERROR () Int 3)

; Global Decision lattice: ALLOW(0) < WARN(1) < HALT(2)
(define-fun DECISION_ALLOW () Int 0)
(define-fun DECISION_WARN () Int 1)
(define-fun DECISION_HALT () Int 2)

(define-fun valid_mode ((m Int)) Bool
  (and (>= m MODE_OFF) (<= m MODE_ENFORCE)))

(define-fun valid_verdict ((v Int)) Bool
  (and (>= v VERDICT_PASS) (<= v VERDICT_ERROR)))

(define-fun valid_decision ((d Int)) Bool
  (and (>= d DECISION_ALLOW) (<= d DECISION_HALT)))

(define-fun max_int ((a Int) (b Int)) Int
  (ite (>= a b) a b))

(define-fun min_int ((a Int) (b Int)) Int
  (ite (<= a b) a b))

; Single-policy effect function (fail-closed on FAIL or evaluator ERROR)
(define-fun policy_effect ((mode Int) (stoppable Bool) (verdict Int)) Int
  (ite (and (= mode MODE_ENFORCE)
            stoppable
            (or (= verdict VERDICT_FAIL) (= verdict VERDICT_ERROR)))
       DECISION_HALT
       (ite (and (= mode MODE_ENFORCE)
                 (not stoppable)
                 (or (= verdict VERDICT_FAIL) (= verdict VERDICT_ERROR)))
            DECISION_WARN
            (ite (and (= mode MODE_WARN)
                      (or (= verdict VERDICT_WARN)
                          (= verdict VERDICT_FAIL)
                          (= verdict VERDICT_ERROR)))
                 DECISION_WARN
                 DECISION_ALLOW))))

; Lattice join composition (Halt-overrides-Warn-overrides-Allow)
(define-fun compose_decision ((d1 Int) (d2 Int)) Int
  (max_int d1 d2))

; Overlay merge operators preserving locked root policies
(define-fun merge_mode ((root_m Int) (ov_m Int) (root_locked Bool)) Int
  (ite root_locked (max_int root_m ov_m) ov_m))

(define-fun merge_stoppable ((root_s Bool) (ov_s Bool) (root_locked Bool)) Bool
  (ite root_locked (or root_s ov_s) ov_s))

(define-fun merge_locked ((root_l Bool) (ov_l Bool)) Bool
  (or root_l ov_l))

; ----------------------------------------------------------------------------
; Obligation 1: Fail-Closed Halt Soundness
; If any active policy has mode == Enforce, stoppable == true, and verdict in
; {Fail, Error}, the global composed decision MUST be Halt regardless of all
; other policies' decisions.
; ----------------------------------------------------------------------------
(push)
(declare-const p_mode Int)
(declare-const p_stoppable Bool)
(declare-const p_verdict Int)
(declare-const d_rest Int)

(assert (valid_mode p_mode))
(assert (valid_verdict p_verdict))
(assert (valid_decision d_rest))

(assert (= p_mode MODE_ENFORCE))
(assert (= p_stoppable true))
(assert (or (= p_verdict VERDICT_FAIL) (= p_verdict VERDICT_ERROR)))

(define-fun global_d () Int
  (compose_decision (policy_effect p_mode p_stoppable p_verdict) d_rest))

; Negate fail-closed halt soundness -> UNSAT
(assert (not (= global_d DECISION_HALT)))
(check-sat)
(pop)

; ----------------------------------------------------------------------------
; Obligation 2: Locked-Policy Non-Weakening
; An overlay pack CANNOT downgrade a locked root policy from Enforce to
; Warn/Audit/Off, cannot weaken any locked mode, cannot flip stoppable from
; true to false, and cannot unlock a locked root policy.
; ----------------------------------------------------------------------------
(push)
(declare-const root_m Int)
(declare-const root_s Bool)
(declare-const root_l Bool)
(declare-const ov_m Int)
(declare-const ov_s Bool)
(declare-const ov_l Bool)

(assert (valid_mode root_m))
(assert (valid_mode ov_m))
(assert (= root_l true))

(define-fun eff_m () Int (merge_mode root_m ov_m root_l))
(define-fun eff_s () Bool (merge_stoppable root_s ov_s root_l))
(define-fun eff_l () Bool (merge_locked root_l ov_l))

; Negate any non-weakening property -> UNSAT
(assert (or
  ; (a) Locked Enforce downgraded to Warn/Audit/Off
  (and (= root_m MODE_ENFORCE) (< eff_m MODE_ENFORCE))
  ; (b) General locked mode weakened
  (< eff_m root_m)
  ; (c) Locked stoppable flipped from true to false
  (and root_s (not eff_s))
  ; (d) Lock stripped by overlay
  (not eff_l)
))
(check-sat)
(pop)

; ----------------------------------------------------------------------------
; Obligation 3: Composition Monotonicity (Forbid/Halt-Overrides)
; Composing policy sets S1 and S2 yields Halt whenever either yields Halt,
; and composition is commutative, associative, idempotent, and monotonic.
; ----------------------------------------------------------------------------
(push)
(declare-const d1 Int)
(declare-const d2 Int)
(declare-const d3 Int)
(declare-const d1_hi Int)
(declare-const d2_hi Int)

(assert (valid_decision d1))
(assert (valid_decision d2))
(assert (valid_decision d3))
(assert (valid_decision d1_hi))
(assert (valid_decision d2_hi))

; Negate any lattice / halt-override property -> UNSAT
(assert (or
  ; Halt-overrides from either side
  (and (or (= d1 DECISION_HALT) (= d2 DECISION_HALT))
       (not (= (compose_decision d1 d2) DECISION_HALT)))
  ; Commutativity (order-independence)
  (not (= (compose_decision d1 d2) (compose_decision d2 d1)))
  ; Associativity (grouping-independence)
  (not (= (compose_decision (compose_decision d1 d2) d3)
          (compose_decision d1 (compose_decision d2 d3))))
  ; Idempotence (duplicate pack inclusion is invariant)
  (not (= (compose_decision d1 d1) d1))
  ; Monotonicity (strengthening inputs never weakens composed decision)
  (and (<= d1 d1_hi) (<= d2 d2_hi)
       (> (compose_decision d1 d2) (compose_decision d1_hi d2_hi)))
))
(check-sat)
(pop)

; ----------------------------------------------------------------------------
; Obligation 4: Monotonic Release Ratchet Soundness
; For higher-is-better metrics (RPS, mutation kill score) and lower-is-better
; metrics (RSS, p99 latency, compile time, STRIDE failures), violating the
; tolerance bound relative to baseline MUST yield VERDICT_FAIL (zero silent pass).
; Tolerance is encoded in exact basis points tol_bps in [0, 10000].
; ----------------------------------------------------------------------------
(push)
(declare-const base_hi Int)
(declare-const cur_hi Int)
(declare-const tol_bps_hi Int)

(declare-const base_lo Int)
(declare-const cur_lo Int)
(declare-const tol_bps_lo Int)

(assert (>= base_hi 0))
(assert (>= cur_hi 0))
(assert (and (>= tol_bps_hi 0) (<= tol_bps_hi 10000)))

(assert (>= base_lo 0))
(assert (>= cur_lo 0))
(assert (and (>= tol_bps_lo 0) (<= tol_bps_lo 10000)))

; Higher-is-better ratchet evaluator: cur * 10000 >= base * (10000 - tol_bps)
(define-fun ratchet_hi_verdict ((b Int) (c Int) (tbps Int)) Int
  (ite (>= (* c 10000) (* b (- 10000 tbps)))
       VERDICT_PASS
       VERDICT_FAIL))

; Lower-is-better ratchet evaluator: cur * 10000 <= base * (10000 + tol_bps)
(define-fun ratchet_lo_verdict ((b Int) (c Int) (tbps Int)) Int
  (ite (<= (* c 10000) (* b (+ 10000 tbps)))
       VERDICT_PASS
       VERDICT_FAIL))

; Negate soundness: violation occurs yet verdict is not VERDICT_FAIL -> UNSAT
(assert (or
  (and (< (* cur_hi 10000) (* base_hi (- 10000 tol_bps_hi)))
       (not (= (ratchet_hi_verdict base_hi cur_hi tol_bps_hi) VERDICT_FAIL)))
  (and (> (* cur_lo 10000) (* base_lo (+ 10000 tol_bps_lo)))
       (not (= (ratchet_lo_verdict base_lo cur_lo tol_bps_lo) VERDICT_FAIL)))
))
(check-sat)
(pop)

; ----------------------------------------------------------------------------
; Obligation 5: Ratchet Transitivity Across Releases (strict_ratchet = true)
; Under zero-regression ratchet (tol_bps = 0), if v1 <= v2 and v2 <= v3 for
; higher-is-better (or v1 >= v2 and v2 >= v3 for lower-is-better), then
; v1 <= v3 (resp. v1 >= v3), and ratcheted baselines prevent drift-by-a-thousand-cuts.
; ----------------------------------------------------------------------------
(push)
(declare-const hi_v1 Int)
(declare-const hi_v2 Int)
(declare-const hi_v3 Int)

(declare-const lo_v1 Int)
(declare-const lo_v2 Int)
(declare-const lo_v3 Int)

(assert (and (>= hi_v1 0) (>= hi_v2 0) (>= hi_v3 0)))
(assert (and (>= lo_v1 0) (>= lo_v2 0) (>= lo_v3 0)))

; Strict higher-is-better ratchet: v1 <= v2 and v2 <= v3
(define-fun hi_step1 () Bool (>= (* hi_v2 10000) (* hi_v1 10000)))
(define-fun hi_step2 () Bool (>= (* hi_v3 10000) (* (max_int hi_v1 hi_v2) 10000)))

; Strict lower-is-better ratchet: v1 >= v2 and v2 >= v3
(define-fun lo_step1 () Bool (<= (* lo_v2 10000) (* lo_v1 10000)))
(define-fun lo_step2 () Bool (<= (* lo_v3 10000) (* (min_int lo_v1 lo_v2) 10000)))

; Negate transitivity or baseline monotonicity -> UNSAT
(assert (or
  (and hi_step1 hi_step2 (not (<= hi_v1 hi_v3)))
  (and hi_step1 hi_step2 (< (max_int (max_int hi_v1 hi_v2) hi_v3) hi_v1))
  (and lo_step1 lo_step2 (not (>= lo_v1 lo_v3)))
  (and lo_step1 lo_step2 (> (min_int (min_int lo_v1 lo_v2) lo_v3) lo_v1))
))
(check-sat)
(pop)

; ----------------------------------------------------------------------------
; Obligation 6: STRIDE Threat Closure
; Every registered STRIDE threat ID (S=0..E=5) mapped to a locked Enforce
; stoppable root policy guarantees that a failing or erroring control CANNOT
; produce a ReleaseAllowed verdict even under arbitrary overlay packs.
; ----------------------------------------------------------------------------
(push)
(declare-const threat_id Int)
(declare-const root_m Int)
(declare-const root_s Bool)
(declare-const root_l Bool)
(declare-const ov_m Int)
(declare-const ov_s Bool)
(declare-const ov_l Bool)
(declare-const control_verdict Int)
(declare-const d_other Int)

; Valid STRIDE category (0=Spoofing, 1=Tampering, 2=Repudiation,
; 3=InfoDisclosure, 4=DoS, 5=ElevationOfPrivilege)
(assert (and (>= threat_id 0) (<= threat_id 5)))

; Root STRIDE control registration invariant
(assert (= root_m MODE_ENFORCE))
(assert (= root_s true))
(assert (= root_l true))

; Arbitrary external/experiment overlay attempting any override
(assert (valid_mode ov_m))
(assert (valid_decision d_other))

; Control fails or errors during evaluation
(assert (or (= control_verdict VERDICT_FAIL) (= control_verdict VERDICT_ERROR)))

(define-fun merged_m () Int (merge_mode root_m ov_m root_l))
(define-fun merged_s () Bool (merge_stoppable root_s ov_s root_l))
(define-fun stride_d () Int (policy_effect merged_m merged_s control_verdict))
(define-fun final_d () Int (compose_decision stride_d d_other))

; Negate threat closure: release allowed OR not halted -> UNSAT
(assert (or (= final_d DECISION_ALLOW)
            (not (= final_d DECISION_HALT))))
(check-sat)
(pop)
