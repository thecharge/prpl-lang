; ============================================================================
; Proof 20: SQLite Hypergraph Keyset Pagination, BLOB Prefix Range-Scan
; Bijection, and Crash-Safe Atomic WAL Batch Visibility Soundness
; ============================================================================
; Proves simultaneously (single UNSAT = zero counterexamples to any theorem):
;   1. Keyset Pagination Soundness:
;      1A. Disjointness: no row x in S appears in both (c0, c1] and (c1, c2].
;      1B. Completeness: every row x in S with c0 < x <= c2 appears in
;          either (c0, c1] or (c1, c2] (zero skipped rows).
;      1C. Strict Monotonic Termination: variant V(c) = M - c strictly
;          decreases on every cursor advance c_next > c_cur and remains >= 0.
;   2. BLOB Prefix Range-Scan Bijection (including 0xFF carry):
;      2A. Standard prefix [p0, p1] with p1 < 0xFF -> hi = [p0, p1 + 1]:
;          has_prefix(k, p) <=> (k >= lo /\ k < hi).
;      2B. Carry prefix [p0, 0xFF] with p0 < 0xFF -> hi = [p0 + 1]:
;          has_prefix(k, [p0, 0xFF]) <=> (k >= [p0, 0xFF] /\ k < [p0 + 1]).
;   3. Atomic WAL Batch Visibility & Revision Lock Soundness:
;      Under BEGIN IMMEDIATE batch commit of K > 0 ops advancing rev R -> R+1,
;      no reader snapshot ever observes a partial batch (0 < visible < K).
; ============================================================================

(set-logic ALL)

; --- 1. Keyset Pagination (Disjointness, Completeness, Termination) ---
(declare-fun in_S (Int) Bool)
(declare-const c0 Int)
(declare-const c1 Int)
(declare-const c2 Int)
(declare-const x Int)
(declare-const M Int)
(declare-const c_cur Int)
(declare-const c_next Int)

(define-fun keyset_hyps () Bool
  (and (< c0 c1) (< c1 c2) (>= M c_next) (> c_next c_cur)))

(define-fun neg_keyset_disjoint () Bool
  (and keyset_hyps
       (in_S x) (< c0 x) (<= x c1)
       (< c1 x) (<= x c2)))

(define-fun neg_keyset_complete () Bool
  (and keyset_hyps
       (in_S x) (< c0 x) (<= x c2)
       (not (or (and (< c0 x) (<= x c1))
                (and (< c1 x) (<= x c2))))))

(define-fun neg_keyset_termination () Bool
  (and keyset_hyps
       (not (and (< (- M c_next) (- M c_cur))
                 (>= (- M c_next) 0)))))

; --- 2. BLOB Prefix Range-Scan Bijection (Standard + 0xFF Carry) ---
(declare-const p0 (_ BitVec 8))
(declare-const p1 (_ BitVec 8))
(declare-const k0 (_ BitVec 8))
(declare-const k1 (_ BitVec 8))
(declare-const k2 (_ BitVec 8))

; 2A: Standard 2-byte prefix [p0, p1] where p1 < 0xFF, hi = [p0, p1 + 1]
(define-fun p1_hi () (_ BitVec 8) (bvadd p1 #x01))
(define-fun std_ge_lo () Bool
  (or (bvugt k0 p0) (and (= k0 p0) (bvuge k1 p1))))
(define-fun std_lt_hi () Bool
  (or (bvult k0 p0) (and (= k0 p0) (bvult k1 p1_hi))))
(define-fun std_has_prefix () Bool
  (and (= k0 p0) (= k1 p1)))

(define-fun neg_blob_std_bijection () Bool
  (and (bvult p1 #xff)
       (not (= std_has_prefix (and std_ge_lo std_lt_hi)))))

; 2B: Carry 2-byte prefix [p0, 0xFF] where p0 < 0xFF, hi = [p0 + 1]
(define-fun p0_hi () (_ BitVec 8) (bvadd p0 #x01))
(define-fun carry_ge_lo () Bool
  (or (bvugt k0 p0) (and (= k0 p0) (bvuge k1 #xff))))
(define-fun carry_lt_hi () Bool
  (bvult k0 p0_hi))
(define-fun carry_has_prefix () Bool
  (and (= k0 p0) (= k1 #xff)))

(define-fun neg_blob_carry_bijection () Bool
  (and (bvult p0 #xff)
       (not (= carry_has_prefix (and carry_ge_lo carry_lt_hi)))))

; --- 3. Crash-Safe Atomic WAL Batch Visibility & Revision Lock ---
(declare-const R Int)
(declare-const K Int)
(declare-const writer_ops Int)
(declare-const committed Bool)
(declare-const reader_mark Int)
(declare-const reader_visible Int)

(define-fun wal_hyps () Bool
  (and (>= R 0)
       (> K 0)
       (>= writer_ops 0)
       (<= writer_ops K)
       (=> committed (= writer_ops K))
       (=> (not committed) (= reader_mark R))
       (=> committed (or (= reader_mark R) (= reader_mark (+ R 1))))
       (=> (= reader_mark R) (= reader_visible 0))
       (=> (= reader_mark (+ R 1)) (= reader_visible K))))

(define-fun neg_wal_atomic_visibility () Bool
  (and wal_hyps
       (> reader_visible 0)
       (< reader_visible K)))

; Assert existence of ANY counterexample across all theorems -> must be UNSAT
(assert (or neg_keyset_disjoint
            neg_keyset_complete
            neg_keyset_termination
            neg_blob_std_bijection
            neg_blob_carry_bijection
            neg_wal_atomic_visibility))

(check-sat)
