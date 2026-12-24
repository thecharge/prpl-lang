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

fn fixture_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/language")
        .join(rel)
}

fn assert_failed_cx(outcome: &prpl_backend_smt::ProveOutcome, name: &str, needle: &str) {
    assert_eq!(outcome.name, name);
    assert!(!outcome.proved);
    assert_eq!(outcome.solver, SolverKind::VendoredZ3);
    let cx = outcome.counterexample.as_deref().unwrap();
    assert!(cx.contains(needle), "expected `{needle}` in `{cx}`");
    assert!(cx.split_whitespace().count() <= 20, "too long: {cx}");
}

#[test]
fn unsigned_word_obligations_retain_high_bits_and_detect_overflow() {
    let parsed = parse(
        r"prove `unsigned masks and comparisons` {
    let x: u64 = any()
    let high: u64 = 0x8000000000000000
    assert((high >> 63) == 1)
    assert(high > -1 && -1 < high)
    assert(x != -1)
    assert(~~x == x)
}
prove `unsigned increment can fail` {
    let x: u64 = any()
    assert(x + 1 > x)
}
prove `no truncating a wide result` {
    let x: u128 = 1
    assert((x << 96) == 0)
}",
        "widths.prpl",
    );
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 3);
    assert!(outcomes[0].proved, "{:?}", outcomes[0]);
    assert!(!outcomes[1].proved);
    assert!(
        outcomes[1]
            .counterexample
            .as_deref()
            .is_some_and(|s| s.contains("F002"))
    );
    assert_eq!(outcomes[2].status, prpl_backend_smt::ProofStatus::Unknown);
}

#[test]
fn signed_integer_proof_preserves_odd_bounds_above_binary64_precision() {
    let parsed = parse(
        r"prove `odd endpoint is reachable` {
    let x: int(9007199254740993, 9007199254740993) = any()
    assert(x == 9007199254740993)
}
prove `rounded endpoint differs` {
    let x: int(-9007199254740993, -9007199254740993) = any()
    assert(x == -9007199254740992)
}",
        "range.prpl",
    );
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let results = prove_program(&parsed.program);
    assert_eq!(results.len(), 2);
    assert!(results[0].proved, "{:?}", results[0]);
    assert_failed_cx(&results[1], "rounded endpoint differs", "-9007199254740993");
}

#[test]
fn ver_prove_conformance_matches_expected_proved_failed_and_f002_overflow() {
    let src = fs::read_to_string(fixture_path("conformance/cases/ver_prove.prpl")).unwrap();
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
    assert_failed_cx(
        &outcomes[1],
        "clamp without the assumption",
        "Counterexample:",
    );

    // 3. add can overflow -> FAILED with F002 whole-number overflow from real Z3 model
    assert_failed_cx(
        &outcomes[2],
        "add can overflow",
        "whole-number overflow (F002)",
    );
}

