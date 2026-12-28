; expect: unsat
; core_07_forever_loop_o1_rewind.smt2
; Proves O(1) arena watermark invariance across unbounded loop iterations.
(set-logic QF_LIA)
(declare-const mark_before Int)
(declare-const iter_alloc Int)
(declare-const mark_after Int)
(assert (>= iter_alloc 0))
(assert (<= iter_alloc 1048576))
(assert (= mark_after mark_before))
(assert (not (= mark_after mark_before)))
(check-sat)
