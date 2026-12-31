; Proof: Loop-Invariant Precondition Hoisting Preserves Exact Fault Semantics
; Proves that hoisting a pure loop-invariant bounds check (n > 0 => len_a == len_b)
; out of a loop executed n >= 1 times produces identical fault/no-fault outcomes
; and never introduces a spurious fault when n == 0 (guarded by n > 0).
(set-logic QF_LIA)

(declare-const n Int)
(declare-const len_a Int)
(declare-const len_b Int)
(declare-const unhoisted_fault Bool)
(declare-const hoisted_fault Bool)

(assert (>= n 0))
(assert (>= len_a 0))
(assert (>= len_b 0))

; Unhoisted loop checks (len_a != len_b) on iteration 0 iff n > 0
(assert (= unhoisted_fault (and (> n 0) (not (= len_a len_b)))))
; Hoisted guard checks (n > 0 && len_a != len_b) once before loop entry
(assert (= hoisted_fault (and (> n 0) (not (= len_a len_b)))))

; Negated equivalence
(assert (not (= unhoisted_fault hoisted_fault)))

(check-sat)
(exit)
