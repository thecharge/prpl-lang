; Proof 13: Path Confinement & Normalization Idempotence Soundness
; Verifies PRPL's `path.normalize` and `fs.safe_path` security invariants:
;   (1) Base-directory confinement: any accepted `fs.safe_path(base, rel)` never
;       escapes above `base_depth` at any intermediate or final step (`..` escape
;       is rejected fail-closed).
;   (2) Leading `..` monotonicity: once `dd > 0`, no subsequent segment can ever
;       reduce `dd` back to 0 (escape is permanent and fail-closed).
;   (3) No absolute override: any path with an absolute root/drive prefix is
;       rejected fail-closed by `fs.safe_path`.
;   (4) Inductive arbitrary-length confinement: appending any single segment to a
;       confined state `(dd = 0, cur_depth >= base_depth)` either rejects
;       fail-closed or preserves `depth >= base_depth` and `dd = 0`.
;   (5) Normalization idempotence: `normalize(normalize(p)) = normalize(p)` on
;       arbitrary 4-segment symbolic paths and inductive canonical-form steps.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

; Segment kinds:
;   0 = SEG_EMPTY  ("." or empty "//" segment; lexical no-op)
;   1 = SEG_DOTDOT (".."; pops one normal segment or adds a leading "..")
;   2 = SEG_NAME   (normal directory/file component)
;   3 = SEG_ABS    (absolute root "/" or drive prefix)
(define-fun SEG_EMPTY () Int 0)
(define-fun SEG_DOTDOT () Int 1)
(define-fun SEG_NAME () Int 2)
(define-fun SEG_ABS () Int 3)

(define-fun valid_seg ((s Int)) Bool
    (and (>= s SEG_EMPTY) (<= s SEG_ABS)))

; --- Step transition for `path.normalize` on (leading_dotdots, normal_depth) ---
(define-fun norm_step_dd ((dd Int) (depth Int) (seg Int)) Int
    (ite (= seg SEG_DOTDOT)
         (ite (> depth 0) dd (+ dd 1))
         dd))

(define-fun norm_step_depth ((dd Int) (depth Int) (seg Int)) Int
    (ite (= seg SEG_NAME)
         (+ depth 1)
         (ite (= seg SEG_DOTDOT)
              (ite (> depth 0) (- depth 1) 0)
              depth)))

; 4-segment symbolic relative path input
(declare-const s1 Int)
(declare-const s2 Int)
(declare-const s3 Int)
(declare-const s4 Int)
(declare-const is_abs Bool)
(declare-const base_depth Int)

(assert (valid_seg s1))
(assert (valid_seg s2))
(assert (valid_seg s3))
(assert (valid_seg s4))
(assert (>= base_depth 0))

; Any SEG_ABS segment marks the path as absolute
(define-fun has_abs () Bool
    (or is_abs (= s1 SEG_ABS) (= s2 SEG_ABS) (= s3 SEG_ABS) (= s4 SEG_ABS)))

; Trace normalization of (s1, s2, s3, s4) starting from (dd=0, depth=0)
(define-fun dd1 () Int (norm_step_dd 0 0 s1))
(define-fun d1  () Int (norm_step_depth 0 0 s1))

(define-fun dd2 () Int (norm_step_dd dd1 d1 s2))
(define-fun d2  () Int (norm_step_depth dd1 d1 s2))

(define-fun dd3 () Int (norm_step_dd dd2 d2 s3))
(define-fun d3  () Int (norm_step_depth dd2 d2 s3))

(define-fun dd4 () Int (norm_step_dd dd3 d3 s4))
(define-fun d4  () Int (norm_step_depth dd3 d3 s4))

; `fs.safe_path` acceptance predicate:
;   - Must not be absolute
;   - Must never underflow base directory (`dd4 = 0`, which is monotone in steps)
(define-fun safe_path_ok () Bool
    (and (not has_abs) (= dd4 0)))

; Resolved depth relative to filesystem root at every prefix
(define-fun resolved_d1 () Int (+ base_depth (- d1 dd1)))
(define-fun resolved_d2 () Int (+ base_depth (- d2 dd2)))
(define-fun resolved_d3 () Int (+ base_depth (- d3 dd3)))
(define-fun resolved_d4 () Int (+ base_depth (- d4 dd4)))

