#![forbid(unsafe_code)]
//! Targeted mutation-killing tests for `hypervec_analysis.rs` and `repo_index/walker.rs`.

use prpl_constants::graph::{
    EDGE_IDX_DEP, EDGE_IDX_SECURITY, EDGE_RUN_FUZZ_TRACE, HYPERVEC_DIM, VEC_KIND_FN_STRUCT,
};
use prpl_query::evidence::{EvidenceLevel, EvidenceReceipt, merkle_root};
use prpl_query::graph::HyperGraph;
use prpl_query::hypervec_analysis::{
    compute_cut_impact_sqlite_ref, compute_cut_impact_with_csr, propagate_risk, rank_fuzz_targets,
};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::pipeline::index_prpl_source;
use prpl_query::repo_index::{IndexOptions, index_repo_with_options};
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_query::vector_embed::NodeVectorRecord;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_hw_{tag}_{}", prpl_query::uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn propagate_risk_handles_alpha_boundary_and_fuzz_trace_crash_vs_ok() {
    let tmp = TempDir::new("prop");
    let mut store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();

    // Invalid alpha fails closed; alpha = 1.0 boundary succeeds (kills 0.0..=1.0 -> 0.0..1.0).
    for bad in [f32::NAN, -0.01, 1.01] {
        let err = propagate_risk(&store, bad, 2, 10).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput, "bad={bad}");
    }

    store
        .record_edge(&[EDGE_RUN_FUZZ_TRACE, "fn:crash_fn", "status:crash"], 1, 10)
        .unwrap();
    store
        .record_edge(&[EDGE_RUN_FUZZ_TRACE, "fn:ok_fn", "status:ok"], 1, 10)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_SECURITY, "fn:sec_fn", "rule:s"], 1, 10)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "fn:sec_fn", "fn:neighbor_fn"], 1, 10)
        .unwrap();

    let risks = propagate_risk(&store, 1.0, 2, 10).unwrap();
    let by_key = |k: &str| risks.iter().find(|r| r.node_key == k).expect(k);

    let crash = by_key("fn:crash_fn");
    assert!(crash.observed);
    assert!((crash.initial_risk - 1.0).abs() < 1e-4);

    let ok = by_key("fn:ok_fn");
    assert!(ok.observed);
    assert!(ok.initial_risk.abs() < 1e-4);

    let sec = by_key("fn:sec_fn");
    assert!(!sec.observed);
    assert!((sec.initial_risk - 1.0).abs() < 1e-4);

    // Rank fuzz targets with vectors for observed vs unobserved functions.
    let mut v1 = [0i8; HYPERVEC_DIM];
    let mut v2 = [0i8; HYPERVEC_DIM];
    v1[0] = 100;
    v2[1] = 100;
    store
        .flush_vectors(&[
            NodeVectorRecord {
                node_key: "fn:crash_fn".to_owned(),
                vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
                qvec: v1,
                body_t2_hash: "hc".to_owned(),
            },
            NodeVectorRecord {
                node_key: "fn:sec_fn".to_owned(),
                vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
                qvec: v2,
                body_t2_hash: "hs".to_owned(),
            },
        ])
        .unwrap();

    let ranked = rank_fuzz_targets(&store, 0.5, 2, 10).unwrap();
    assert_eq!(ranked.len(), 2);
    // Unobserved risky function must rank before observed function.
    assert_eq!(ranked[0].node_key, "fn:sec_fn");
    assert!(!ranked[0].observed);
    assert_eq!(ranked[1].node_key, "fn:crash_fn");
    assert!(ranked[1].observed);
    assert!(ranked[0].score > ranked[1].score);
}

#[test]
fn cut_impact_suggests_crate_prefix_on_missing_node_in_both_csr_and_sqlite() {
    let tmp = TempDir::new("cut");
    let store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:alpha", "crate:beta"], 1, 10)
        .unwrap();
    let csr = PackedCsrGraph::from_sqlite(&store).unwrap();

    // Missing `alpha` suggests `crate:alpha` in both CSR and SQLite reference paths.
    let csr_err = compute_cut_impact_with_csr(&csr, "alpha").unwrap_err();
    assert_eq!(csr_err.kind(), std::io::ErrorKind::NotFound);
    assert!(csr_err.to_string().contains("did you mean 'crate:alpha'?"));

    let sql_err = compute_cut_impact_sqlite_ref(&store, "alpha").unwrap_err();
    assert_eq!(sql_err.kind(), std::io::ErrorKind::NotFound);
    assert!(sql_err.to_string().contains("did you mean 'crate:alpha'?"));

    // Missing `crate:missing` and `x_crate:` do NOT suggest `did you mean`.
    for bad in ["crate:missing", "x_crate:"] {
        let e1 = compute_cut_impact_with_csr(&csr, bad).unwrap_err();
        assert!(!e1.to_string().contains("did you mean"), "csr bad={bad}");
        let e2 = compute_cut_impact_sqlite_ref(&store, bad).unwrap_err();
        assert!(!e2.to_string().contains("did you mean"), "sql bad={bad}");
    }
}

