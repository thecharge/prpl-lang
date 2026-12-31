; Durable acknowledgement prefix survives abstract recovery; relies on durable ordered marker and authenticated/verifiable frames.
(set-option :timeout 10000)
(declare-const payloadDurable Int)
(declare-const markerDurable Int)
(declare-const ack Int)
(declare-const recovered Int)
(assert (and (<= 0 markerDurable payloadDurable) (<= 0 ack markerDurable) (= recovered markerDurable)))
(assert  (not (<= ack recovered payloadDurable)))
(check-sat)
