; Arithmetic-elision obligation: prove exact intermediate before lowering unchecked.
(set-option :timeout 10000)
(declare-const a Int)
(declare-const b Int)
(declare-const lo Int)
(declare-const hi Int)
(assert (and (<= lo a hi) (<= lo b hi) (<= lo (+ a b) hi)))
(assert  (not (<= lo (+ a b) hi)))
(check-sat)
