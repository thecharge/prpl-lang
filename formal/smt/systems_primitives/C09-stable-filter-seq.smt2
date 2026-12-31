; One sequence induction step preserves ordered output, not merely aggregate score; with empty base and total callbacks proves stable filter-map refinement.
(set-option :timeout 10000)
(declare-const ref (Seq Int))
(declare-const fused (Seq Int))
(declare-const x Int)
(declare-const keep Bool)
(assert (= ref fused))
(assert  (not (= (ite keep (seq.++ ref (seq.unit (* x 3))) ref) (ite keep (seq.++ fused (seq.unit (* x 3))) fused))))
(check-sat)
