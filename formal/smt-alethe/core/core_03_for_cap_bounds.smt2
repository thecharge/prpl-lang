; PRPL Core Proof 3 (B-PRF-2): for / cap range bounds & ordered slot-index safety (expect: unsat)
; Models `for i in start..end cap N` writing to output slot = i - start in buffer of length end - start.
; expect: unsat
(set-logic QF_LIA)
(declare-const start Int)
(declare-const end Int)
(declare-const i Int)
(declare-const slot Int)
(declare-const out_len Int)
(assert (>= start 0))
(assert (>= i start))
(assert (< i end))
(assert (= slot (- i start)))
(assert (= out_len (- end start)))
; Negated safety goal: loop index i is negative/out-of-range OR output slot is out of bounds.
(assert (or (< i 0) (>= i end) (< slot 0) (>= slot out_len)))
(check-sat)
