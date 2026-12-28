; Proof 12: Proof-Carrying Optimization Fail-Closed Selection Soundness
; Verifies PRPL's proof-carrying optimization (PCO) gate in `prpl-opt`:
;   (1) A candidate IR rewrite (arena rewind, bounds elision, stream fusion) is
;       selected ONLY when its refinement certificate has evidence level PROVED(4).
;   (2) Whenever the certificate is BOUNDED(3), TESTED(2), UNKNOWN(1), or FAILED(0),
;       the pass MUST fall back to the original validated IR.
;   (3) Under the certificate soundness axiom (PROVED => semantic refinement),
;       the emitted IR is guaranteed to preserve validated semantics for all levels.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

; 5-state evidence lattice constants
(define-fun LVL_FAILED () Int 0)
(define-fun LVL_UNKNOWN () Int 1)
(define-fun LVL_TESTED () Int 2)
(define-fun LVL_BOUNDED () Int 3)
(define-fun LVL_PROVED () Int 4)

; Original validated IR identifier, candidate rewritten IR identifier, and certificate level
(declare-const ir_orig Int)
(declare-const ir_cand Int)
(declare-const cert_lvl Int)
(declare-const orig_valid Bool)
(declare-const cand_refines_orig Bool)

; Input IR is already validated; certificate level is a valid lattice element
(assert orig_valid)
(assert (and (>= cert_lvl LVL_FAILED) (<= cert_lvl LVL_PROVED)))

; Soundness axiom of the refinement certifier:
; (a) Reflexivity: an unchanged IR trivially refines itself.
; (b) A PROVED certificate implies semantic refinement of the original IR.
(assert (=> (= ir_orig ir_cand) cand_refines_orig))
(assert (=> (= cert_lvl LVL_PROVED) cand_refines_orig))

; Fail-closed PCO selection function
(define-fun select_ir ((orig Int) (cand Int) (lvl Int)) Int
    (ite (= lvl LVL_PROVED) cand orig))

; Semantic validity of the selected IR
(define-fun output_sound ((orig Int) (cand Int) (lvl Int) (ok Bool) (refines Bool)) Bool
    (ite (= (select_ir orig cand lvl) cand)
         (and ok refines)
         ok))

; Assert negation of any of the three PCO soundness properties:
(assert (or
    ; Violation of (1): non-PROVED certificate selects a distinct candidate rewrite
    (and (not (= ir_orig ir_cand))
         (not (= cert_lvl LVL_PROVED))
         (= (select_ir ir_orig ir_cand cert_lvl) ir_cand))
    ; Violation of (2): BOUNDED, UNKNOWN, or FAILED fails to fall back to ir_orig
    (and (or (= cert_lvl LVL_BOUNDED)
             (= cert_lvl LVL_TESTED)
             (= cert_lvl LVL_UNKNOWN)
             (= cert_lvl LVL_FAILED))
         (not (= (select_ir ir_orig ir_cand cert_lvl) ir_orig)))
    ; Violation of (3a): output IR is unsound
    (not (output_sound ir_orig ir_cand cert_lvl orig_valid cand_refines_orig))
    ; Violation of (3b): an unverified/unsound rewrite is ever selected
    (and (not (= ir_orig ir_cand))
         (not cand_refines_orig)
         (= (select_ir ir_orig ir_cand cert_lvl) ir_cand))
))

(check-sat)
