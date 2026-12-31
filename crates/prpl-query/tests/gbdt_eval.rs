//! Integration tests for pure-Rust Q16.16 GBDT evaluator and SMT exporter (`Task 4.8`).

use prpl_constants::graph::{GBDT_Q16_ONE, GBDT_Q16_TWO};
use prpl_query::gbdt_eval::{GbdtEnsemble, build_pair_features_q16, f32_to_q16, q16_to_f32};

#[test]
fn gbdt_eval_is_bit_exact_and_clamped_to_proof03_bounds() {
    let model = GbdtEnsemble::default_mutant_ranker();
    let x = [
        f32_to_q16(1.5),
        f32_to_q16(0.8),
        f32_to_q16(0.4),
        f32_to_q16(0.1),
    ];
    let h = [
        f32_to_q16(0.5),
        f32_to_q16(0.1),
        f32_to_q16(0.0),
        f32_to_q16(0.0),
    ];
    let feats = build_pair_features_q16(&x, &h);
    assert_eq!(feats.len(), 8);

    let s1 = model.predict_heuristic_q16(&feats);
    let s2 = model.predict_heuristic_q16(&feats);
    assert_eq!(s1, s2, "Q16.16 inference must be bit-exact deterministic");
    assert!(
        (GBDT_Q16_ONE..=GBDT_Q16_TWO).contains(&s1),
        "Q16.16 score must stay in [65536, 131072], got {s1}"
    );
    let sf = q16_to_f32(s1);
    assert!((1.0..=2.0).contains(&sf));

    // Extreme inputs must still strictly obey Proof 03 [1.0, 2.0] clamp
    let extreme_lo = vec![i32::MIN; 8];
    let extreme_hi = vec![i32::MAX; 8];
    assert!((GBDT_Q16_ONE..=GBDT_Q16_TWO).contains(&model.predict_heuristic_q16(&extreme_lo)));
    assert!((GBDT_Q16_ONE..=GBDT_Q16_TWO).contains(&model.predict_heuristic_q16(&extreme_hi)));
}

#[test]
fn gbdt_eval_offline_training_separates_survived_mutants() {
    let mut samples = Vec::new();
    for i in 0..20 {
        // Survived mutants have large |x - h| on feature 1
        samples.push((vec![i * 1000, 50_000 + i * 500, 0, 0], true));
        // Killed mutants have small |x - h| on feature 1
        samples.push((vec![-i * 1000, 2_000 + i * 100, 0, 0], false));
    }
    let trained = GbdtEnsemble::train_offline(&samples, 4, 32_768);
    let survived_score = trained.predict_heuristic_q16(&[10_000, 60_000, 0, 0]);
    let killed_score = trained.predict_heuristic_q16(&[-10_000, 1_000, 0, 0]);
    assert!(
        survived_score > killed_score,
        "trained GBDT must rank survived mutants higher ({survived_score} vs {killed_score})"
    );
    assert!((GBDT_Q16_ONE..=GBDT_Q16_TWO).contains(&survived_score));
    assert!((GBDT_Q16_ONE..=GBDT_Q16_TWO).contains(&killed_score));
}

#[test]
fn gbdt_eval_exports_valid_qf_lia_smt_and_verifies_with_z3_if_present() {
    let model = GbdtEnsemble::default_mutant_ranker();
    let smt = model.export_qf_lia_smt();
    assert!(smt.contains("(set-logic QF_LIA)"));
    assert!(smt.contains("(declare-const f_0 Int)"));
    assert!(smt.contains("(define-fun clamped_score () Int"));
    assert!(smt.contains("(check-sat)"));
    // Balanced parentheses check
    let open = smt.bytes().filter(|&b| b == b'(').count();
    let close = smt.bytes().filter(|&b| b == b')').count();
    assert_eq!(open, close, "SMT-LIB2 output must have balanced parens");

    let mut cmd = std::process::Command::new("z3");
    cmd.arg("-in");
    if let Ok(mut guard) = prpl_test_support::ChildGuard::spawn_with_stdin(&mut cmd) {
        use std::io::Write as _;
        if let Some(stdin) = guard.stdin_mut() {
            let _ = stdin.write_all(smt.as_bytes());
        }
        if let Ok(output) = guard.wait_with_output() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                stdout.trim() == "unsat",
                "Z3 must prove Proof 03 clamp invariant unsat, got: {stdout}"
            );
        }
    }
}
