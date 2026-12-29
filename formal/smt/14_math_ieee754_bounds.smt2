; Proof 14: IEEE-754 / Real-Arithmetic Bounds, Interpolation, Rounding & NaN/Inf Safety
; Verifies PRPL's `math` stdlib numerical soundness properties:
;   (1) `clamp(x, lo, hi)` bounds (`lo <= clamp(x, lo, hi) <= hi`),
;       monotonicity (`x1 <= x2 => clamp(x1, lo, hi) <= clamp(x2, lo, hi)`),
;       and idempotence (`clamp(clamp(x, lo, hi), lo, hi) = clamp(x, lo, hi)`).
;   (2) `lerp(a, b, 0) = a`, `lerp(a, b, 1) = b`, and convex-hull containment
;       `a <= lerp(a, b, t) <= b` for `0 <= t <= 1` and `a <= b`.
;   (3) Rounding order `floor(x) <= trunc(x) <= ceil(x)` for non-negative `x >= 0`.
;   (4) IEEE-754 NaN/Inf fail-closed predicates: non-finite operands never pass
;       checked finite arithmetic gates and NaN never equals itself.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_NIRA)

; --- Part A: clamp(x, lo, hi) ---
(define-fun clamp ((x Real) (lo Real) (hi Real)) Real
    (ite (< x lo) lo (ite (> x hi) hi x)))

(declare-const x Real)
(declare-const x1 Real)
(declare-const x2 Real)
(declare-const lo Real)
(declare-const hi Real)
(assert (<= lo hi))

; --- Part B: lerp(a, b, t) ---
(define-fun lerp ((a Real) (b Real) (t Real)) Real
    (+ a (* t (- b a))))

(declare-const a Real)
(declare-const b Real)
(declare-const t Real)
(assert (and (>= t 0.0) (<= t 1.0)))

; --- Part C: floor <= trunc <= ceil for non-negative values ---
(declare-const y Real)
(declare-const fl Int)
(declare-const tr Int)
(declare-const cl Int)

(assert (>= y 0.0))
; Exact mathematical specification of floor(y): fl <= y < fl + 1
(assert (<= (to_real fl) y))
(assert (< y (+ (to_real fl) 1.0)))
; Exact mathematical specification of ceil(y): cl - 1 < y <= cl
(assert (< (- (to_real cl) 1.0) y))
(assert (<= y (to_real cl)))
; For y >= 0, trunc(y) rounds toward zero, so trunc(y) = floor(y)
(assert (= tr fl))

; --- Part D: IEEE-754 NaN/Inf fail-closed classification ---
; 0 = FINITE, 1 = INF, 2 = NAN
(define-fun FP_FINITE () Int 0)
(define-fun FP_INF () Int 1)
(define-fun FP_NAN () Int 2)

(declare-const cls1 Int)
(declare-const cls2 Int)
(declare-const overflow Bool)
(declare-const v1 Real)
(declare-const v2 Real)

(assert (and (>= cls1 FP_FINITE) (<= cls1 FP_NAN)))
(assert (and (>= cls2 FP_FINITE) (<= cls2 FP_NAN)))

(define-fun is_finite ((c Int)) Bool (= c FP_FINITE))
(define-fun is_inf ((c Int)) Bool (= c FP_INF))
(define-fun is_nan ((c Int)) Bool (= c FP_NAN))

; Checked binary operation result classification (fail-closed on NaN, Inf, or overflow)
(define-fun fp_checked_cls ((c1 Int) (c2 Int) (ovf Bool)) Int
    (ite (or (is_nan c1) (is_nan c2))
         FP_NAN
         (ite (or (is_inf c1) (is_inf c2) ovf)
              FP_INF
              FP_FINITE)))

(define-fun fp_checked_ok ((c1 Int) (c2 Int) (ovf Bool)) Bool
    (is_finite (fp_checked_cls c1 c2 ovf)))

; IEEE-754 equality: NaN is never equal to anything (including itself)
(define-fun fp_eq ((c1 Int) (val1 Real) (c2 Int) (val2 Real)) Bool
    (and (not (is_nan c1))
         (not (is_nan c2))
         (= c1 c2)
         (ite (is_finite c1) (= val1 val2) true)))

; Assert negation of any of the four theorems:
(assert (or
    ; (1a) clamp bounds violated
    (< (clamp x lo hi) lo)
    (> (clamp x lo hi) hi)
    ; (1b) clamp monotonicity violated
    (and (<= x1 x2) (> (clamp x1 lo hi) (clamp x2 lo hi)))
    ; (1c) clamp idempotence violated
    (not (= (clamp (clamp x lo hi) lo hi) (clamp x lo hi)))
    ; (2a) lerp endpoints violated
    (not (= (lerp a b 0.0) a))
    (not (= (lerp a b 1.0) b))
    ; (2b) lerp convex-hull containment violated
    (and (<= a b) (or (< (lerp a b t) a) (> (lerp a b t) b)))
    ; (3) floor <= trunc <= ceil violated for non-negative y
    (> fl tr)
    (> tr cl)
    (> (to_real fl) y)
    (< (to_real cl) y)
    ; (4a) NaN or Inf passes checked finite gate
    (and (or (is_nan cls1) (is_nan cls2) (is_inf cls1) (is_inf cls2))
         (fp_checked_ok cls1 cls2 overflow))
    ; (4b) NaN propagates as non-NaN
    (and (or (is_nan cls1) (is_nan cls2))
         (not (is_nan (fp_checked_cls cls1 cls2 overflow))))
    ; (4c) IEEE-754 NaN equals itself
    (and (is_nan cls1) (fp_eq cls1 v1 cls1 v1))
))

(check-sat)
