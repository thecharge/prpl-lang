//! Unit tests targeting surviving mutants in `solver.rs`.

use super::*;
use prpl_test_support::ChildGuard;
use std::process::Command;

const LOGIC_QF_BV: &str = "QF_BV";
const LOGIC_QF_BVFP: &str = "QF_BVFP";

struct ManagedChild {
    child: Option<std::process::Child>,
    reap: fn(std::process::Child) -> ChildGuard,
}

impl ManagedChild {
    fn spawn_null(cmd: &mut Command) -> Self {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Self {
            child: Some(cmd.spawn().expect("spawn sleep")),
            reap: ChildGuard::new,
        }
    }
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            drop((self.reap)(child));
        }
    }
}

#[test]
fn wait_child_with_timeout_kills_slow_child_promptly() {
    let mut cmd = Command::new("sleep");
    cmd.arg("2");
    let mut guard = ManagedChild::spawn_null(&mut cmd);
    let child = guard.child.as_mut().expect("managed child");
    let start = Instant::now();
    let err = wait_child_with_timeout(child, "sleep", Duration::from_millis(25))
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
    let cases = [
        // Uses `Float64` without `fp.`
        "(declare-const x Float64)\n(declare-const y Float64)\n(assert (= x y))\n(assert (not (= x y)))\n",
        // Uses `fp.` without `Float64`
        "(declare-const x (_ FloatingPoint 11 53))\n(assert (fp.isNaN x))\n(assert (not (fp.isNaN x)))\n",
        // Uses `(Array ` without `select `
        "(declare-const a (Array (_ BitVec 64) (_ BitVec 64)))\n(declare-const b (Array (_ BitVec 64) (_ BitVec 64)))\n(assert (= a b))\n(assert (not (= a b)))\n",
        // Uses `select ` on stored array
        "(declare-const a (Array (_ BitVec 64) (_ BitVec 64)))\n(declare-const k (_ BitVec 64))\n(assert (not (= (select (store a k (_ bv42 64)) k) (_ bv42 64))))\n",
    ];
    for body in cases {
        assert!(matches!(run_z3_body(body, &[]), Ok(Verdict::Unsat)));
    }
}

#[test]
fn select_z3_logic_classifies_bv_fp_and_array_fragments() {
    assert_eq!(
        select_z3_logic("(declare-const x (_ BitVec 64))"),
        Some(LOGIC_QF_BV)
    );
    assert_eq!(
        select_z3_logic("(declare-const f Float64)"),
        Some(LOGIC_QF_BVFP)
    );
    assert_eq!(
        select_z3_logic("(assert (fp.isNaN x))"),
        Some(LOGIC_QF_BVFP)
    );
    assert_eq!(select_z3_logic("(declare-const a (Array Int Int))"), None);
    assert_eq!(select_z3_logic("(assert (= (select a 0) 1))"), None);
    assert_eq!(
        select_z3_logic("(declare-const a (Array Int Float64))"),
        None
    );
}