#[test]
fn walker_supports_single_file_includes_and_prefix_or_filename_excludes() {
    let tmp = TempDir::new("walker");
    let root = tmp.path();
    std::fs::create_dir_all(root.join("src/keep")).unwrap();
    std::fs::create_dir_all(root.join("src/skip_dir")).unwrap();
    std::fs::write(root.join("src/only.rs"), "pub fn only() -> i32 { 1 }\n").unwrap();
    std::fs::write(
        root.join("src/skip_file.rs"),
        "pub fn skip() -> i32 { 2 }\n",
    )
    .unwrap();
    std::fs::write(root.join("src/keep/a.rs"), "pub fn a() -> i32 { 3 }\n").unwrap();
    std::fs::write(root.join("src/skip_dir/b.rs"), "pub fn b() -> i32 { 4 }\n").unwrap();
    std::fs::write(root.join("top.rs"), "pub fn top() -> i32 { 5 }\n").unwrap();
    std::fs::write(root.join("ignored.txt"), "not source\n").unwrap();

    // 1. Explicit single-file include + excluded single-file include.
    let mut store = SqliteHyperGraph::open(&root.join("g1.sqlite")).unwrap();
    let opts = IndexOptions {
        include_dirs: vec!["src/only.rs".to_owned(), "src/skip_file.rs".to_owned()],
        exclude_dirs: vec![String::new(), "src/skip_file.rs".to_owned()],
        ..IndexOptions::default()
    };
    let stats = index_repo_with_options(&mut store, root, &opts).unwrap();
    assert_eq!(stats.scanned, 1);

    // 2. Default root walk with directory prefix exclude and root filename exclude.
    let mut store2 = SqliteHyperGraph::open(&root.join("g2.sqlite")).unwrap();
    let opts2 = IndexOptions {
        include_dirs: Vec::new(),
        exclude_dirs: vec![
            "src/skip_dir".to_owned(),
            "skip_file.rs".to_owned(),
            "top.rs".to_owned(),
        ],
        ..IndexOptions::default()
    };
    let stats2 = index_repo_with_options(&mut store2, root, &opts2).unwrap();
    // Only src/only.rs and src/keep/a.rs should be indexed.
    assert_eq!(stats2.scanned, 2);
}

#[test]
fn evidence_receipt_and_merkle_root_match_domain_separated_sha256() {
    let hex = |bytes: &[u8]| -> String {
        bytes.iter().fold(String::with_capacity(64), |mut s, b| {
            use std::fmt::Write as _;
            let _ = write!(s, "{b:02x}");
            s
        })
    };

    // Empty Merkle root uses domain tag `prpl-merkle-empty-v1`.
    assert_eq!(
        merkle_root(&[]),
        hex(&Sha256::digest(b"prpl-merkle-empty-v1"))
    );

    // Single leaf uses domain tag `leaf:`.
    let leaf_a = Sha256::digest(b"leaf:a");
    let leaf_b = Sha256::digest(b"leaf:b");
    assert_eq!(merkle_root(&["a".to_owned()]), hex(&leaf_a));

    // Two leaves use domain tag `node:`.
    let mut node_h = Sha256::new();
    node_h.update(b"node:");
    node_h.update(leaf_a);
    node_h.update(leaf_b);
    assert_eq!(
        merkle_root(&["b".to_owned(), "a".to_owned()]),
        hex(&node_h.finalize())
    );

    // Length-prefix framing prevents concatenation collisions ("ab"+"c" != "a"+"bc") and uses `receipt:v2:`.
    let mk = |input: &str, verifier: &str| EvidenceReceipt {
        kind: "gate".to_owned(),
        evidence: EvidenceLevel::Proved,
        input_digest: input.to_owned(),
        verifier_digest: verifier.to_owned(),
        policy_digest: "p".to_owned(),
        compiler_digest: "c".to_owned(),
        target_triple: "t".to_owned(),
        toolchain_digest: "tc".to_owned(),
        env_digest: "e".to_owned(),
    };
    let r1 = mk("ab", "c");
    let r2 = mk("a", "bc");
    assert_ne!(r1.canonical_digest(), r2.canonical_digest());

    let mut expected = Sha256::new();
    expected.update(b"receipt:v2:");
    for part in ["gate", "proved", "ab", "c", "p", "c", "t", "tc", "e"] {
        expected.update((part.len() as u64).to_le_bytes());
        expected.update(part.as_bytes());
    }
    assert_eq!(r1.canonical_digest(), hex(&expected.finalize()));
}

#[test]
fn pipeline_emits_pure_and_impure_fn_summaries_with_readonly_bits() {
    let tmp = TempDir::new("pipe_sum");
    let root = tmp.path();
    let src = "\
@pure
fn pure_ok(a: int, b: int): int { return a + b }
@pure
fn pure_mut(mut a: int, b: int): int { return a + b }
@hot
fn impure_fn(a: int): int { return a }
";
    let mut graph = HyperGraph::new();
    let _ = index_prpl_source(&mut graph, "sample.prpl", src);
    let mut store = SqliteHyperGraph::open(&root.join("g.sqlite")).unwrap();
    store.flush_graph(&graph).unwrap();
    let summaries = store.query_callee_summaries().unwrap();

    let p_ok = &summaries["pure_ok"];
    assert!(p_ok.is_pure);
    assert_eq!(p_ok.readonly_params, vec![true, true]);

    let p_mut = &summaries["pure_mut"];
    assert!(!p_mut.is_pure);
    assert_eq!(p_mut.readonly_params, vec![false, false]);

    let imp = &summaries["impure_fn"];
    assert!(!imp.is_pure);
    assert_eq!(imp.readonly_params, vec![false]);
}
