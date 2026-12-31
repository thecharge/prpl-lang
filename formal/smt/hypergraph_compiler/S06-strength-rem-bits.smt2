; For nonnegative admitted values, exact signed remainder by powers of two equals mask.
(set-option :timeout 15000)
(declare-const x (_ BitVec 64))
(assert (bvsge x (_ bv0 64)))
(assert (not (and (= (bvsrem x (_ bv4 64)) (bvand x (_ bv3 64))) (= (bvsrem x (_ bv1024 64)) (bvand x (_ bv1023 64))))))
(check-sat)
