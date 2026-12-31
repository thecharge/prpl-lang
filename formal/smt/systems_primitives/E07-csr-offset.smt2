; CSR row range validated against total postings.
(set-option :timeout 10000)
(declare-const first Int)
(declare-const next Int)
(declare-const i Int)
(declare-const total Int)
(assert (and (<= 0 first next total) (<= first i) (< i next)))
(assert  (not (and (<= 0 i) (< i total))))
(check-sat)
