//! Integration tests for `prpl-backend-smt` (`Task 7.2`):
//! verifies `ver_prove.prpl`, `ver_prove_int256.prpl`, `06_proofs.prpl`,
//! real vendored Z3 soundness (non-boundary counterexample, guarded overflow-freedom,
//! sub/mul/div F002 checks, IEEE 754 `Float64`, `@bound(n)` `for` & `while` unrolling,
//! `std/bits` & `std/math`, boolean/record/array lowering), and ≤20-word counterexamples.

use prpl_backend_smt::{
    SolverKind, bv64_lit, expr_to_smt2, format_counterexample, fp64_lit, lower_program_proofs,
    prove_pir_module, prove_program, prove_unroll_bound,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::ast::Item;
use prpl_syntax::parse;
use std::fs;
use std::path::PathBuf;

fn proto_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL")
        .join(rel)
}

#[test]
fn ver_prove_conformance_matches_expected_proved_failed_and_f002_overflow() {
    let src = fs::read_to_string(proto_path("conformance/cases/ver_prove.prpl")).unwrap();
    let parsed = parse(&src, "ver_prove.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);

    let checked = check_program(&parsed.program, "ver_prove.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let outcomes = prove_pir_module(&pir);
    assert_eq!(outcomes.len(), 3);

    // 1. clamp stays inside the limits -> PROVED by vendored Z3
    assert_eq!(outcomes[0].name, "clamp stays inside the limits");
    assert!(outcomes[0].proved, "{:?}", outcomes[0]);
    assert_eq!(outcomes[0].solver, SolverKind::VendoredZ3);
    assert!(outcomes[0].smt2.contains("(_ BitVec 64)"));

    // 2. clamp without the assumption -> FAILED with <=20-word Counterexample
    assert_eq!(outcomes[1].name, "clamp without the assumption");
    assert!(!outcomes[1].proved);
    assert_eq!(outcomes[1].solver, SolverKind::VendoredZ3);
    let cx1 = outcomes[1].counterexample.as_deref().unwrap();
    assert!(cx1.starts_with("Counterexample:"));
    assert!(cx1.split_whitespace().count() <= 20, "too long: {cx1}");

    // 3. add can overflow -> FAILED with F002 whole-number overflow from real Z3 model
    assert_eq!(outcomes[2].name, "add can overflow");
    assert!(!outcomes[2].proved);
    assert_eq!(outcomes[2].solver, SolverKind::VendoredZ3);
    let cx2 = outcomes[2].counterexample.as_deref().unwrap();
    assert!(cx2.contains("whole-number overflow (F002)"), "got: {cx2}");
    assert!(cx2.split_whitespace().count() <= 20, "too long: {cx2}");
}

#[test]
fn ver_prove_int256_and_example_06_proofs_are_proved_by_real_z3() {
    for rel in [
        "conformance/cases/ver_prove_int256.prpl",
        "examples/06_proofs.prpl",
    ] {
        let src = fs::read_to_string(proto_path(rel)).unwrap();
        let parsed = parse(&src, rel);
        assert!(parsed.diags.is_empty(), "{rel}: {:?}", parsed.diags);
        let outcomes = prove_program(&parsed.program);
        assert_eq!(outcomes.len(), 1);
        assert!(
            outcomes[0].proved,
            "{rel} should prove cleanly in real Z3: {:?}",
            outcomes[0]
        );
        assert_eq!(outcomes[0].solver, SolverKind::VendoredZ3);
        assert_eq!(outcomes[0].obligations, 2);
        assert!(outcomes[0].smt2.contains("zero_extend"));
    }
}

#[test]
fn soundness_z3_finds_interior_needle_counterexample_that_grid_search_misses() {
    let src = r#"
prove "needle in haystack fails" {
    let x: int(0, 1000) = any()
    assert(x != 739)
}
"#;
    let parsed = parse(src, "needle.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 1);
    assert!(!outcomes[0].proved, "Z3 must falsify x != 739");
    let cx = outcomes[0].counterexample.as_deref().unwrap();
    assert!(
        cx.contains("x = 739"),
        "expected exact model x = 739, got: {cx}"
    );
}

#[test]
fn signed_arith_overflow_checks_cover_add_sub_mul_div_neg_and_safe_bounds() {
    let src = r#"
prove "bounded add sub mul div prove overflow free" {
    let a: int(-100, 100) = any()
    let b: int(1, 50) = any()
    let s = a + b
    let d = a - b
    let p = a * 3
    let q = a / 4
    let r = a % 4
    let n = -a
    assert(s - b == a)
    assert(d + b == a)
    assert(p == a + a + a)
    assert(q * 4 + r == a)
    assert(-n == a)
}

prove "unguarded sub overflows" {
    let a: int = any()
    let b: int = any()
    assert(a - b == a - b)
}

prove "unguarded mul overflows" {
    let a: int = any()
    assert(a * 2 == a * 2)
}

prove "div by zero overflows" {
    let a: int(1, 10) = any()
    let b: int(0, 10) = any()
    assert(a / b >= 0)
}

prove "neg i64 min overflows" {
    let a: int = any()
    assert(-a == -a)
}
"#;
    let parsed = parse(src, "arith.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 5);
    assert!(outcomes[0].proved, "bounded arith: {:?}", outcomes[0]);
    for (idx, o) in outcomes[1..].iter().enumerate() {
        assert!(!o.proved, "case {idx} must fail with F002: {o:?}");
        assert!(
            o.counterexample
                .as_deref()
                .unwrap_or("")
                .contains("whole-number overflow (F002)"),
            "case {idx} expected F002, got {:?}",
            o.counterexample
        );
    }
}

#[test]
fn bound_unrolling_verifies_for_range_symbolic_range_and_while_loops() {
    let src = r#"
@bound(4)
prove "sum of 4 ones equals 4" {
    let start: int(0, 100) = any()
    let mut acc: int = start
    for i in 0..4 {
        acc += 1
    }
    assert(acc == start + 4)
}

@bound(4)
prove "wrong loop invariant fails with real counterexample" {
    let start: int(0, 100) = any()
    let mut acc: int = start
    for i in 0..4 {
        acc += 1
    }
    assert(acc == start + 3)
}

@bound(3)
prove "symbolic range and while unrolling" {
    let n: int(0, 3) = any()
    let mut count: int = 0
    for i in 0..n {
        count += 1
    }
    assert(count == n)

    let mut down: int = n
    for down > 0 {
        down -= 1
    }
    assert(down == 0)
}
"#;
    let parsed = parse(src, "loops.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 3);
    assert!(outcomes[0].proved, "{:?}", outcomes[0]);
    assert!(!outcomes[1].proved, "{:?}", outcomes[1]);
    assert!(outcomes[2].proved, "{:?}", outcomes[2]);
}

#[test]
fn bits_math_booleans_and_if_else_merging_verify_in_z3() {
    let src = r#"
use "std/bits"
use "std/math"

fn choose(flag: bool, a: int, b: int): int {
    let mut out: int = b
    if flag {
        out = a
    } else {
        out = b
    }
    return out
}

prove "bits math and boolean branches" {
    let flag: bool = any()
    let x: int(-50, 50) = any()
    let y: int(-50, 50) = any()
    assert(choose(flag, x, y) == x || choose(flag, x, y) == y)
    assert(math.abs(x) >= 0)
    assert(math.min(x, y) <= math.max(x, y))

    let a: int(0, 100) = any()
    let b: int(0, 100) = any()
    assert(bits.band(a, b) == bits.band(b, a))
    assert(bits.bor(a, b) == bits.bor(b, a))
    assert(bits.bxor(a, a) == 0)
    assert(bits.bnot(bits.bnot(a)) == a)
    let { diff, borrow } = bits.sub_borrow(a, a, 0)
    assert(diff == 0 && borrow == 0)
}

prove "boolean negation fails cleanly" {
    let flag: bool = any()
    assert(flag && !flag)
}
"#;
    let parsed = parse(src, "helpers.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes[0].proved, "{:?}", outcomes[0]);
    assert!(!outcomes[1].proved);
    assert!(
        outcomes[1]
            .counterexample
            .as_deref()
            .unwrap_or("")
            .contains("flag =")
    );
}

#[test]
fn ieee754_float64_proves_and_catches_nan_counterexample() {
    let src = r#"
use "std/math"

fn half(x: float): float {
    return x / 2.0
}

@bound(16)
prove "finite float halving preserves order" {
    let x: float = any()
    assume(x >= 0.0 && x <= 100.0)
    assert(half(x) >= 0.0 && half(x) <= x)
    assert(math.abs(-x) == x)
}

prove "float add sub mul identities on bounded values" {
    let x: float = any()
    assume(x >= 1.0 && x <= 10.0)
    assert(x + 0.0 == x)
    assert(x - x == 0.0)
    assert(x * 1.0 == x)
}

prove "unguarded float self equality fails on NaN" {
    let x: float = any()
    assert(x == x)
}
"#;
    let parsed = parse(src, "fp.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let obs = lower_program_proofs(&parsed.program);
    assert_eq!(obs.len(), 3);
    assert_eq!(obs[0].unroll_bound, 16);
    assert!(obs[0].smt2.contains("QF_BVFP"));
    assert!(obs[0].smt2.contains("Float64"));
    assert!(obs[0].smt2.contains("@bound(16)"));
    assert_eq!(bv64_lit(-1), "#xffffffffffffffff");
    assert!(fp64_lit(2.0).starts_with("(fp #b0 "));

    // Verify prove_unroll_bound and expr_to_smt2 helpers directly.
    let first_pd = parsed
        .program
        .items
        .iter()
        .find_map(|i| match i {
            Item::ProveDecl(pd) => Some(pd),
            _ => None,
        })
        .unwrap();
    assert_eq!(prove_unroll_bound(first_pd), 16);

    let outcomes = prove_program(&parsed.program);
    assert!(
        outcomes[0].proved,
        "finite float halving should prove: {:?}",
        outcomes[0]
    );
    assert!(
        outcomes[1].proved,
        "float identities should prove: {:?}",
        outcomes[1]
    );
    assert!(!outcomes[2].proved, "IEEE 754 NaN must falsify x == x");
    let cx = outcomes[2].counterexample.as_deref().unwrap();
    assert!(cx.contains("NaN"), "expected NaN counterexample, got: {cx}");

    // Verify <=20-word counterexample formatting including long-reason clamping.
    let msg = format_counterexample("range violated", &[("x", "5".to_owned())]);
    assert_eq!(msg, "Counterexample: range violated fails with x = 5.");
    let empty_msg = format_counterexample("too many words ".repeat(15).trim(), &[]);
    assert!(empty_msg.split_whitespace().count() <= 20);

    // Verify expr_to_smt2 AST helper across all literal, ident, and call variants.
    let expr_src =
        "let _ = !(1 + 2 - 3 * 4 / 2 % 2 == 0 && 1 != 2 || 1 < 2 && 2 <= 2 && 3 > 1 && 3 >= 3)";
    let ep = parse(expr_src, "e.prpl");
    if let Some(Item::Stmt(prpl_syntax::ast::Stmt::Let { value, .. })) = ep.program.items.first() {
        let s = expr_to_smt2(value);
        assert!(s.contains("bvadd") && s.contains("bvsub") && s.contains("bvmul"));
        assert!(s.contains("#x0000000000000001"));
    }
    let expr_src2 = "let _ = f(x, 2.5, true, false)";
    let ep2 = parse(expr_src2, "e2.prpl");
    if let Some(Item::Stmt(prpl_syntax::ast::Stmt::Let { value, .. })) = ep2.program.items.first() {
        let s = expr_to_smt2(value);
        assert!(
            s.starts_with("(f x (fp ") && s.contains("true false)"),
            "got: {s}"
        );
    }
    assert_eq!(fp64_lit(-2.5), "(fp #b1 #b10000000000 #x4000000000000)");
}

#[test]
fn mutant_killers_cover_negative_floats_unsigned_records_merges_and_bits() {
    let src = r#"
use "std/bits"
use "std/math"

type MixedRec = { u: u64, f: float, b: bool, xs: u64[2], fs: float[2], bs: bool[2] }

fn inc(v: int): int {
    return v + 1
}

prove "falsifiable float bound catches finite non-nan model" {
    let x: float = any()
    assume(x > 1.0 && x < 10.0)
    assert(x <= 4.0)
}

prove "float strict comparisons and if-else merges" {
    let flag: bool = any()
    let a: float = any()
    let b: float = any()
    assume(a >= 1.0 && a <= 5.0 && b >= 6.0 && b <= 10.0)
    let mut mf: float = b
    let mut mb: bool = false
    if flag {
        mf = a
        mb = true
    } else {
        mf = b
        mb = false
    }
    assert((mf < 6.0) == mb)
    assert((mf > 5.0) == !mb)
    assert(mb == flag)
}

prove "unsigned u64 record comparisons and array/record merges" {
    let r: MixedRec = any()
    assume(r.u > 0 && r.xs[0] >= 0 && r.xs[1] <= r.xs[1])
    assert(r.u >= 1)
    assert(!(r.u < 0))
    assert(r.xs.len() == 2)
    assert(r.b == r.b)
    assert(r.bs[0] == r.bs[0])
    assume(r.f >= 0.0 && r.f <= 1.0 && r.fs[0] >= 0.0 && r.fs[0] <= 1.0)
    assert(r.f >= 0.0 && r.fs[0] >= 0.0)
}

@bound(4)
prove "non-zero range sequential calls concrete bits and math" {
    let x: int(0, 10) = any()
    let mut acc: int = 0
    for i in 2..5 {
        acc += i
    }
    assert(acc == 9)
    assert(inc(x) + inc(x) == x + x + 2)
    assert(bits.shl(1, 3) == 8)
    assert(bits.shr(16, 2) == 4)
    assert(bits.band(6, 3) == 2)
    assert(bits.bor(4, 2) == 6)
    assert(bits.bxor(5, 3) == 6)
    assert(math.min(3, 7) == 3)
    assert(math.max(3, 7) == 7)
}
"#;
    let parsed = parse(src, "killers.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 4);
    assert!(!outcomes[0].proved, "x in (1, 10) must falsify x <= 4.0");
    let cx = outcomes[0].counterexample.as_deref().unwrap();
    assert!(
        !cx.contains("NaN"),
        "must be finite float counterexample: {cx}"
    );
    assert!(outcomes[1].proved, "float merges: {:?}", outcomes[1]);
    assert!(outcomes[2].proved, "unsigned MixedRec: {:?}", outcomes[2]);
    assert!(outcomes[3].proved, "bits/math/range: {:?}", outcomes[3]);
}
