//! Integration test proving `prpl mutate` uses single-build PIR schemata (`builds == 1`),
//! records `run:mutant` edges in the hypergraph, and reports `0%` on zero mutants (`3.4`).

use prpl_test::{MutationReport, TestRunConfig, run_mutation_suite};

#[test]
fn prpl_mutate_uses_single_build_schemata_and_hypergraph_tracking() {
    let src = r"
fn add_positive(a: int, b: int): int {
    if a > 10 {
        return a + b
    }
    return b
}

test `add_positive handles above, at, and below threshold` {
    assert(add_positive(12, 3) == 15, `above`)
    assert(add_positive(11, 3) == 14, `just_above`)
    assert(add_positive(10, 4) == 4, `at_threshold`)
    assert(add_positive(5, 4) == 4, `below`)
}
";
    let cfg = TestRunConfig::default();
    let report = run_mutation_suite("demo.prpl", src, &cfg);
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    assert_eq!(report.builds, 1, "must build schemata once");
    let plan = report.schemata_plan.as_ref().expect("schemata plan");
    assert!(
        !plan.mutants.is_empty(),
        "PIR schemata plan must register mutable operators"
    );
    assert_eq!(
        report.hypergraph_edges,
        report.mutants.len(),
        "every evaluated mutant must record a run:mutant hypergraph edge"
    );
    assert!(report.kill_score_pct() >= 80);

    // Zero eligible mutants must report 0%, never 100%.
    let empty = MutationReport::default();
    assert_eq!(empty.kill_score_pct(), 0);
}
