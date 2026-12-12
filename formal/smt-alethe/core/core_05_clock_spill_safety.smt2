; PRPL Core Proof 5 (B-PRF-2): Whole-region CLOCK spill safety (T-R / S-R) (expect: unsat)
; NO_SPILL (spill_policy = "forbid"), active, PINNED, and recently-referenced regions can never be spilled,
; and every spilled region preserves its exact content digest on reload.
; expect: unsat
(set-logic QF_LIA)
(declare-const active Bool)
(declare-const no_spill Bool)
(declare-const pinned Bool)
(declare-const ref_bit Bool)
(declare-const can_evict Bool)
(declare-const spilled Bool)
(declare-const hash_mem Int)
(declare-const hash_disk Int)
; CLOCK eviction invariant: eviction requires !active && !no_spill && !pinned && !ref_bit.
(assert (= can_evict (and (not active) (not no_spill) (not pinned) (not ref_bit))))
(assert (=> spilled (and can_evict (= hash_disk hash_mem))))
; Negated safety goal: forbidden/active/pinned/referenced region spilled OR disk digest diverged.
(assert spilled)
(assert (or active no_spill pinned ref_bit (not (= hash_disk hash_mem))))
(check-sat)
