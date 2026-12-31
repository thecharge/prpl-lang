//! Integration tests for Gate #9 (`gate_requirement_closure`, Task 3.11).
//!
//! Verifies `# prpl-req-contract` parsing, `@req/@inv/@polarity` indexing, `run:req_closure`,
//! untouched-path filtering, and all 4 fail-closed obligation negative controls.

#![forbid(unsafe_code)]

use prpl_query::graph::HyperGraph;
use prpl_query::repo_index::{
    GateViolation, emit_contract_edges, gate_requirement_closure, index_test_annotations,
    parse_req_contracts, record_req_closure_run,
};
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_query::uuid_v7;
use std::path::PathBuf;

struct TempDbGuard(PathBuf);

impl TempDbGuard {
    fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!("prpl_req_closure_{label}_{}.sqlite", uuid_v7())))
    }
}

impl Drop for TempDbGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

const SAMPLE_SPEC: &str = "\
# Memory Sandbox Spec

# prpl-req-contract
req: REQ-SANDBOX-01
inv: INV-LIMIT-OOM, INV-CONFINEMENT
own: crates/prpl-vm/src/sandbox.rs, crates/prpl-backend-c11/c_src/arena.c
";

fn seed_contract_and_tests(store: &mut SqliteHyperGraph, test_src: &str) {
    let mut batch = HyperGraph::new();
    emit_contract_edges(
        &mut batch,
        "file:openspec/specs/sandbox/spec.md",
        SAMPLE_SPEC,
    );
    index_test_annotations(
        &mut batch,
        "file:crates/prpl-vm/tests/sandbox.rs",
        test_src.as_bytes(),
    );
    store.flush_graph(&batch).expect("flush contract graph");
}

const FULL_POLARITY_TESTS: &str = "\
// @req REQ-SANDBOX-01 @inv INV-LIMIT-OOM @polarity positive
// @req REQ-SANDBOX-01 @inv INV-LIMIT-OOM @polarity negative
// @req REQ-SANDBOX-01 @inv INV-CONFINEMENT @polarity positive
// @req REQ-SANDBOX-01 @inv INV-CONFINEMENT @polarity negative
";

#[test]
fn gate_requirement_closure_parses_contract_and_passes_when_complete() {
    let contracts = parse_req_contracts(SAMPLE_SPEC);
    assert_eq!(contracts.len(), 1);
    assert_eq!(contracts[0].req_id, "REQ-SANDBOX-01");
    assert_eq!(contracts[0].invariants.len(), 2);
    assert_eq!(contracts[0].owners.len(), 2);

    let guard = TempDbGuard::new("pass");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    seed_contract_and_tests(&mut store, FULL_POLARITY_TESTS);
    record_req_closure_run(
        &store,
        "REQ-SANDBOX-01",
        8,
        &["adversarial", "oom", "concurrency"],
        85,
        1_000,
    )
    .expect("record closure");

    let touched = vec!["crates/prpl-vm/src/sandbox.rs".to_string()];
    let mut violations = Vec::new();
    gate_requirement_closure(&store, Some(&touched), &mut violations).expect("run gate");
    assert!(
        violations.is_empty(),
        "unexpected violations: {violations:?}"
    );
}

#[test]
fn gate_requirement_closure_all_4_negative_controls() {
    // Negative Control 1: missing negative test polarity
    let g1 = TempDbGuard::new("neg1");
    let mut s1 = SqliteHyperGraph::open(&g1.0).expect("open");
    seed_contract_and_tests(
        &mut s1,
        "// @req REQ-SANDBOX-01 @inv INV-LIMIT-OOM @polarity positive\n\
         // @req REQ-SANDBOX-01 @inv INV-CONFINEMENT @polarity positive\n\
         // @req REQ-SANDBOX-01 @inv INV-CONFINEMENT @polarity negative\n",
    );
    record_req_closure_run(
        &s1,
        "REQ-SANDBOX-01",
        8,
        &["adversarial", "oom", "concurrency"],
        90,
        1_000,
    )
    .expect("record");
    let mut v1: Vec<GateViolation> = Vec::new();
    gate_requirement_closure(&s1, None, &mut v1).expect("gate 1");
    assert!(v1.iter().any(|v| v.rule == "req_closure_missing_polarity"));

    // Negative Control 2: < 8 backends verified
    let g2 = TempDbGuard::new("neg2");
    let mut s2 = SqliteHyperGraph::open(&g2.0).expect("open");
    seed_contract_and_tests(&mut s2, FULL_POLARITY_TESTS);
    record_req_closure_run(
        &s2,
        "REQ-SANDBOX-01",
        6,
        &["adversarial", "oom", "concurrency"],
        90,
        1_000,
    )
    .expect("record");
    let mut v2 = Vec::new();
    gate_requirement_closure(&s2, None, &mut v2).expect("gate 2");
    assert!(v2.iter().any(|v| v.rule == "req_closure_backend_parity"));

    // Negative Control 3: missing adversarial/OOM/concurrency control (missing oom)
    let g3 = TempDbGuard::new("neg3");
    let mut s3 = SqliteHyperGraph::open(&g3.0).expect("open");
    seed_contract_and_tests(&mut s3, FULL_POLARITY_TESTS);
    record_req_closure_run(
        &s3,
        "REQ-SANDBOX-01",
        8,
        &["adversarial", "concurrency"],
        90,
        1_000,
    )
    .expect("record");
    let mut v3 = Vec::new();
    gate_requirement_closure(&s3, None, &mut v3).expect("gate 3");
    assert!(v3.iter().any(|v| v.rule == "req_closure_missing_controls"));

    // Negative Control 4: mutation kill score < 80%
    let g4 = TempDbGuard::new("neg4");
    let mut s4 = SqliteHyperGraph::open(&g4.0).expect("open");
    seed_contract_and_tests(&mut s4, FULL_POLARITY_TESTS);
    record_req_closure_run(
        &s4,
        "REQ-SANDBOX-01",
        8,
        &["adversarial", "oom", "concurrency"],
        72,
        1_000,
    )
    .expect("record");
    let mut v4 = Vec::new();
    gate_requirement_closure(&s4, None, &mut v4).expect("gate 4");
    assert!(v4.iter().any(|v| v.rule == "req_closure_mutation_score"));

    // Untouched path filter ignores unrelated requirements cleanly.
    let unrelated = vec!["crates/prpl-diag/src/lib.rs".to_string()];
    let mut v_untouched = Vec::new();
    gate_requirement_closure(&s4, Some(&unrelated), &mut v_untouched).expect("gate untouched");
    assert!(v_untouched.is_empty());
}
