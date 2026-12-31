; SAT: signed remainder is not unconditional mask.
(set-option :timeout 15000)
(declare-const x (_ BitVec 64))
(assert (= x #xffffffffffffffff))
(assert (not (= (bvsrem x (_ bv4 64)) (bvand x (_ bv3 64)))))
(check-sat)
(get-model)
