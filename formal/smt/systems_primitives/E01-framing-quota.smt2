; Bound streamed request framing using declared body length and cap; no integer wrap after checked bound.
(set-option :timeout 10000)
(declare-const declared Int)
(declare-const received Int)
(declare-const chunk Int)
(declare-const cap Int)
(assert (and (<= 0 received declared cap) (<= 0 chunk (- declared received))))
(assert  (not (and (<= (+ received chunk) declared) (<= (+ received chunk) cap))))
(check-sat)
