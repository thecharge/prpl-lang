; Theorem P5: Deterministic cap Loop Commutativity (expect: unsat)
; Round-indexed output slots guarantee schedule-independent final array equality.
; expect: unsat
(set-logic QF_LIA)
(declare-const r0 Int)
(declare-const r1 Int)
(declare-const out_a0 Int)
(declare-const out_a1 Int)
(declare-const out_b0 Int)
(declare-const out_b1 Int)
; Schedule A writes (0 then 1), Schedule B writes (1 then 0) into disjoint indexed slots.
(assert (= out_a0 r0))
(assert (= out_a1 r1))
(assert (= out_b1 r1))
(assert (= out_b0 r0))
; Negated goal: schedules produce differing output arrays.
(assert (or (not (= out_a0 out_b0)) (not (= out_a1 out_b1))))
(check-sat)
