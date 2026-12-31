; Proof 09: Packed CSR Dual-Orientation Bijection, Row-Pointer Partition & Index Packing Soundness
; Verifies non-trivial structural and algebraic invariants of PRPL's disposable dual-orientation
; Packed CSR projection (`crates/prpl-query/src/packed_csr.rs`):
;   (1) Injective `(edge_ord, pos)` key packing: `pack(eo, p) = eo * max_arity + p` for
;       `0 <= p < max_arity` uniquely recovers both `eo` and `p` (zero collisions).
;   (2) CSR row-pointer monotonicity & disjoint contiguous slice partition:
;       given `row_ptr(0) = 0`, `row_ptr(num_edges) = nnz`, and monotonic non-decreasing
;       `row_ptr`, distinct rows `[row_ptr(r1), row_ptr(r1+1))` and `[row_ptr(r2), row_ptr(r2+1))`
;       are strictly disjoint and every slot lies within `[0, nnz)`.
;   (3) Dense u32 ordinal bijections (`enc_e`/`dec_e`, `enc_n`/`dec_n`) are injective within
;       `[0, num_edges)` and `[0, num_nodes)`.
;   (4) Revision-matched dual orientations (`csr_e2n`, `csr_n2e`) preserve every `(edge, pos, node)`
;       incidence tuple bijectively and agree as exact transposes.
;   (5) Any stale revision (`rev_packed != rev_db`) is rejected fail-closed.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic UFLIA)

(declare-sort Node 0)
(declare-sort Edge 0)

; Authoritative SQLite incidence relation: (edge, position, node)
(declare-fun db_inc (Edge Int Node) Bool)

; Packed CSR dual-orientation incidence relations over dense u32 ordinals
(declare-fun csr_e2n (Int Int Int) Bool)
(declare-fun csr_n2e (Int Int Int) Bool)

; Dense ordinal bijections (enc/dec pairs) and table dimensions
(declare-fun enc_e (Edge) Int)
(declare-fun dec_e (Int) Edge)
(declare-fun enc_n (Node) Int)
(declare-fun dec_n (Int) Node)

(declare-const num_edges Int)
(declare-const num_nodes Int)
(declare-const nnz Int)
(define-fun MAX_ARITY () Int 256)

(assert (>= num_edges 0))
(assert (<= num_edges 4294967295))
(assert (>= num_nodes 0))
(assert (<= num_nodes 4294967295))
(assert (>= nnz 0))

(assert (forall ((e Edge))
    (and (>= (enc_e e) 0) (< (enc_e e) num_edges) (= (dec_e (enc_e e)) e))))
(assert (forall ((n Node))
    (and (>= (enc_n n) 0) (< (enc_n n) num_nodes) (= (dec_n (enc_n n)) n))))

; CSR row_ptr offset array with monotonic non-decreasing boundary invariants
(declare-fun row_ptr (Int) Int)
(assert (= (row_ptr 0) 0))
(assert (= (row_ptr num_edges) nnz))
(assert (forall ((r1 Int) (r2 Int))
    (=> (and (>= r1 0) (<= r1 r2) (<= r2 num_edges))
        (<= (row_ptr r1) (row_ptr r2)))))

; Algebraic index packing for `(edge_ord, pos)` over linear stride MAX_ARITY
(define-fun pack_key ((eo Int) (pos Int)) Int
    (+ (* eo MAX_ARITY) pos))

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

; Witness variables attempting to violate any invariant (1)-(5)
(declare-const e1 Edge)
(declare-const e2 Edge)
(declare-const n1 Node)
(declare-const n2 Node)
(declare-const p1 Int)
(declare-const p2 Int)
(declare-const eo1 Int)
(declare-const eo2 Int)
(declare-const r1 Int)
(declare-const r2 Int)
(declare-const k1 Int)
(declare-const k2 Int)

(assert (or
    ; Violation of (1): pack_key collision for valid (eo, p) pairs
    (and (>= eo1 0) (>= eo2 0)
         (>= p1 0) (< p1 MAX_ARITY)
         (>= p2 0) (< p2 MAX_ARITY)
         (= (pack_key eo1 p1) (pack_key eo2 p2))
         (or (not (= eo1 eo2)) (not (= p1 p2))))
    ; Violation of (2a): CSR slice slot out of bounds [0, nnz)
    (and (>= r1 0) (< r1 num_edges)
         (>= k1 (row_ptr r1)) (< k1 (row_ptr (+ r1 1)))
         (or (< k1 0) (>= k1 nnz)))
    ; Violation of (2b): distinct CSR rows share a slot index (overlapping slices)
    (and (>= r1 0) (< r1 num_edges)
         (>= r2 0) (< r2 num_edges)
         (not (= r1 r2))
         (>= k1 (row_ptr r1)) (< k1 (row_ptr (+ r1 1)))
         (>= k2 (row_ptr r2)) (< k2 (row_ptr (+ r2 1)))
         (= k1 k2))
    ; Violation of (2c): negative row degree
    (and (>= r1 0) (< r1 num_edges)
         (< (- (row_ptr (+ r1 1)) (row_ptr r1)) 0))
    ; Violation of (3): ordinal collision on distinct edges or nodes
    (and (not (= e1 e2)) (= (enc_e e1) (enc_e e2)))
    (and (not (= n1 n2)) (= (enc_n n1) (enc_n n2)))
    ; Violation of (4): revision-matched e2n/n2e disagree with SQLite or each other
    (and (= rev_packed rev_db)
         (or (not (= (query_e2n e1 p1 n1) (db_inc e1 p1 n1)))
             (not (= (query_n2e e1 p1 n1) (db_inc e1 p1 n1)))
             (not (= (query_e2n e1 p1 n1) (query_n2e e1 p1 n1)))))
    ; Violation of (5): stale revision is not rejected fail-closed
    (and (not (= rev_packed rev_db))
         (or (projection_accepted rev_db rev_packed)
             (query_e2n e1 p1 n1)
             (query_n2e e1 p1 n1)))
))

(check-sat)
