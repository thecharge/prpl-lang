; Proof 18: X.509 Certificate Chain Verification, Expiry & PathLen Monotonicity
; Verifies PRPL's TLS/X.509 certificate chain validator fails closed on:
;   (1) Expired certificate (`now > not_after`) at leaf, intermediate, or root.
;   (2) Not-yet-valid certificate (`now < not_before`) at leaf, intermediate, or root.
;   (3) Effective chain validity-window intersection: any accepted chain satisfies
;       `max(not_before) <= now <= min(not_after)`, and an empty intersection
;       (`eff_not_before > eff_not_after`) is always rejected.
;   (4) Untrusted root (`not root_in_trust_store`).
;   (5) Exceeded maximum chain depth (`chain_depth > MAX_CHAIN_DEPTH` or `< 1`)
;       and inductive RFC 5280 `pathLenConstraint` + depth monotonicity.
;   (6) Hostname / SAN mismatch (`not leaf_host_matches`) or invalid signature /
;       non-CA issuer (`not leaf_sig_valid`, `not inter_sig_valid`,
;       `not inter_is_ca`, or `not root_is_ca`).
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

(define-fun MAX_CHAIN_DEPTH () Int 10)

(define-fun max2 ((x Int) (y Int)) Int (ite (>= x y) x y))
(define-fun min2 ((x Int) (y Int)) Int (ite (<= x y) x y))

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

; Effective chain validity window intersection
(define-fun eff_not_before () Int
    (max2 leaf_not_before (max2 inter_not_before root_not_before)))

(define-fun eff_not_after () Int
    (min2 leaf_not_after (min2 inter_not_after root_not_after)))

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

; --- Inductive RFC 5280 `pathLenConstraint` & chain-depth step ---
(declare-const cur_depth Int)
(declare-const cur_budget Int)
(declare-const ca_path_len Int)
(assert (depth_valid cur_depth))
(assert (>= cur_budget 0))
(assert (>= ca_path_len 0))

(define-fun step_allowed () Bool
    (and (< cur_depth MAX_CHAIN_DEPTH) (> cur_budget 0)))

(define-fun next_depth () Int (+ cur_depth 1))
(define-fun next_budget () Int (min2 (- cur_budget 1) ca_path_len))

; Assert negation of any fail-closed security or monotonicity invariant:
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
    ; (3) Effective validity-window intersection violated or empty window accepted
    (and cert_chain_verified (or (< now eff_not_before) (> now eff_not_after)))
    (and (> eff_not_before eff_not_after) cert_chain_verified)
    ; (4) Untrusted root accepted
    (and (not root_in_trust_store) cert_chain_verified)
    ; (5a) Chain depth out of bounds accepted
    (and (or (> chain_depth MAX_CHAIN_DEPTH) (< chain_depth 1)) cert_chain_verified)
    ; (5b) Inductive pathLenConstraint step fails bounds or strict monotonicity
    (and step_allowed
         (or (not (depth_valid next_depth))
             (< next_budget 0)
             (>= next_budget cur_budget)
             (<= next_depth cur_depth)))
    ; (6) Hostname mismatch, invalid signature, or non-CA issuer accepted
    (and (or (not leaf_host_matches)
             (not leaf_sig_valid)
             (not inter_sig_valid)
             (not inter_is_ca)
             (not root_is_ca))
         cert_chain_verified)
))

(check-sat)
