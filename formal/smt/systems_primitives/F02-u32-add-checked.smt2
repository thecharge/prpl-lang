; Checked u32 addition can lower to machine wrapping instruction only when widened carry is absent.
(set-option :timeout 10000)
(declare-const a (_ BitVec 32))
(declare-const b (_ BitVec 32))
(assert (= ((_ extract 32 32) (bvadd ((_ zero_extend 1) a) ((_ zero_extend 1) b))) #b0))
(assert  (not (= ((_ zero_extend 1) (bvadd a b)) (bvadd ((_ zero_extend 1) a) ((_ zero_extend 1) b)))))
(check-sat)
