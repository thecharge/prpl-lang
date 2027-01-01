; Unbounded inductive proof (base case + inductive step) for examples/fpga_hdl/controller.prpl
; Encodes Idle=0, Armed=1, Active=2, Fault=3 and saturating counter next_count.
; Positive obligation: Z3 MUST return `unsat` (zero counterexamples for all t >= 0).

(set-logic QF_LIA)

(define-fun valid_state ((s Int)) Bool
  (and (>= s 0) (<= s 3)))

(define-fun inv ((s Int) (c Int) (lim Int)) Bool
  (and (valid_state s) (>= lim 1) (>= c 0) (<= c lim)))

(define-fun next_count ((c Int) (en Bool) (lim Int)) Int
  (ite (or (<= lim 0) (< c 0))
       0
       (ite (not en)
            (ite (> c lim) lim c)
            (ite (>= c lim) lim (+ c 1)))))

(define-fun controller_step ((s Int) (en Bool) (clr Bool) (flt Bool)) Int
  (ite flt
       3
       (ite (= s 3)
            (ite clr 0 3)
            (ite (= s 0)
                 (ite en 1 0)
                 (ite (= s 1)
                      (ite en 2 0)
                      (ite clr 0 2))))))

; Base case: reset state (Idle=0, c=0) for any lim >= 1 satisfies inv.
(declare-const lim_0 Int)
(assert (>= lim_0 1))

; Inductive step: arbitrary reachable state (s, c) satisfying inv, arbitrary inputs.
(declare-const s Int)
(declare-const c Int)
(declare-const lim Int)
(declare-const en Bool)
(declare-const clr Bool)
(declare-const flt Bool)

(assert (inv s c lim))

(define-fun s_next () Int (controller_step s en clr flt))
(define-fun c_next () Int (next_count c en lim))

; Negate conjunction of base case + inductive preservation + safety properties:
(assert
  (not
    (and
      ; Base case
      (inv 0 0 lim_0)
      ; Inductive state & counter invariant preservation
      (inv s_next c_next lim)
      ; Fault priority: asserting fault always enters Fault=3
      (=> flt (= s_next 3))
      ; Fault latch: Fault=3 without clear stays Fault=3
      (=> (and (= s 3) (not clr)) (= s_next 3))
      ; Fault recovery: Fault=3 with clear and !fault returns to Idle=0
      (=> (and (= s 3) (not flt) clr) (= s_next 0))
      ; Counter monotonicity when enabled
      (=> en (>= c_next c)))))

(check-sat)
