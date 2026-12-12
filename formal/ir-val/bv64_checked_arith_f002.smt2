; Exact 64-bit two's-complement bit-vector (QF_BV) Translation Validation:
; Checked signed addition/subtraction/multiplication algebraic identities and
; INT64_MIN negation preserve exact value and F002 overflow fault bit.
(set-logic QF_BV)
(declare-const x (_ BitVec 64))
(define-fun i64_min () (_ BitVec 64) #x8000000000000000)
(define-fun zero () (_ BitVec 64) #x0000000000000000)
(define-fun one () (_ BitVec 64) #x0000000000000001)

; 1. x + 0 never overflows in 64-bit signed arithmetic and equals x
(define-fun add0_ov () Bool (not (= ((_ sign_extend 1) (bvadd x zero))
                                    (bvadd ((_ sign_extend 1) x) ((_ sign_extend 1) zero)))))
; 2. x - 0 never overflows and equals x
(define-fun sub0_ov () Bool (not (= ((_ sign_extend 1) (bvsub x zero))
                                    (bvsub ((_ sign_extend 1) x) ((_ sign_extend 1) zero)))))
; 3. x * 1 never overflows and equals x
(define-fun mul1_ov () Bool (not (= ((_ sign_extend 64) (bvmul x one))
                                    (bvmul ((_ sign_extend 64) x) ((_ sign_extend 64) one)))))
; 4. -x overflows iff x == INT64_MIN (so folding -INT64_MIN is forbidden; non-MIN negates cleanly)
(define-fun neg_ov () Bool (= x i64_min))
(define-fun neg_ov_exact () Bool (not (= ((_ sign_extend 1) (bvneg x))
                                         (bvneg ((_ sign_extend 1) x)))))

(assert (or
  add0_ov (not (= (bvadd x zero) x))
  sub0_ov (not (= (bvsub x zero) x))
  mul1_ov (not (= (bvmul x one) x))
  (not (= neg_ov neg_ov_exact))))
(check-sat)
