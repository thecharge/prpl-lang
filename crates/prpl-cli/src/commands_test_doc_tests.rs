use super::*;

const FIXTURE_VALID: &str = include_str!("../../../assets/prpl/mut_group_c/valid_fn.prpl");
const FIXTURE_TEST: &str = include_str!("../../../assets/prpl/mut_group_c/mixed_test.prpl");

fn outcome(status: ProofStatus) -> ProveOutcome {
    ProveOutcome {
        name: "p".into(),
        line: 1,
        proved: status == ProofStatus::Proved,
        status,
        obligations: 1,
        counterexample: None,
        smt2: String::new(),
        solver: prpl_backend_smt::SolverKind::Z3,
    }
}

#[test]
fn prove_evidence_level_covers_all_statuses_and_combinations() {
    let proved = outcome(ProofStatus::Proved);
    let empty = outcome(ProofStatus::Empty);
    let unreach = outcome(ProofStatus::Unreachable);
    let unknown = outcome(ProofStatus::Unknown);
    let bounded = outcome(ProofStatus::Bounded);
    let ce = outcome(ProofStatus::Counterexample);

    // Mixed proved + non-proved kills `any -> all` swaps.
    assert_eq!(
        prove_evidence_level(&[proved.clone(), ce], true, false),
        "FAILED"
    );
    assert_eq!(
        prove_evidence_level(&[proved.clone(), empty], true, false),
        "FAILED"
    );
    assert_eq!(
        prove_evidence_level(&[proved.clone(), unreach], true, false),
        "FAILED"
    );
    assert_eq!(
        prove_evidence_level(&[proved.clone(), unknown], true, false),
        "UNKNOWN"
    );
    assert_eq!(
        prove_evidence_level(&[proved.clone(), bounded.clone()], true, false),
        "BOUNDED"
    );
    assert_eq!(
        prove_evidence_level(&[proved.clone(), bounded], false, false),
        "FAILED"
    );

    // Final branch: `!failed && !outcomes.is_empty()`.
    assert_eq!(
        prove_evidence_level(std::slice::from_ref(&proved), false, false),
        "PROVED"
    );
    assert_eq!(prove_evidence_level(&[proved], false, true), "FAILED");
    assert_eq!(prove_evidence_level(&[], false, false), "FAILED");
}

#[test]
fn resolve_mutation_test_target_dir_direct_preferred_and_fallback() {
    let dir = tempfile::tempdir().expect("tempdir");

    // Empty dir -> Err(3).
    assert_eq!(resolve_mutation_test_target(dir.path(), dir.path()), Err(3));

    // Dir with only source (no *_test.prpl) falls back to checks.
    let alpha = dir.path().join("alpha.prpl");
    std::fs::write(&alpha, FIXTURE_VALID).expect("write alpha");
    let (dir_target, dir_filter) =
        resolve_mutation_test_target(dir.path(), dir.path()).expect("dir check fallback");
    assert_eq!(dir_target, alpha);
    assert!(dir_filter.is_none());

    // Direct test file returns itself with no filter.
    let alpha_test = dir.path().join("alpha_test.prpl");
    std::fs::write(&alpha_test, FIXTURE_TEST).expect("write alpha_test");
    let (direct_target, direct_filter) =
        resolve_mutation_test_target(&alpha_test, dir.path()).expect("direct test");
    assert_eq!(direct_target, alpha_test);
    assert!(direct_filter.is_none());

    // Source file prefers matching `<stem>_test.prpl` even when another test sorts earlier.
    let aaa_test = dir.path().join("aaa_test.prpl");
    std::fs::write(&aaa_test, FIXTURE_TEST).expect("write aaa_test");
    let (pref_target, pref_filter) =
        resolve_mutation_test_target(&alpha, dir.path()).expect("preferred test");
    assert_eq!(pref_target, alpha_test);
    assert_eq!(pref_filter.as_deref(), Some("alpha.prpl"));

    // Source file without `<stem>_test.prpl` falls back to first test in directory.
    let beta = dir.path().join("beta.prpl");
    std::fs::write(&beta, FIXTURE_VALID).expect("write beta");
    let (fb_target, fb_filter) =
        resolve_mutation_test_target(&beta, dir.path()).expect("fallback test");
    assert_eq!(fb_target, aaa_test);
    assert_eq!(fb_filter.as_deref(), Some("beta.prpl"));
}
