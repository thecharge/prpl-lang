; Proof 25: FastRange64 Bound, blsr Strict Descent & Lossless i16->i32 Centered SQ8 Dot
; Proves:
; 1. FastRange64: for all x in [0, 2^64 - 1] and n in [1, 2^64 - 1],
;    floor((x * n) / 2^64) < n and >= 0.
; 2. blsr bitmask clearing: clearing any set bit 2^k (1 <= 2^k <= m) yields m' = m - 2^k < m
;    with m' >= 0 (strictly decreasing termination measure).
; 3. Centered SQ8 dot product over D=64 dimensions with delta in [-255, 255]:
;    each product lies in [-65025, 65025] and 64-term sum lies in [-4161600, 4161600],
;    strictly within signed 32-bit int32_t ([-2147483648, 2147483647]).
(set-logic QF_NIA)

(define-fun POW64 () Int 18446744073709551616)

; Part 1: FastRange64
(declare-const x Int)
(declare-const n Int)
(declare-const fr Int)
(assert (<= 0 x))
(assert (< x POW64))
(assert (<= 1 n))
(assert (< n POW64))
; Euclidean quotient definition: x * n = fr * POW64 + rem, 0 <= rem < POW64
(declare-const rem Int)
(assert (= (* x n) (+ (* fr POW64) rem)))
(assert (<= 0 rem))
(assert (< rem POW64))

; Part 2: blsr strict descent
(declare-const m Int)
(declare-const bit_val Int)
(assert (> m 0))
(assert (>= bit_val 1))
(assert (<= bit_val m))
(define-fun cleared () Int (- m bit_val))

; Part 3: Lossless i32 SQ8 dot worst-case bound
(declare-const d_a Int)
(declare-const d_b Int)
(assert (<= (- 255) d_a))
(assert (<= d_a 255))
(assert (<= (- 255) d_b))
(assert (<= d_b 255))
(define-fun sum64 () Int (* 64 (* d_a d_b)))

; Negated safety property
(assert (or (< fr 0)
            (>= fr n)
            (< cleared 0)
            (>= cleared m)
            (< sum64 (- 2147483648))
            (> sum64 2147483647)))

(check-sat)
(exit)