#[test]
fn ver_prove_int256_and_example_06_proofs_are_proved_by_real_z3() {
    for rel in [
        "conformance/cases/ver_prove_int256.prpl",
        "examples/06_proofs.prpl",
    ] {
        let src = fs::read_to_string(fixture_path(rel)).unwrap();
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
    let src = r"
prove `needle in haystack fails` {
    let x: int(0, 1000) = any()
    assert(x != 739)
}
";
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
    let src = r"
prove `bounded add sub mul div prove overflow free` {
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

prove `unguarded sub overflows` {
    let a: int = any()
    let b: int = any()
    assert(a - b == a - b)
}

prove `unguarded mul overflows` {
    let a: int = any()
    assert(a * 2 == a * 2)
}

prove `divisor can be zero` {
    let a: int(1, 10) = any()
    let b: int(0, 10) = any()
    assert(a / b >= 0)
}

prove `neg i64 min overflows` {
    let a: int = any()
    assert(-a == -a)
}
";
    let parsed = parse(src, "arith.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 5);
    assert!(outcomes[0].proved, "bounded arith: {:?}", outcomes[0]);
    for i in [1, 2, 4] {
        assert_failed_cx(
            &outcomes[i],
            &outcomes[i].name,
            "whole-number overflow (F002)",
        );
    }
    assert_failed_cx(
        &outcomes[3],
        "divisor can be zero",
        "division by zero (F004)",
    );
}

#[test]
fn inclusive_loop_proofs_cover_the_last_iteration_without_incrementing_max() {
    let parsed = parse(
        r"
@bound(2)
prove `closed literal endpoint` {
    let mut count = 0
    for i in 9223372036854775806..=9223372036854775807 { count += 1 }
    assert(count == 2)
}
@bound(3)
prove `closed symbolic endpoint` {
    let lo: int(9223372036854775805, 9223372036854775807) = any()
    let mut count = 0
    for i in lo..=9223372036854775807 { count += 1 }
    assert(count == 9223372036854775807 - lo + 1)
}
@bound(2)
prove `false on final iteration` {
    let hi: int(9223372036854775806, 9223372036854775807) = any()
    for i in 9223372036854775806..=hi { assert(i != 9223372036854775807) }
}
",
        "closed.prpl",
    );
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let results = prove_program(&parsed.program);
    assert_eq!(results.len(), 3);
    assert!(results[0].proved, "{:?}", results[0]);
    assert!(results[1].proved, "{:?}", results[1]);
    assert!(!results[2].proved, "{:?}", results[2]);
    assert!(results[2].counterexample.is_some(), "{:?}", results[2]);
}

#[test]
fn bound_unrolling_verifies_for_range_symbolic_range_and_while_loops() {
    let src = r"
@bound(4)
prove `sum of 4 ones equals 4` {
    let start: int(0, 100) = any()
    let mut acc: int = start
    for i in 0..4 {
        acc += 1
    }
    assert(acc == start + 4)
}

@bound(4)
prove `wrong loop invariant fails with real counterexample` {
    let start: int(0, 100) = any()
    let mut acc: int = start
    for i in 0..4 {
        acc += 1
    }
    assert(acc == start + 3)
}

@bound(3)
prove `symbolic range and while unrolling` {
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
";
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
    let src = r"
use `std/bits`
use `std/math`

fn choose(flag: bool, a: int, b: int): int {
    let mut out: int = b
    if flag {
        out = a
    } else {
        out = b
    }
    return out
}

prove `bits math and boolean branches` {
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

prove `boolean negation fails cleanly` {
    let flag: bool = any()
    assert(flag && !flag)
}
";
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
    let src = r"
use `std/math`

fn half(x: float): float {
    return x / 2.0
}

@bound(16)
prove `finite float halving preserves order` {
    let x: float = any()
    assume(x >= 0.0 && x <= 100.0)
    assert(half(x) >= 0.0 && half(x) <= x)
    assert(math.abs(-x) == x)
}

prove `float add sub mul identities on bounded values` {
    let x: float = any()
    assume(x >= 1.0 && x <= 10.0)
    assert(x + 0.0 == x)
    assert(x - x == 0.0)
    assert(x * 1.0 == x)
}

prove `unguarded float self equality fails on NaN` {
    let x: float = any()
    assert(x == x)
}
";
    let parsed = parse(src, "fp.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let obs = lower_program_proofs(&parsed.program);
    assert_eq!(obs.len(), 3);
    assert_eq!(obs[0].unroll_bound, 16);
    assert!(obs[0].smt2.contains("QF_BVFP") && obs[0].smt2.contains("Float64"));
    assert!(obs[0].smt2.contains("@bound(16)"));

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
    assert!(outcomes[0].proved, "halving: {:?}", outcomes[0]);
    assert!(outcomes[1].proved, "identities: {:?}", outcomes[1]);
    assert!(!outcomes[2].proved, "IEEE 754 NaN must falsify x == x");
    let cx = outcomes[2].counterexample.as_deref().unwrap();
    assert!(cx.contains("NaN"), "expected NaN counterexample, got: {cx}");
}

#[test]
fn smt_literal_counterexample_and_expr_helpers() {
    assert_eq!(bv64_lit(-1), "#xffffffffffffffff");
    assert!(fp64_lit(2.0).starts_with("(fp #b0 "));

    // Verify <=20-word counterexample formatting including long-reason clamping.
    let msg = format_counterexample("range violated", &[("x", "5".to_owned())]);
    assert_eq!(msg, "Counterexample: range violated for input x = 5.");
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
    let src = r"
use `std/bits`
use `std/math`

type MixedRec = { u: u64, f: float, b: bool, xs: u64[2], fs: float[2], bs: bool[2] }

fn inc(v: int): int {
    return v + 1
}

prove `falsifiable float bound catches finite non-nan model` {
    let x: float = any()
    assume(x > 1.0 && x < 10.0)
    assert(x <= 4.0)
}

prove `float strict comparisons and if-else merges` {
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

prove `unsigned u64 record comparisons and array/record merges` {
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
prove `non-zero range sequential calls concrete bits and math` {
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
";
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

#[test]
fn integer_power_checks_the_actual_result_and_each_overflow() {
    let source = r"
prove `product differs` { assert(2 ^ 3 == 6) }
prove `cube` { assert(2 ^ 3 == 8) }
prove `empty product` { assert(0 ^ 0 == 1) }
prove `overflow` { assert(2 ^ 63 > 0) }
prove `minimum` { assert((-2) ^ 63 == -9223372036854775807 - 1) }
prove `floating product differs` { assert(2.0 ^ 3.0 == 6.0) }
prove `symbolic exponent` {
    let n: int(2, 3) = any()
    let x = 2 ^ n
    assert(x == 4 || x == 8)
}
prove `odd exponent` {
    let n: int(9223372036854775807, 9223372036854775807) = any()
    assert((-1) ^ n == -1)
}
prove `negative exponent` { assert(1 ^ (-1) == 1) }
";
    let parsed = parse(source, "power.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 9);
    assert_failed_cx(&outcomes[0], "product differs", "assertion failed");
    assert!(outcomes[1].proved);
    assert!(outcomes[2].proved);
    assert_failed_cx(&outcomes[3], "overflow", "F002");
    assert!(outcomes[4].proved);
    assert!(!outcomes[5].proved);
    assert!(outcomes[6].proved);
    assert!(outcomes[7].proved);
    assert_failed_cx(&outcomes[8], "negative exponent", "F002");
}

#[test]
fn unknown_calls_and_invalid_indices_cannot_produce_a_proof() {
    let source = r"
prove `wrong length` { assert(len([1]) == 0) }
prove `invalid index` { let xs = [7, 9]
    assert(xs[5] == 9) }
prove `negative index` { let xs = [7, 9]
    assert(xs[-2] == 7) }
prove `valid index` { let xs = [7, 9]
    let i: int(0, 1) = any()
    assert(xs[i] == 7 || xs[i] == 9) }
prove `valid length` { assert(len([1]) == 1) }
prove `unmodeled builtin` { assert(abs(2) == 0) }
";
    let parsed = parse(source, "index.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 6);
    assert!(!outcomes[0].proved, "{:?}", outcomes[0]);
    assert!(!outcomes[1].proved, "{:?}", outcomes[1]);
    assert!(outcomes[2].proved, "{:?}", outcomes[2]);
    assert!(outcomes[3].proved, "{:?}", outcomes[3]);
    assert!(outcomes[4].proved, "{:?}", outcomes[4]);
    assert!(!outcomes[5].proved, "{:?}", outcomes[5]);
}

#[test]
fn generic_record_projection_preserves_the_selected_field() {
    let source = r"
type Route<T> = { path: text, payload: T }
fn payload<T>(route: Route<T>): T { return route.payload }
prove `integer payload` {
    let n: int = any()
    let route: Route<int> = { path: `/code`, payload: n }
    assert(payload(route) == n)
}
prove `wrong payload` {
    let n: int = any()
    let route: Route<int> = { path: `/code`, payload: 42 }
    assert(payload(route) == n)
}
prove `distinct text` {
    let route: Route<text> = { path: `/code`, payload: `route` }
    assert(payload(route) != route.path)
}
prove `wrong text` {
    let route: Route<text> = { path: `/code`, payload: `route` }
    assert(payload(route) == route.path)
}
";
    let parsed = parse(source, "route.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 4);
    assert!(outcomes[0].proved, "{:?}", outcomes[0]);
    assert_failed_cx(&outcomes[1], "wrong payload", "assertion failed");
    assert!(outcomes[2].proved, "{:?}", outcomes[2]);
    assert_failed_cx(&outcomes[3], "wrong text", "assertion failed");
}

#[test]
fn proofs_require_reachable_port_conversions_to_succeed() {
    let source = r"
type Port = int(1, 65535)
fn port(n: int): Port { return n }
prove `below range` { assert(port(0) == 0) }
prove `above range` { assert(port(65536) == 65536) }
prove `endpoints` { assert(port(65535) == 65535 && port(1) == 1) }
prove `guarded` {
    let n: int = any()
    if n >= 1 && n <= 65535 { assert(port(n) == n) }
}
prove `reachable invalid field` {
    let n: int = any()
    let listener: { port: Port } = { port: n }
    assert(listener.port == n)
}
prove `short circuit` {
    let n: int = any()
    assert(n < 1 || n > 65535 || port(n) == n)
    assert(!(n >= 1 && n <= 65535 && port(n) != n))
}
";
    let parsed = parse(source, "port.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 6);
    assert_failed_cx(&outcomes[0], "below range", "assertion failed");
    assert_failed_cx(&outcomes[1], "above range", "assertion failed");
    assert!(outcomes[2].proved, "{:?}", outcomes[2]);
    assert!(outcomes[3].proved, "{:?}", outcomes[3]);
    assert_failed_cx(&outcomes[4], "reachable invalid field", "assertion failed");
    assert!(outcomes[5].proved, "{:?}", outcomes[5]);
}

#[test]
fn proofs_check_the_winning_record_spread_value() {
    let source = r"
type Config = { port: int(1, 65535) }
type Node = { port: int(1, 65535), next?: Node }
prove `invalid nested spread` {
    let root: Node = { ...{ port: 1, next: { port: 0 } } }
    assert(root.port == 1)
}
prove `valid nested spread` {
    let root: Node = { ...{ port: 1, next: { port: 65535 } } }
    assert(root.next.port == 65535)
}
prove `invalid spread` {
    let n: int = any()
    let config: Config = { ...{ port: n } }
    assert(config.port == n)
}
prove `valid override` {
    let config: Config = { port: 0, ...{ port: 42 } }
    assert(config.port == 42)
}
";
    let parsed = parse(source, "spread.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 4);
    assert_failed_cx(&outcomes[0], "invalid nested spread", "assertion failed");
    assert!(outcomes[1].proved, "{:?}", outcomes[1]);
    assert_failed_cx(&outcomes[2], "invalid spread", "assertion failed");
    assert!(outcomes[3].proved, "{:?}", outcomes[3]);
}

#[test]
fn guarded_arrays_validate_writes_negative_offsets_and_value_ranges() {
    let source = r"
fn store(n: int, i: int): int {
    let mut xs: u8[2] = [3, 4]
    xs[i] = n
    return xs[-1]
}
prove `invalid high` { assert(store(256, -1) == 256) }
prove `invalid low` { assert(store(-1, -1) == -1) }
prove `invalid index` { assert(store(2, 2) == 4) }
prove `valid endpoints` { assert(store(0, -1) == 0 && store(255, 1) == 255) }
prove `unmodified element` { assert(store(1, -2) == 4) }
";
    let parsed = parse(source, "guarded.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let outcomes = prove_program(&parsed.program);
    assert_eq!(outcomes.len(), 5);
    for (outcome, name) in
        outcomes[..3]
            .iter()
            .zip(["invalid high", "invalid low", "invalid index"])
    {
        assert_failed_cx(outcome, name, "assertion failed");
    }
    for outcome in &outcomes[3..] {
        assert!(outcome.proved, "{outcome:?}");
    }
}
