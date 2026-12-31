; One induction step: ordered filter-map-sum in eager and fused plans returns same next sum.
(set-option :timeout 15000)
(declare-const x Int)
(declare-const s Int)
(declare-const t Int)
(declare-const keep Bool)
(assert (and (= s t) (= keep (not (= (mod x 4) 0)))))
(assert (not (= (ite keep (+ s (+ (mod x 1024) 1)) s) (ite keep (+ t (+ (mod x 1024) 1)) t))))
(check-sat)
