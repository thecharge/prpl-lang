; Proof 18: X.509 Certificate Chain Verification & Expiry Fail-Closed Soundness
; Verifies PRPL's TLS/X.509 certificate chain validator fails closed on:
;   (1) Expired certificate (`now > not_after`) at leaf, intermediate, or root.
;   (2) Not-yet-valid certificate (`now < not_before`) at leaf, intermediate, or root.
;   (3) Untrusted root (`not root_in_trust_store`).
;   (4) Exceeded maximum chain depth (`chain_depth > MAX_CHAIN_DEPTH` or `< 1`).
;   (5) Hostname / SAN mismatch (`not leaf_host_matches`).
;   (6) Invalid signature or non-CA issuer (`not leaf_sig_valid`, `not inter_sig_valid`,
;       `not inter_is_ca`, or `not root_is_ca`).
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

(define-fun MAX_CHAIN_DEPTH () Int 10)

; Current wall-clock timestamp (seconds since epoch)
(declare-const now Int)

; Leaf certificate validity & binding
(declare-const leaf_not_before Int)
(declare-const leaf_not_after Int)
(declare-const leaf_host_matches Bool)
(declare-const leaf_sig_valid Bool)

; Intermediate CA certificate validity & binding
(declare-const inter_not_before Int)
(declare-const inter_not_after Int)
(declare-const inter_is_ca Bool)
(declare-const inter_sig_valid Bool)

; Root CA certificate validity & trust anchor status
(declare-const root_not_before Int)
(declare-const root_not_after Int)
(declare-const root_is_ca Bool)
(declare-const root_in_trust_store Bool)

; Observed chain depth (number of certificates from leaf to root)
(declare-const chain_depth Int)

(define-fun time_valid ((t Int) (nb Int) (na Int)) Bool
    (and (>= t nb) (<= t na)))

(define-fun depth_valid ((d Int)) Bool
    (and (>= d 1) (<= d MAX_CHAIN_DEPTH)))

; Fail-closed X.509 chain verification predicate
(define-fun cert_chain_verified () Bool
    (and (depth_valid chain_depth)
         (time_valid now leaf_not_before leaf_not_after)
         (time_valid now inter_not_before inter_not_after)
         (time_valid now root_not_before root_not_after)
         leaf_sig_valid
         inter_sig_valid
         inter_is_ca
         root_is_ca
         root_in_trust_store
         leaf_host_matches))

; Assert negation of any of the six fail-closed security invariants:
(assert (or
    ; (1) Expired certificate accepted
    (and (or (> now leaf_not_after)
             (> now inter_not_after)
             (> now root_not_after))
         cert_chain_verified)
    ; (2) Not-yet-valid certificate accepted
    (and (or (< now leaf_not_before)
             (< now inter_not_before)
             (< now root_not_before))
         cert_chain_verified)
    ; (3) Untrusted root accepted
    (and (not root_in_trust_store)
         cert_chain_verified)
    ; (4) Chain depth out of bounds accepted
    (and (or (> chain_depth MAX_CHAIN_DEPTH)
             (< chain_depth 1))
         cert_chain_verified)
    ; (5) Hostname mismatch accepted
    (and (not leaf_host_matches)
         cert_chain_verified)
    ; (6) Invalid signature or non-CA issuer accepted
    (and (or (not leaf_sig_valid)
             (not inter_sig_valid)
             (not inter_is_ca)
             (not root_is_ca))
         cert_chain_verified)
))

(check-sat)
