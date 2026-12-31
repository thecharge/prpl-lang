; 10x group size offers 10x fixed barrier work/transaction in rational model; latency and data work unchanged.
(set-option :timeout 10000)
(declare-const cost Int)
(declare-const group Int)
(declare-const newgroup Int)
(assert (and (> cost 0) (> group 0) (= newgroup (* 10 group))))
(assert  (not (= (* cost newgroup) (* 10 cost group))))
(check-sat)
