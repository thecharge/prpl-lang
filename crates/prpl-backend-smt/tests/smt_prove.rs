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
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_unsigned_word_obligations_retain_high_bits_and_d.prpl"
        )),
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
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_signed_integer_proof_preserves_odd_bounds_above_.prpl"
        )),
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_soundness_z3_finds_interior_needle_counterexampl.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_signed_arith_overflow_checks_cover_add_sub_mul_d.prpl"
    ));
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
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_inclusive_loop_proofs_cover_the_last_iteration_w.prpl"
        )),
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_bound_unrolling_verifies_for_range_symbolic_rang.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_bits_math_booleans_and_if_else_merging_verify_in.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_ieee754_float64_proves_and_catches_nan_counterex.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_mutant_killers_cover_negative_floats_unsigned_re.prpl"
    ));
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
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_integer_power_checks_the_actual_result_and_each_.prpl"
    ));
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
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_unknown_calls_and_invalid_indices_cannot_produce.prpl"
    ));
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
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_generic_record_projection_preserves_the_selected.prpl"
    ));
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
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_proofs_require_reachable_port_conversions_to_suc.prpl"
    ));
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
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_proofs_check_the_winning_record_spread_value.prpl"
    ));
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
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-smt/smt_prove_guarded_arrays_validate_writes_negative_offsets_.prpl"
    ));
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
