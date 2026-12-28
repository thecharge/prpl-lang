; Proof 10: Typed 5-State Evidence Lattice & Fail-Closed Gate Dominance
; Verifies PRPL's 5-state typed evidence lattice:
;   PROVED(4) > BOUNDED(3) > TESTED(2) > UNKNOWN(1) > FAILED(0)
; Properties proved:
;   (1) Strict fail-closed dominance: a gate requiring PROVED can NEVER be
;       authorized by BOUNDED, TESTED, UNKNOWN, or FAILED.
;   (2) UNKNOWN and FAILED can never authorize any gate requiring TESTED or higher.
;   (3) Lattice meet (greatest lower bound) for composing receipts never inflates
;       evidence above either constituent receipt.
;   (4) Any changed verifier, environment, or toolchain digest invalidates a
;       cached receipt fail-closed (downgrading effective evidence to UNKNOWN).
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

; 5-state evidence lattice constants
(define-fun LVL_FAILED () Int 0)
(define-fun LVL_UNKNOWN () Int 1)
(define-fun LVL_TESTED () Int 2)
(define-fun LVL_BOUNDED () Int 3)
(define-fun LVL_PROVED () Int 4)

; Observed evidence level, required gate level, and cached receipt level
(declare-const obs_lvl Int)
(declare-const req_lvl Int)
(declare-const cached_lvl Int)

(assert (and (>= obs_lvl LVL_FAILED) (<= obs_lvl LVL_PROVED)))
(assert (and (>= req_lvl LVL_FAILED) (<= req_lvl LVL_PROVED)))
(assert (and (>= cached_lvl LVL_FAILED) (<= cached_lvl LVL_PROVED)))

; Gate satisfaction predicate
(define-fun satisfies ((obs Int) (req Int)) Bool
    (and (>= obs LVL_FAILED) (<= obs LVL_PROVED)
         (>= req LVL_FAILED) (<= req LVL_PROVED)
         (>= obs req)))

; Lattice meet (greatest lower bound)
(define-fun lattice_meet ((a Int) (b Int)) Int
    (ite (<= a b) a b))

; Cached receipt digest binding: verifier, environment, and toolchain digests
(declare-const cached_ver_dig Int)
(declare-const cur_ver_dig Int)
(declare-const cached_env_dig Int)
(declare-const cur_env_dig Int)
(declare-const cached_tc_dig Int)
(declare-const cur_tc_dig Int)

(define-fun digests_match () Bool
    (and (= cached_ver_dig cur_ver_dig)
         (= cached_env_dig cur_env_dig)
         (= cached_tc_dig cur_tc_dig)))

; Fail-closed cache reuse: mismatch invalidates receipt and yields UNKNOWN
(define-fun effective_cached_lvl () Int
    (ite digests_match cached_lvl LVL_UNKNOWN))

(define-fun receipt_authorizes ((req Int)) Bool
    (and digests_match (satisfies cached_lvl req)))

; Assert negation of any of the four fail-closed invariants:
(assert (or
    ; Violation of (1): PROVED gate authorized by BOUNDED, TESTED, UNKNOWN, or FAILED
    (and (or (= obs_lvl LVL_BOUNDED)
             (= obs_lvl LVL_TESTED)
             (= obs_lvl LVL_UNKNOWN)
             (= obs_lvl LVL_FAILED))
         (satisfies obs_lvl LVL_PROVED))
    ; Violation of (2): UNKNOWN or FAILED authorizes a TESTED+ gate
    (and (<= obs_lvl LVL_UNKNOWN)
         (>= req_lvl LVL_TESTED)
         (satisfies obs_lvl req_lvl))
    ; Violation of (3): lattice meet inflates evidence
    (> (lattice_meet obs_lvl cached_lvl) obs_lvl)
    (> (lattice_meet obs_lvl cached_lvl) cached_lvl)
    ; Violation of (4a): changed verifier, env, or toolchain digest still authorizes receipt
    (and (or (not (= cached_ver_dig cur_ver_dig))
             (not (= cached_env_dig cur_env_dig))
             (not (= cached_tc_dig cur_tc_dig)))
         (receipt_authorizes req_lvl))
    ; Violation of (4b): invalidated receipt still satisfies a TESTED+ gate
    (and (not digests_match)
         (>= req_lvl LVL_TESTED)
         (satisfies effective_cached_lvl req_lvl))
))

(check-sat)
