; SAT: IEEE binary32 regrouping changes result; strict backend cannot freely reassociate.
(set-option :timeout 10000)
(declare-const a (_ FloatingPoint 8 24))
(declare-const b (_ FloatingPoint 8 24))
(declare-const c (_ FloatingPoint 8 24))
(assert (and (= a ((_ to_fp 8 24) RNE 16777216.0)) (= b ((_ to_fp 8 24) RNE 1.0)) (= c ((_ to_fp 8 24) RNE (- 16777216.0)))))
(assert (not (fp.eq (fp.add RNE (fp.add RNE a b) c) (fp.add RNE a (fp.add RNE b c)))))
(check-sat)
(get-model)
