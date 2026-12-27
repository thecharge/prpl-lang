//! Exercise contract verdicts through the public program verifier.

use prpl_backend_smt::{ProofStatus, prove_program};
use prpl_syntax::parse;

#[test]
fn contract_status_matches_the_reported_verdict() {
    for (post, expected, proved) in [
        ("result < x", ProofStatus::Counterexample, false),
        ("result > x", ProofStatus::Proved, true),
    ] {
        let source = format!(
            "@verify(x >= 0 && x <= 1000, {post})\nfn inc(x: int): int {{ return x + 1 }}\n"
        );
        let parsed = parse(&source, "contract.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let outcomes = prove_program(&parsed.program);
        assert_eq!(outcomes.len(), 1);
        let result = &outcomes[0];
        assert_eq!(result.name, "@verify inc #1");
        assert_eq!(result.status, expected);
        assert_eq!(result.proved, proved);
        assert_eq!(result.counterexample.is_some(), !proved);
    }
}

#[test]
fn either_operand_can_make_a_contract_comparison_unsafe() {
    // At i64::MAX, x + 1 overflows even though the other side is well defined.
    for (post, expected) in [
        ("x + 1 > result", ProofStatus::Unknown),
        ("result < x + 1", ProofStatus::Unknown),
        ("result == x", ProofStatus::Proved),
    ] {
        let source = format!("@verify(x >= 0, {post})\nfn same(x: int): int {{ return x }}\n");
        let parsed = parse(&source, "comparison.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let outcomes = prove_program(&parsed.program);
        assert_eq!(outcomes.len(), 1);
        let result = &outcomes[0];
        assert_eq!(result.status, expected, "{post}");
        assert_eq!(result.proved, expected == ProofStatus::Proved, "{post}");
    }
}
