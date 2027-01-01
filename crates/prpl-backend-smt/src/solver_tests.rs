//! Unit tests targeting surviving mutants in `solver.rs`.

use super::*;
use std::process::Command;

#[test]
fn wait_child_with_timeout_kills_slow_child_promptly() {
    let mut child = Command::new("sleep")
        .arg("2")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sleep");
    let start = Instant::now();
    let err = wait_child_with_timeout(&mut child, "sleep", Duration::from_millis(25))
        .expect_err("slow child must time out");
    let elapsed = start.elapsed();
    assert!(
        elapsed < Duration::from_secs(1),
        "timed-out child must be killed promptly, took {elapsed:?}"
    );
    assert!(err.contains("sleep"), "unexpected error: {err}");
}

#[test]
fn run_z3_body_handles_float_only_and_array_only_formulas() {
    // Uses `Float64` without `fp.`
    let float_decl_only = "\
(declare-const x Float64)
(declare-const y Float64)
(assert (= x y))
(assert (not (= x y)))
";
    assert!(matches!(
        run_z3_body(float_decl_only, &[]),
        Ok(Verdict::Unsat)
    ));

    // Uses `fp.` without `Float64`
    let fp_op_only = "\
(declare-const x (_ FloatingPoint 11 53))
(assert (fp.isNaN x))
(assert (not (fp.isNaN x)))
";
    assert!(matches!(run_z3_body(fp_op_only, &[]), Ok(Verdict::Unsat)));

    // Uses `(Array ` without `select `
    let array_decl_only = "\
(declare-const a (Array (_ BitVec 64) (_ BitVec 64)))
(declare-const b (Array (_ BitVec 64) (_ BitVec 64)))
(assert (= a b))
(assert (not (= a b)))
";
    assert!(matches!(
        run_z3_body(array_decl_only, &[]),
        Ok(Verdict::Unsat)
    ));

    // Uses `select ` on stored array
    let array_store_select = "\
(declare-const a (Array (_ BitVec 64) (_ BitVec 64)))
(declare-const k (_ BitVec 64))
(assert (not (= (select (store a k (_ bv42 64)) k) (_ bv42 64))))
";
    assert!(matches!(
        run_z3_body(array_store_select, &[]),
        Ok(Verdict::Unsat)
    ));
}

#[test]
fn select_z3_logic_classifies_bv_fp_and_array_fragments() {
    assert_eq!(
        select_z3_logic("(declare-const x (_ BitVec 64))"),
        Some("QF_BV")
    );
    assert_eq!(
        select_z3_logic("(declare-const f Float64)"),
        Some("QF_BVFP")
    );
    assert_eq!(select_z3_logic("(assert (fp.isNaN x))"), Some("QF_BVFP"));
    assert_eq!(select_z3_logic("(declare-const a (Array Int Int))"), None);
    assert_eq!(select_z3_logic("(assert (= (select a 0) 1))"), None);
    assert_eq!(
        select_z3_logic("(declare-const a (Array Int Float64))"),
        None
    );
}
