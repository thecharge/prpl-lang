; Unique nonzero epoch safely avoids clearing marks; no wrap.
(set-option :timeout 15000)
(declare-const k Int)
(declare-const q Int)
(declare-const prev Int)
(assert (and (<= 0 k) (< k q) (<= q 4096) (<= 0 prev k)))
(assert (not (and (not (= (+ k 1) prev)) (<= 1 (+ k 1) 4096))))
(check-sat)