; --- Inductive single-segment confinement & dd-monotonicity ---
(declare-const cur_dd Int)
(declare-const cur_d Int)
(declare-const cur_depth Int)
(declare-const next_seg Int)
(assert (>= cur_dd 0))
(assert (>= cur_d 0))
(assert (>= cur_depth base_depth))
(assert (valid_seg next_seg))

(define-fun step_safe_ok () Bool
    (and (not (= next_seg SEG_ABS))
         (not (and (= next_seg SEG_DOTDOT) (= cur_depth base_depth)))))

(define-fun step_next_depth () Int
    (ite (= next_seg SEG_NAME)
         (+ cur_depth 1)
         (ite (= next_seg SEG_DOTDOT)
              (- cur_depth 1)
              cur_depth)))

; --- 4-segment normalization idempotence ---
; Canonical form of (dd4, d4) consists of `dd4` leading SEG_DOTDOT segments
; followed by `d4` SEG_NAME segments (and remaining SEG_EMPTY padding).
(define-fun c_s1 () Int (ite (> dd4 0) SEG_DOTDOT (ite (> d4 0) SEG_NAME SEG_EMPTY)))
(define-fun c_s2 () Int (ite (> dd4 1) SEG_DOTDOT (ite (> (+ dd4 d4) 1) SEG_NAME SEG_EMPTY)))
(define-fun c_s3 () Int (ite (> dd4 2) SEG_DOTDOT (ite (> (+ dd4 d4) 2) SEG_NAME SEG_EMPTY)))
(define-fun c_s4 () Int (ite (> dd4 3) SEG_DOTDOT (ite (> (+ dd4 d4) 3) SEG_NAME SEG_EMPTY)))

(define-fun r_dd1 () Int (norm_step_dd 0 0 c_s1))
(define-fun r_d1  () Int (norm_step_depth 0 0 c_s1))
(define-fun r_dd2 () Int (norm_step_dd r_dd1 r_d1 c_s2))
(define-fun r_d2  () Int (norm_step_depth r_dd1 r_d1 c_s2))
(define-fun r_dd3 () Int (norm_step_dd r_dd2 r_d2 c_s3))
(define-fun r_d3  () Int (norm_step_depth r_dd2 r_d2 c_s3))
(define-fun r_dd4 () Int (norm_step_dd r_dd3 r_d3 c_s4))
(define-fun r_d4  () Int (norm_step_depth r_dd3 r_d3 c_s4))

; Assert negation of any confinement, monotonicity, or idempotence theorem:
(assert (or
    ; (1) safe_path accepts a path that escapes base_depth at any intermediate or final step
    (and safe_path_ok (< resolved_d1 base_depth))
    (and safe_path_ok (< resolved_d2 base_depth))
    (and safe_path_ok (< resolved_d3 base_depth))
    (and safe_path_ok (< resolved_d4 base_depth))
    ; (2) leading ".." count is not monotone non-decreasing across arbitrary steps
    (< (norm_step_dd cur_dd cur_d next_seg) cur_dd)
    (< (norm_step_depth cur_dd cur_d next_seg) 0)
    ; (3) safe_path accepts an absolute path override
    (and has_abs safe_path_ok)
    ; (4) inductive confinement step escapes base_depth when accepted
    (and step_safe_ok (< step_next_depth base_depth))
    ; (5a) 4-segment normalize is not idempotent
    (not (= r_dd4 dd4))
    (not (= r_d4 d4))
    ; (5b) inductive canonical-form replay steps fail to preserve canonical coordinates
    (not (= (norm_step_dd cur_dd cur_d SEG_EMPTY) cur_dd))
    (not (= (norm_step_depth cur_dd cur_d SEG_EMPTY) cur_d))
    (not (= (norm_step_dd cur_dd 0 SEG_DOTDOT) (+ cur_dd 1)))
    (not (= (norm_step_depth cur_dd 0 SEG_DOTDOT) 0))
    (not (= (norm_step_dd cur_dd cur_d SEG_NAME) cur_dd))
    (not (= (norm_step_depth cur_dd cur_d SEG_NAME) (+ cur_d 1)))
))

(check-sat)
