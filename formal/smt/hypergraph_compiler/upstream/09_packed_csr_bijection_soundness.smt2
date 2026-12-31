; Proof 09: Packed CSR Dual-Orientation Projection Bijection & Fail-Closed Staleness
; Verifies that PRPL's disposable dual-orientation Packed CSR projection
; (edge_to_node and node_to_edge over dense u32 ordinals, backed by SQLite):
;   (1) When revision-matched (rev_packed == rev_db), both edge_to_node and
;       node_to_edge preserve every ordered (edge, pos, node) incidence tuple
;       bijectively with exact ordinal injectivity (no collisions).
;   (2) Dual orientations are exact transposes of one another for every tuple.
;   (3) Any stale revision (rev_packed != rev_db) is rejected fail-closed.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic UFLIA)

(declare-sort Node 0)
(declare-sort Edge 0)

; Authoritative SQLite incidence relation: (edge, position, node)
(declare-fun db_inc (Edge Int Node) Bool)

; Packed CSR dual-orientation incidence relations over dense u32 ordinals:
;   csr_e2n(edge_ord, pos, node_ord)
;   csr_n2e(node_ord, pos, edge_ord)
(declare-fun csr_e2n (Int Int Int) Bool)
(declare-fun csr_n2e (Int Int Int) Bool)

; Dense ordinal bijections (enc/dec pairs)
(declare-fun enc_e (Edge) Int)
(declare-fun dec_e (Int) Edge)
(declare-fun enc_n (Node) Int)
(declare-fun dec_n (Int) Node)

(assert (forall ((e Edge)) (and (>= (enc_e e) 0) (= (dec_e (enc_e e)) e))))
(assert (forall ((n Node)) (and (>= (enc_n n) 0) (= (dec_n (enc_n n)) n))))

; Revision tags for authoritative SQLite DB and disposable packed CSR
(declare-const rev_db Int)
(declare-const rev_packed Int)
(assert (>= rev_db 0))
(assert (>= rev_packed 0))

; Fail-closed staleness guard: projection is accepted iff revisions match exactly
(define-fun projection_accepted ((rd Int) (rp Int)) Bool
    (= rd rp))

; Construction invariants when the projection is built from rev_db
(assert (=> (= rev_packed rev_db)
    (forall ((e Edge) (p Int) (n Node))
        (= (csr_e2n (enc_e e) p (enc_n n)) (db_inc e p n)))))

(assert (=> (= rev_packed rev_db)
    (forall ((eo Int) (p Int) (no Int))
        (= (csr_n2e no p eo) (csr_e2n eo p no)))))

; Guarded query evaluators for both CSR orientations
(define-fun query_e2n ((e Edge) (p Int) (n Node)) Bool
    (and (projection_accepted rev_db rev_packed)
         (csr_e2n (enc_e e) p (enc_n n))))

(define-fun query_n2e ((e Edge) (p Int) (n Node)) Bool
    (and (projection_accepted rev_db rev_packed)
         (csr_n2e (enc_n n) p (enc_e e))))

; Witness tuples attempting to violate bijection, transpose equivalence, or staleness
(declare-const e1 Edge)
(declare-const e2 Edge)
(declare-const n1 Node)
(declare-const n2 Node)
(declare-const p1 Int)

(assert (or
    ; Violation of (1a): ordinal collision on distinct edges or nodes
    (and (not (= e1 e2)) (= (enc_e e1) (enc_e e2)))
    (and (not (= n1 n2)) (= (enc_n n1) (enc_n n2)))
    ; Violation of (1b): revision-matched e2n disagrees with SQLite incidence
    (and (= rev_packed rev_db)
         (not (= (query_e2n e1 p1 n1) (db_inc e1 p1 n1))))
    ; Violation of (1c): revision-matched n2e disagrees with SQLite incidence
    (and (= rev_packed rev_db)
         (not (= (query_n2e e1 p1 n1) (db_inc e1 p1 n1))))
    ; Violation of (2): dual orientations disagree on any (edge, pos, node)
    (and (= rev_packed rev_db)
         (not (= (query_e2n e1 p1 n1) (query_n2e e1 p1 n1))))
    ; Violation of (3): stale revision is not rejected fail-closed
    (and (not (= rev_packed rev_db))
         (or (projection_accepted rev_db rev_packed)
             (query_e2n e1 p1 n1)
             (query_n2e e1 p1 n1)))
))

(check-sat)
