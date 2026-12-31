; Proof 02: Hypergraph Dependency Closure Invariance & Monotonicity
; Verifies two soundness properties for adding vector edges (idx:vec_nn / idx:vec_sq8)
; to PRPL's 3-table UUIDv7 SQLite hypergraph:
;   (1) Invariance: Inserting edges whose position-0 kind is NOT `idx:dep`
;       cannot alter the 1-step or k-step dependency closure (inductive step).
;   (2) Monotonicity: Adding a new `idx:dep` edge can only grow (never shrink)
;       the transitive dirty-set closure used for incremental cache invalidation.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic UFLIA)

(declare-sort Node 0)
(declare-sort Edge 0)
(declare-sort Kind 0)

(declare-const KIND_IDX_DEP Kind)
(declare-const KIND_IDX_VEC_NN Kind)
(assert (not (= KIND_IDX_DEP KIND_IDX_VEC_NN)))

; Hypergraph incidence projections:
;   edge_kind(e) = node at position 0
;   edge_src(e)  = node at position 1
;   edge_dst(e)  = node at position 2
(declare-fun exists_before (Edge) Bool)
(declare-fun exists_after_vec (Edge) Bool)
(declare-fun exists_after_dep (Edge) Bool)
(declare-fun edge_kind (Edge) Kind)
(declare-fun edge_src (Edge) Node)
(declare-fun edge_dst (Edge) Node)

; Vector-only extension: every new edge in exists_after_vec has kind KIND_IDX_VEC_NN.
(assert (forall ((e Edge))
    (=> (exists_before e) (exists_after_vec e))))
(assert (forall ((e Edge))
    (=> (and (exists_after_vec e) (not (exists_before e)))
        (= (edge_kind e) KIND_IDX_VEC_NN))))

; Monotonic dependency extension: exists_after_dep is a superset of exists_before.
(assert (forall ((e Edge))
    (=> (exists_before e) (exists_after_dep e))))

; 1-step `idx:dep` relation extracted by the SQLite CTE:
(define-fun dep_before ((u Node) (v Node)) Bool
    (exists ((e Edge))
        (and (exists_before e)
             (= (edge_kind e) KIND_IDX_DEP)
             (= (edge_src e) u)
             (= (edge_dst e) v))))

(define-fun dep_after_vec ((u Node) (v Node)) Bool
    (exists ((e Edge))
        (and (exists_after_vec e)
             (= (edge_kind e) KIND_IDX_DEP)
             (= (edge_src e) u)
             (= (edge_dst e) v))))

(define-fun dep_after_dep ((u Node) (v Node)) Bool
    (exists ((e Edge))
        (and (exists_after_dep e)
             (= (edge_kind e) KIND_IDX_DEP)
             (= (edge_src e) u)
             (= (edge_dst e) v))))

; Inductive hypothesis at step k of WITH RECURSIVE:
(declare-fun reach_k_before (Node Node) Bool)
(declare-fun reach_k_after_vec (Node Node) Bool)
(declare-fun reach_k_after_dep (Node Node) Bool)

; IH1 (invariance at step k): reach_k_before == reach_k_after_vec
(assert (forall ((u Node) (v Node))
    (= (reach_k_before u v) (reach_k_after_vec u v))))
; IH2 (monotonicity at step k): reach_k_before => reach_k_after_dep
(assert (forall ((u Node) (v Node))
    (=> (reach_k_before u v) (reach_k_after_dep u v))))

; Step k+1 definitions (standard recursive CTE union):
(define-fun reach_next_before ((u Node) (v Node)) Bool
    (or (reach_k_before u v)
        (exists ((w Node)) (and (reach_k_before u w) (dep_before w v)))))

(define-fun reach_next_after_vec ((u Node) (v Node)) Bool
    (or (reach_k_after_vec u v)
        (exists ((w Node)) (and (reach_k_after_vec u w) (dep_after_vec w v)))))

(define-fun reach_next_after_dep ((u Node) (v Node)) Bool
    (or (reach_k_after_dep u v)
        (exists ((w Node)) (and (reach_k_after_dep u w) (dep_after_dep w v)))))

; Witness nodes attempting to violate either (1) invariance or (2) monotonicity:
(declare-const a Node)
(declare-const b Node)

(assert (or
    (not (= (reach_next_before a b) (reach_next_after_vec a b)))
    (and (reach_next_before a b) (not (reach_next_after_dep a b)))
))

(check-sat)
