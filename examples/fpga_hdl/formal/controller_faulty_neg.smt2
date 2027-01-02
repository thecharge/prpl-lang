; Negative control for X02: faulty controller drops Fault latch when enable=true && !clear.
; Under the exact same inductive safety assertion, Z3 MUST return `sat` (counterexample exists).

(set-logic QF_LIA)

(define-fun faulty_step ((s Int) (en Bool) (clr Bool) (flt Bool)) Int
  (ite flt
       3
       (ite (= s 3)
            (ite clr 0 (ite en 2 3)) ; BUG: enable illegally escapes Fault -> Active (2)
            (ite (= s 0)
                 (ite en 1 0)
                 (ite (= s 1)
                      (ite en 2 0)
                      (ite clr 0 2))))))

(declare-const s Int)
(declare-const en Bool)
(declare-const clr Bool)
(declare-const flt Bool)

(assert (and (>= s 0) (<= s 3)))
(define-fun s_next () Int (faulty_step s en clr flt))

; Negate fault-latch safety property: must be satisfiable (counterexample found).
(assert (not (=> (and (= s 3) (not clr)) (= s_next 3))))

(check-sat)
