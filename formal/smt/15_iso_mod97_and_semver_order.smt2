; Proof 15: ISO 7064 Mod-97 Error Detection & SemVer 2.0 Strict Weak Ordering
; Verifies two core PRPL stdlib/package invariants:
;   (1) ISO 7064 Mod-97 checksum error detection:
;       - Inductive weight closure: `10^0 mod 97 = 1 in [1, 96]` and for EVERY
;         `w in [1, 96]`, `(10 * w) mod 97 in [1, 96]`, proving `10^k mod 97`
;         never vanishes for any decimal position `k >= 0`.
;       - Single-digit substitution at any decimal position `k` ALWAYS changes
;         the Mod-97 residue (non-zero delta mod 97).
;       - Adjacent-digit transposition of distinct digits (`a != b`) at positions
;         `k+1` and `k` ALWAYS changes the Mod-97 residue.
;   (2) SemVer 2.0 strict weak ordering:
;       - Irreflexivity: not (v < v)
;       - Asymmetry: (v1 < v2) => not (v2 < v1)
;       - Transitivity: (v1 < v2) and (v2 < v3) => (v1 < v3)
;       - Transitivity of incomparability (equivalence): equiv(a,b) & equiv(b,c) => equiv(a,c)
;       - Prerelease precedence: (maj, min, pat, pre=true) < (maj, min, pat, pre=false)
;       - Build-metadata invariance: changing `+build` never alters ordering.
;
; Expected result: unsat (negation of theorem is unsatisfiable).

(set-logic QF_LIA)

; --- Part A: ISO 7064 Mod-97 Error Detection ---
(declare-const w Int)
(assert (and (>= w 1) (<= w 96)))

(define-fun w_next () Int (mod (* 10 w) 97))

; Distinct decimal digits d1, d2 in [0, 9]
(declare-const d1 Int)
(declare-const d2 Int)
(assert (and (>= d1 0) (<= d1 9)))
(assert (and (>= d2 0) (<= d2 9)))
(assert (not (= d1 d2)))

(define-fun abs_diff ((a Int) (b Int)) Int
    (ite (>= a b) (- a b) (- b a)))

(define-fun delta () Int (abs_diff d1 d2))

; Linear expansion of `delta * w` for delta in {1..9}
(define-fun single_err_mag ((d Int) (wt Int)) Int
    (ite (= d 1) wt
    (ite (= d 2) (* 2 wt)
    (ite (= d 3) (* 3 wt)
    (ite (= d 4) (* 4 wt)
    (ite (= d 5) (* 5 wt)
    (ite (= d 6) (* 6 wt)
    (ite (= d 7) (* 7 wt)
    (ite (= d 8) (* 8 wt)
                 (* 9 wt))))))))))

; Adjacent transposition changes value by 9 * |a - b| * w
(define-fun trans_err_mag ((d Int) (wt Int)) Int
    (* 9 (single_err_mag d wt)))

; --- Part B: SemVer 2.0 Strict Weak Ordering ---
(define-fun semver_lt
    ((maj1 Int) (min1 Int) (pat1 Int) (pre1 Bool) (prk1 Int) (bld1 Int)
     (maj2 Int) (min2 Int) (pat2 Int) (pre2 Bool) (prk2 Int) (bld2 Int)) Bool
    (or (< maj1 maj2)
        (and (= maj1 maj2) (< min1 min2))
        (and (= maj1 maj2) (= min1 min2) (< pat1 pat2))
        (and (= maj1 maj2) (= min1 min2) (= pat1 pat2)
             (or (and pre1 (not pre2))
                 (and pre1 pre2 (< prk1 prk2))))))

(declare-const a_maj Int) (declare-const a_min Int) (declare-const a_pat Int)
(declare-const a_pre Bool) (declare-const a_prk Int) (declare-const a_bld Int)
(declare-const a_bld2 Int)

(declare-const b_maj Int) (declare-const b_min Int) (declare-const b_pat Int)
(declare-const b_pre Bool) (declare-const b_prk Int) (declare-const b_bld Int)

(declare-const c_maj Int) (declare-const c_min Int) (declare-const c_pat Int)
(declare-const c_pre Bool) (declare-const c_prk Int) (declare-const c_bld Int)

(assert (and (>= a_maj 0) (>= a_min 0) (>= a_pat 0)))
(assert (and (>= b_maj 0) (>= b_min 0) (>= b_pat 0)))
(assert (and (>= c_maj 0) (>= c_min 0) (>= c_pat 0)))

(define-fun lt_aa () Bool (semver_lt a_maj a_min a_pat a_pre a_prk a_bld a_maj a_min a_pat a_pre a_prk a_bld))
(define-fun lt_ab () Bool (semver_lt a_maj a_min a_pat a_pre a_prk a_bld b_maj b_min b_pat b_pre b_prk b_bld))
(define-fun lt_ba () Bool (semver_lt b_maj b_min b_pat b_pre b_prk b_bld a_maj a_min a_pat a_pre a_prk a_bld))
(define-fun lt_bc () Bool (semver_lt b_maj b_min b_pat b_pre b_prk b_bld c_maj c_min c_pat c_pre c_prk c_bld))
(define-fun lt_cb () Bool (semver_lt c_maj c_min c_pat c_pre c_prk c_bld b_maj b_min b_pat b_pre b_prk b_bld))
(define-fun lt_ac () Bool (semver_lt a_maj a_min a_pat a_pre a_prk a_bld c_maj c_min c_pat c_pre c_prk c_bld))
(define-fun lt_ca () Bool (semver_lt c_maj c_min c_pat c_pre c_prk c_bld a_maj a_min a_pat a_pre a_prk a_bld))
(define-fun lt_aa2 () Bool (semver_lt a_maj a_min a_pat a_pre a_prk a_bld a_maj a_min a_pat a_pre a_prk a_bld2))
(define-fun lt_a2b () Bool (semver_lt a_maj a_min a_pat a_pre a_prk a_bld2 b_maj b_min b_pat b_pre b_prk b_bld))
(define-fun lt_ba2 () Bool (semver_lt b_maj b_min b_pat b_pre b_prk b_bld a_maj a_min a_pat a_pre a_prk a_bld2))

(define-fun equiv_ab () Bool (and (not lt_ab) (not lt_ba)))
(define-fun equiv_bc () Bool (and (not lt_bc) (not lt_cb)))
(define-fun equiv_ac () Bool (and (not lt_ac) (not lt_ca)))

; Assert negation of any Mod-97 or SemVer 2.0 property:
(assert (or
    ; (1a) Inductive weight closure violated for next decimal position
    (< w_next 1)
    (> w_next 96)
    ; (1b) Single-digit error undetected mod 97
    (= (mod (single_err_mag delta w) 97) 0)
    ; (1c) Adjacent-digit transposition undetected mod 97
    (= (mod (trans_err_mag delta w) 97) 0)
    ; (2a) Irreflexivity violated
    lt_aa
    ; (2b) Asymmetry violated
    (and lt_ab lt_ba)
    ; (2c) Transitivity violated
    (and lt_ab lt_bc (not lt_ac))
    ; (2d) Transitivity of incomparability (strict weak ordering) violated
    (and equiv_ab equiv_bc (not equiv_ac))
    ; (2e) Prerelease not strictly less than normal release of same (maj, min, pat)
    (not (semver_lt a_maj a_min a_pat true a_prk a_bld a_maj a_min a_pat false 0 a_bld2))
    ; (2f) Build-metadata invariance violated
    lt_aa2
    (not (= lt_ab lt_a2b))
    (not (= lt_ba lt_ba2))
))

(check-sat)
