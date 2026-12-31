; Exhaustive bitvector identity for signed-i8 to unsigned-dot transform including -128.
(set-option :timeout 10000)
(declare-const a (_ BitVec 8))
(declare-const b (_ BitVec 8))
(assert true)
(assert  (not (= (bvmul ((_ sign_extend 24) a) ((_ sign_extend 24) b)) (bvsub (bvmul ((_ zero_extend 24) (bvxor a #x80)) ((_ sign_extend 24) b)) (bvmul #x00000080 ((_ sign_extend 24) b))))))
(check-sat)
