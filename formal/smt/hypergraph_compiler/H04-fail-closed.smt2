; PROVED evidence, exact plan/context and sound rule are jointly necessary.
(set-option :timeout 15000)
(declare-const level Int)
(declare-const exact Bool)
(declare-const sound Bool)
(declare-const selected Bool)
(assert (and (<= 0 level 4) (= selected (and (= level 4) exact sound))))
(assert (not (=> selected (and (= level 4) exact sound))))
(check-sat)
