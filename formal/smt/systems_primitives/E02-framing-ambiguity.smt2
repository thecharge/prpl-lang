; Strict application boundary excludes simultaneous Content-Length and Transfer-Encoding; not a full HTTP parser proof.
(set-option :timeout 10000)
(declare-const hasCL Bool)
(declare-const hasTE Bool)
(declare-const accept Bool)
(assert (= accept (not (and hasCL hasTE))))
(assert  (not (=> accept (not (and hasCL hasTE)))))
(check-sat)
