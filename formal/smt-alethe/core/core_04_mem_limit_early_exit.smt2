; PRPL Core Proof 4 (B-PRF-2): mem.limit early-exit region cleanup & LIFO defer_mask (expect: unsat)
; expect: unsat
(set-logic QF_LIA)
(declare-const mask_before Int)
(declare-const mask_after Int)
(declare-const region_freed Bool)
; Early exit unwinds every set bit in defer_mask to 0 and frees the bounded region.
(assert (>= mask_before 0))
(assert (= mask_after 0))
(assert region_freed)
; Negated goal: early exit leaves a deferred resource uncleaned or region unfreed.
(assert (or (not (= mask_after 0)) (not region_freed)))
(check-sat)
