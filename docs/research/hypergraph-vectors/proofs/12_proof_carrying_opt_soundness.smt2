; Proof 12: Proof-Carrying Optimization Lattice & Multi-Pass Composition Soundness
; Verifies PRPL's proof-carrying optimization (PCO) gate in `prpl-opt`:
;   (1) Evidence lattice `FAILED(0) < UNKNOWN(1) < TESTED(2) < BOUNDED(3) < PROVED(4)`
;       under meet `ev_meet(a, b) = min(a, b)` satisfies commutativity, associativity,
;       idempotence, top identity (`PROVED`), bottom absorption (`FAILED`), monotonicity,
;       and no-laundering (`ev_meet(a, b) = PROVED <=> a = PROVED /\ b = PROVED`).
;   (2) Fail-closed selection: a distinct candidate rewrite is selected ONLY when its
;       certificate level is `PROVED(4)`; all non-proved levels (`0..3`) fall back to input IR.
;   (3) Multi-pass composition soundness: composing two PCO-gated passes
;       (`ir0 --(lvl1)--> ir1 --(lvl2)--> ir2`) over a reflexive, transitive semantic
;       refinement relation guarantees `refines(ir2, ir0)` across all 25 lattice pairs
;       `(lvl1, lvl2) in [0..4]^2` without ever selecting an unverified rewrite.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

; 5-state evidence lattice constants
(define-fun LVL_FAILED () Int 0)
(define-fun LVL_UNKNOWN () Int 1)
(define-fun LVL_TESTED () Int 2)
(define-fun LVL_BOUNDED () Int 3)
(define-fun LVL_PROVED () Int 4)

(define-fun valid_lvl ((l Int)) Bool
    (and (>= l LVL_FAILED) (<= l LVL_PROVED)))

; Lattice meet (greatest lower bound)
(define-fun ev_meet ((a Int) (b Int)) Int
    (ite (<= a b) a b))

; Fail-closed PCO selection function
(define-fun select_ir ((orig Int) (cand Int) (lvl Int)) Int
    (ite (= lvl LVL_PROVED) cand orig))

; Effective evidence of a PCO-gated pass output (fallback preserves identity = PROVED)
(define-fun pass_effective_lvl ((orig Int) (cand Int) (lvl Int)) Int
    (ite (= (select_ir orig cand lvl) orig) LVL_PROVED lvl))

; Lattice test variables
(declare-const a Int)
(declare-const b Int)
(declare-const c Int)
(declare-const a2 Int)
(declare-const b2 Int)
(assert (valid_lvl a))
(assert (valid_lvl b))
(assert (valid_lvl c))
(assert (valid_lvl a2))
(assert (valid_lvl b2))

; Two-pass PCO composition variables: ir0 --(lvl1, cand1)--> ir1 --(lvl2, cand2)--> ir2
(declare-const ir0 Int)
(declare-const cand1 Int)
(declare-const cand2 Int)
(declare-const lvl1 Int)
(declare-const lvl2 Int)
(assert (valid_lvl lvl1))
(assert (valid_lvl lvl2))

(define-fun ir1 () Int (select_ir ir0 cand1 lvl1))
(define-fun ir2 () Int (select_ir ir1 cand2 lvl2))
(define-fun eff1 () Int (pass_effective_lvl ir0 cand1 lvl1))
(define-fun eff2 () Int (ev_meet eff1 (pass_effective_lvl ir1 cand2 lvl2)))

; Semantic refinement predicates for the pipeline steps (reflexive & transitive)
(declare-const ref_cand1_ir0 Bool)
(declare-const ref_cand2_ir1 Bool)
(declare-const ref_ir1_ir0 Bool)
(declare-const ref_ir2_ir1 Bool)
(declare-const ref_ir2_ir0 Bool)

; Reflexivity on unchanged IR
(assert (=> (= ir1 ir0) ref_ir1_ir0))
(assert (=> (= ir2 ir1) ref_ir2_ir1))
(assert (=> (= ir2 ir0) ref_ir2_ir0))

; Step selection linkage
(assert (=> (= ir1 cand1) (= ref_ir1_ir0 ref_cand1_ir0)))
(assert (=> (= ir2 cand2) (= ref_ir2_ir1 ref_cand2_ir1)))

; Transitivity of semantic refinement
(assert (=> (and ref_ir2_ir1 ref_ir1_ir0) ref_ir2_ir0))

; Soundness of individual PROVED certificates
(assert (=> (= lvl1 LVL_PROVED) ref_cand1_ir0))
(assert (=> (= lvl2 LVL_PROVED) ref_cand2_ir1))

; Assert negation of any of properties (1)-(3)
(assert (or
    ; Violation of (1a): lattice commutativity, associativity, idempotence
    (not (= (ev_meet a b) (ev_meet b a)))
    (not (= (ev_meet (ev_meet a b) c) (ev_meet a (ev_meet b c))))
    (not (= (ev_meet a a) a))
    ; Violation of (1b): top identity (PROVED) or bottom absorption (FAILED)
    (not (= (ev_meet a LVL_PROVED) a))
    (not (= (ev_meet a LVL_FAILED) LVL_FAILED))
    ; Violation of (1c): monotonicity of ev_meet
    (and (<= a a2) (<= b b2) (> (ev_meet a b) (ev_meet a2 b2)))
    ; Violation of (1d): evidence laundering across meet
    (not (= (= (ev_meet a b) LVL_PROVED)
            (and (= a LVL_PROVED) (= b LVL_PROVED))))
    ; Violation of (2): non-PROVED certificate selects a distinct rewrite in either pass
    (and (not (= ir0 cand1)) (not (= lvl1 LVL_PROVED)) (= ir1 cand1))
    (and (not (= ir1 cand2)) (not (= lvl2 LVL_PROVED)) (= ir2 cand2))
    ; Violation of (3a): composed pipeline output fails to refine ir0
    (not ref_ir2_ir0)
    ; Violation of (3b): composed effective evidence is not PROVED
    (not (= eff2 LVL_PROVED))
    ; Violation of (3c): an unverified/unsound candidate is ever emitted
    (and (not (= ir0 cand1)) (not ref_cand1_ir0) (= ir1 cand1))
    (and (not (= ir1 cand2)) (not ref_cand2_ir1) (= ir2 cand2))
))

(check-sat)
