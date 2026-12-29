; Proof 14: IEEE-754 / Real-Arithmetic Bounds, Interpolation, Rounding & NaN/Inf Safety
; Verifies PRPL's `math` stdlib numerical soundness properties:
;   (1) `clamp(x, lo, hi)` bounds (`lo <= clamp(x, lo, hi) <= hi`),
;       fixed-point (`lo <= x <= hi => clamp(x, lo, hi) = x`),
;       monotonicity (`x1 <= x2 => clamp(x1, lo, hi) <= clamp(x2, lo, hi)`),
;       and idempotence (`clamp(clamp(x, lo, hi), lo, hi) = clamp(x, lo, hi)`).
;   (2) `lerp(a, b, 0) = a`, `lerp(a, b, 1) = b`, convex-hull containment
;       `a <= lerp(a, b, t) <= b`, and monotonicity in `t` for `0 <= t1 <= t2 <= 1`.
;   (3) Rounding order `floor(x) <= trunc(x) <= ceil(x)` for BOTH non-negative
;       (`y >= 0`) AND negative (`y_neg < 0`) real numbers.
;   (4) IEEE-754 NaN/Inf fail-closed predicates: non-finite operands never pass
;       checked finite arithmetic gates, NaN dominates and never equals itself,
;       and checked classification is commutative.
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
(declare-const t1 Real)
(declare-const t2 Real)
(assert (and (>= t 0.0) (<= t 1.0)))
(assert (and (>= t1 0.0) (<= t1 t2) (<= t2 1.0)))

; --- Part C: floor <= trunc <= ceil for BOTH non-negative AND negative reals ---
(declare-const y Real)
(declare-const fl Int)
(declare-const tr Int)
(declare-const cl Int)

(assert (>= y 0.0))
(assert (<= (to_real fl) y))
(assert (< y (+ (to_real fl) 1.0)))
(assert (< (- (to_real cl) 1.0) y))
(assert (<= y (to_real cl)))
; For y >= 0, trunc(y) rounds toward zero, so trunc(y) = floor(y)
(assert (= tr fl))

(declare-const y_neg Real)
(declare-const fl_n Int)
(declare-const tr_n Int)
(declare-const cl_n Int)

(assert (< y_neg 0.0))
(assert (<= (to_real fl_n) y_neg))
(assert (< y_neg (+ (to_real fl_n) 1.0)))
(assert (< (- (to_real cl_n) 1.0) y_neg))
(assert (<= y_neg (to_real cl_n)))
; For y_neg < 0, trunc(y_neg) rounds toward zero, so trunc(y_neg) = ceil(y_neg)
(assert (= tr_n cl_n))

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
    ; (1b) clamp fixed-point violated on [lo, hi]
    (and (>= x lo) (<= x hi) (not (= (clamp x lo hi) x)))
    ; (1c) clamp monotonicity violated
    (and (<= x1 x2) (> (clamp x1 lo hi) (clamp x2 lo hi)))
    ; (1d) clamp idempotence violated
    (not (= (clamp (clamp x lo hi) lo hi) (clamp x lo hi)))
    ; (2a) lerp endpoints violated
    (not (= (lerp a b 0.0) a))
    (not (= (lerp a b 1.0) b))
    ; (2b) lerp convex-hull containment violated
    (and (<= a b) (or (< (lerp a b t) a) (> (lerp a b t) b)))
    ; (2c) lerp monotonicity in t violated
    (and (<= a b) (> (lerp a b t1) (lerp a b t2)))
    ; (3a) floor <= trunc <= ceil violated for non-negative y
    (> fl tr)
    (> tr cl)
    (> (to_real fl) y)
    (< (to_real cl) y)
    ; (3b) floor <= trunc <= ceil violated for negative y_neg
    (> fl_n tr_n)
    (> tr_n cl_n)
    (> (to_real fl_n) y_neg)
    (< (to_real cl_n) y_neg)
    ; (4a) NaN or Inf passes checked finite gate
    (and (or (is_nan cls1) (is_nan cls2) (is_inf cls1) (is_inf cls2))
         (fp_checked_ok cls1 cls2 overflow))
    ; (4b) NaN propagates as non-NaN
    (and (or (is_nan cls1) (is_nan cls2))
         (not (is_nan (fp_checked_cls cls1 cls2 overflow))))
    ; (4c) IEEE-754 NaN equals itself
    (and (is_nan cls1) (fp_eq cls1 v1 cls1 v1))
    ; (4d) Checked classification is not commutative
    (not (= (fp_checked_cls cls1 cls2 overflow) (fp_checked_cls cls2 cls1 overflow)))
))

(check-sat)
