; PRPL Core Proof 5 (B-PRF-2): Whole-region CLOCK spill safety (T-R / S-R) (expect: unsat)
; NO_SPILL (spill_policy = "forbid"), active, and PINNED regions can never be spilled.
; expect: unsat
(set-logic QF_LIA)
(declare-const active Bool)
(declare-const no_spill Bool)
(declare-const pinned Bool)
(declare-const spilled Bool)
; CLOCK eviction invariant: spill allowed only if !active && !no_spill && !pinned.
(assert (=> spilled (and (not active) (not no_spill) (not pinned))))
; Negated goal: an active, NO_SPILL, or pinned slot was spilled.
(assert spilled)
(assert (or active no_spill pinned))
(check-sat)
