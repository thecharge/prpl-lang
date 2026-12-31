; Rewind/retire returns charges monotonically; assumes no aliases/pins to reclaimed region.
(set-option :timeout 10000)
(declare-const live Int)
(declare-const release Int)
(declare-const limit Int)
(declare-const next Int)
(assert (and (<= 0 release live limit) (= next (- live release))))
(assert  (not (<= 0 next limit)))
(check-sat)
