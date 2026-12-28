; Proof 11: SQ8 Vector Dictionary Interning Exact Score & Identity Equivalence
; Verifies that deduplicating identical 64-byte SQ8 quantized vectors into a
; content-addressed representation dictionary with node postings preserves:
;   (1) Exact SQ8 dot product, quantized L2 norms, and cosine similarity scores
;       for every pair of nodes (including cross-bucket and same-bucket pairs).
;   (2) Distinct node identities: two distinct nodes (node_id_a != node_id_b)
;       sharing an identical quantized vector remain distinct members of the
;       posting list and expand to distinct output pairs.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic UFLRA)

(declare-sort Node 0)
(declare-sort QVec 0)
(declare-sort RepId 0)

; Authoritative per-node SQ8 quantized vector
(declare-fun node_qvec (Node) QVec)

; Content-addressed dictionary mapping QVec <-> RepId
(declare-fun intern (QVec) RepId)
(declare-fun dict_vec (RepId) QVec)

; Exact SQ8 scoring primitives over quantized vectors
(declare-fun dot_sq8 (QVec QVec) Real)
(declare-fun norm_sq8 (QVec) Real)
(declare-fun cos_sq8 (QVec QVec) Real)

; Posting list membership: node belongs to representative bucket r
(declare-fun in_posting (RepId Node) Bool)

; Dictionary round-trip axiom: every interned ID recovers its exact SQ8 vector
(assert (forall ((q QVec)) (= (dict_vec (intern q)) q)))

; Posting invariant: a node is in posting r iff intern(node_qvec(n)) == r
(assert (forall ((r RepId) (n Node))
    (= (in_posting r n) (= (intern (node_qvec n)) r))))

; Direct vs dictionary-interned scoring evaluators
(define-fun direct_cos ((x Node) (y Node)) Real
    (cos_sq8 (node_qvec x) (node_qvec y)))

(define-fun interned_cos ((r1 RepId) (r2 RepId)) Real
    (cos_sq8 (dict_vec r1) (dict_vec r2)))

; Expanded pair emission from dictionary postings (distinct nodes only)
(define-fun expanded_pair ((x Node) (y Node)) Bool
    (and (not (= x y))
         (in_posting (intern (node_qvec x)) x)
         (in_posting (intern (node_qvec y)) y)))

; Witness nodes: node_a and node_b are distinct but share the exact same SQ8 vector;
; node_c is any third node (same or different vector).
(declare-const node_a Node)
(declare-const node_b Node)
(declare-const node_c Node)
(declare-const rep_a RepId)
(declare-const rep_b RepId)
(declare-const rep_c RepId)

(assert (not (= node_a node_b)))
(assert (= (node_qvec node_a) (node_qvec node_b)))
(assert (= rep_a (intern (node_qvec node_a))))
(assert (= rep_b (intern (node_qvec node_b))))
(assert (= rep_c (intern (node_qvec node_c))))

; Assert negation of score equivalence or distinct identity preservation:
(assert (or
    ; Violation of (1a): duplicate vectors fail to map to the same dictionary entry
    (not (= rep_a rep_b))
    ; Violation of (1b): dictionary dot/norm/cosine differs from direct scoring
    (not (= (dot_sq8 (dict_vec rep_a) (dict_vec rep_c))
            (dot_sq8 (node_qvec node_a) (node_qvec node_c))))
    (not (= (norm_sq8 (dict_vec rep_a)) (norm_sq8 (node_qvec node_a))))
    (not (= (interned_cos rep_a rep_c) (direct_cos node_a node_c)))
    (not (= (interned_cos rep_b rep_c) (direct_cos node_b node_c)))
    (not (= (interned_cos rep_a rep_b) (direct_cos node_a node_b)))
    ; Violation of (2a): either node is lost from the shared posting bucket
    (not (in_posting rep_a node_a))
    (not (in_posting rep_a node_b))
    ; Violation of (2b): same-bucket pair (node_a, node_b) is dropped in expansion
    (not (expanded_pair node_a node_b))
    ; Violation of (2c): cross-bucket expansion drops (node_a, node_c) or (node_b, node_c)
    (and (not (= node_a node_c)) (not (expanded_pair node_a node_c)))
    (and (not (= node_b node_c)) (not (expanded_pair node_b node_c)))
))

(check-sat)
