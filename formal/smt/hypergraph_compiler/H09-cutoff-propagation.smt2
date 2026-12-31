; Red-green cutoff is on exact semantic output equality, not just a source-facet guess.
(set-option :timeout 15000)
(declare-const old Int)
(declare-const recomputed Int)
(declare-const propagate Bool)
(assert (= propagate (not (= old recomputed))))
(assert (not (and (=> (= old recomputed) (not propagate)) (=> (not (= old recomputed)) propagate))))
(check-sat)
