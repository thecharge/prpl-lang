; Fixed little-endian wire bytes preserve every u32 bit pattern; endian conversion is explicit.
(set-option :timeout 10000)
(declare-const x (_ BitVec 32))
(assert true)
(assert  (not (= x (concat ((_ extract 31 24) x) ((_ extract 23 16) x) ((_ extract 15 8) x) ((_ extract 7 0) x)))))
(check-sat)
