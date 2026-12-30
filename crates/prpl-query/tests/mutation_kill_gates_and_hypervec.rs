#![forbid(unsafe_code)]
//! Targeted mutation-killing tests for `repo_index/gates.rs`, `hypervec_analysis.rs`,
//! and `unified_analyzer/coverage_specs.rs` spec keyword matching.

use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DEP, EDGE_IDX_FILE, EDGE_IDX_FN, EDGE_IDX_FN_CALL, EDGE_IDX_FORMAL,
    EDGE_IDX_SECURITY, EDGE_IDX_STRIDE, EDGE_RUN_FUZZ_TRACE, HYPERVEC_DIM, VEC_KIND_FN_STRUCT,
};
use prpl_query::hypervec_analysis::{
    compute_cut_impact_sqlite_ref, compute_cut_impact_with_csr, propagate_risk_sqlite_ref,
    rank_fuzz_targets,
};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::repo_index::{collect_heuristic_fn_advisories, run_quality_gates};
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_query::unified_analyzer::{AnalysisConfig, AnalysisDomain, analyze_workspace_with_config};
use prpl_query::vector_embed::NodeVectorRecord;
use prpl_test_support::{TempWorkspace, minimal_workspace_manifest};
use std::collections::BTreeSet;

fn setup_gate_ws(tag: &str) -> (TempWorkspace, SqliteHyperGraph) {
    let ws = TempWorkspace::new(tag);
    let root = ws.path();
    std::fs::create_dir_all(root.join("crates")).unwrap();
    let ws_toml = format!(
        "{}\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&[])
    );
    std::fs::write(root.join("Cargo.toml"), ws_toml).unwrap();
    let store = SqliteHyperGraph::open(&root.join("g.sqlite")).unwrap();
    store
        .record_edge(
            &[EDGE_IDX_STRIDE, "file:security/stride.toml", "stride:S1"],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_FORMAL, "file:formal/a.smt2", "proof:smt2"], 1, 0)
        .unwrap();
    (ws, store)
}

fn record_over_cc_fn(store: &SqliteHyperGraph, rel: &str) {
    store
        .record_edge(
            &[
                EDGE_IDX_FN,
                &format!("file:{rel}"),
                &format!("fn:{rel}::f"),
                "cc_bucket:over_15",
                "fnlen_bucket:ok",
                "nesting_bucket:ok",
            ],
            20,
            10,
        )
        .unwrap();
}

fn vec_rec(key: &str, qvec: [i8; HYPERVEC_DIM], hash: &str) -> NodeVectorRecord {
    NodeVectorRecord {
        node_key: key.to_owned(),
        vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
        qvec,
        body_t2_hash: hash.to_owned(),
    }
}

#[test]
fn gates_path_filters_skip_vendor_test_example_editors_and_keep_production_decoys() {
    let (ws, store) = setup_gate_ws("gates_paths");
    std::fs::write(ws.path().join("VERSION"), "  \n").unwrap();

    let skipped = [
        "site/app.js",
        "web/pkg/gen.js",
        "web/vendor/lib.js",
        "tests/t.rs",
        "pkg/tests/t.rs",
        "pkg/test_helper.rs",
        "src/foo_test.rs",
        "src/foo_tests.rs",
        "examples/e.rs",
        "benchmarks/b.rs",
        "scripts/s.py",
        "tooling/t.py",
        "editors/ext.ts",
    ];
    let prod = [
        "src/site/app.rs",
        "src/web/pkg/gen.rs",
        "src/web/vendor/lib.rs",
        "src/examples/e.rs",
        "src/benchmarks/b.rs",
        "src/scripts/s.rs",
        "src/tooling/t.rs",
        "src/editors/ext.rs",
        "_test.rs/real.rs",
        "_tests.rs/real.rs",
    ];
    for rel in skipped.iter().chain(prod.iter()) {
        record_over_cc_fn(&store, rel);
    }
    for rel in [
        "src/sec_scan.prpl",
        "crates/prpl-query/src/repo_index/a.rs",
        "tests/sec.rs",
        "src/real.rs",
    ] {
        store
            .record_edge(
                &[
                    EDGE_IDX_SECURITY,
                    &format!("file:{rel}"),
                    "rule:hardcoded_x",
                    "line:1",
                ],
                1,
                0,
            )
            .unwrap();
    }

    let rep = run_quality_gates(&store, ws.path(), "comp1").unwrap();
    let adv = collect_heuristic_fn_advisories(&store, ws.path()).unwrap();
    assert!(
        rep.violations
            .iter()
            .any(|v| v.rule == "version_drift" && v.subject == "VERSION")
    );
    for rel in skipped {
        assert!(!adv.iter().any(|v| v.subject == format!("fn:{rel}::f")));
    }
    for rel in prod {
        assert!(adv.iter().any(|v| v.subject == format!("fn:{rel}::f")));
    }
    assert!(
        rep.violations
            .iter()
            .any(|v| v.rule == "secret" && v.subject == "file:src/real.rs")
    );
    assert!(
        !rep.violations
            .iter()
            .any(|v| v.subject.contains("sec_scan.prpl"))
    );
    assert!(
        !rep.violations
            .iter()
            .any(|v| v.subject.contains("repo_index/"))
    );
}

#[test]
fn hypervec_rank_fuzz_targets_and_cut_impact_tiebreaks_and_limits() {
    let ws = TempWorkspace::new("hv_r4");
    let mut store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();

    store
        .record_edge(&[EDGE_IDX_SECURITY, "fn:a", "rule:s", "line:1"], 1, 0)
        .unwrap();
    store
        .record_edge(&[EDGE_RUN_FUZZ_TRACE, "fn:c", "status:crash"], 1, 0)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "fn:a", "fn:b"], 1, 0)
        .unwrap();

    let mut va = [0i8; HYPERVEC_DIM];
    let mut vb = [0i8; HYPERVEC_DIM];
    let mut vc = [0i8; HYPERVEC_DIM];
    va[0] = 100;
    vb[1] = 100;
    vc[2] = 100;
    store
        .flush_vectors(&[
            vec_rec("fn:a", va, "ha"),
            vec_rec("fn:b", vb, "hb"),
            vec_rec("fn:c", vc, "hc"),
        ])
        .unwrap();

    let ranked = rank_fuzz_targets(&store, 0.5, 2, 10).unwrap();
    assert_eq!(ranked.len(), 3);
    assert_eq!(ranked[0].node_key, "fn:a");
    assert!(!ranked[0].observed && ranked[0].diffused_risk > 0.0);
    assert_eq!(ranked[2].node_key, "fn:c");
    assert!(ranked[2].observed);

    let top1 = rank_fuzz_targets(&store, 0.5, 2, 1).unwrap();
    assert_eq!(top1.len(), 1);
    assert_eq!(top1[0].node_key, "fn:a");

    let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    let r_csr = compute_cut_impact_with_csr(&csr, "fn:a").unwrap();
    let r_sql = compute_cut_impact_sqlite_ref(&store, "fn:a").unwrap();
    assert_eq!(r_csr, r_sql);
    assert!(r_csr.baseline_reach > 0);
    assert_eq!(r_csr.post_cut_reach, 0);
}

#[test]
fn spec_traceability_handles_empty_specs_stopwords_and_partial_impl_or_test_links() {
    let ws = TempWorkspace::new("spec_r4");
    let store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();

    std::fs::create_dir_all(ws.path().join("openspec/specs")).unwrap();
    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::SpecTraceability]),
        min_spec_coverage_pct_x10: 500,
        ..AnalysisConfig::default()
    };
    let empty_rep = analyze_workspace_with_config(&store, ws.path(), cfg.clone()).unwrap();
    assert_eq!(empty_rep.spec_traceability.total_requirements, 0);
    assert!(
        !empty_rep
            .findings
            .iter()
            .any(|f| f.rule == "spec_coverage_below_threshold")
    );

    std::fs::create_dir_all(ws.path().join("openspec/specs/multi")).unwrap();
    std::fs::write(
        ws.path().join("openspec/specs/multi/spec.md"),
        "### Requirement: Cobalt Prism\n### Requirement: Quartz Anvil\n### Requirement: and the xy\n### Requirement: Second Unlinked\n",
    )
    .unwrap();
    for (file, fn_k) in [
        (
            "file:src/cobalt_prism.rs",
            "fn:src/cobalt_prism.rs::cobalt_prism",
        ),
        (
            "file:tests/test_cobalt_prism.rs",
            "fn:tests/test_cobalt_prism.rs::test_cobalt_prism",
        ),
        (
            "file:src/quartz_anvil.rs",
            "fn:src/quartz_anvil.rs::quartz_anvil",
        ),
    ] {
        store.record_edge(&[EDGE_IDX_FN, file, fn_k], 1, 5).unwrap();
    }

    let cap_cfg = AnalysisConfig {
        min_spec_coverage_pct_x10: 0,
        max_findings_per_detector: 1,
        ..cfg
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cap_cfg).unwrap();
    assert_eq!(rep.spec_traceability.total_requirements, 4);
    assert_eq!(rep.spec_traceability.unlinked_requirements, 2);
    assert_eq!(
        rep.findings
            .iter()
            .filter(|f| f.rule == "spec_requirement_unlinked")
            .count(),
        1
    );
    assert!(
        !rep.findings
            .iter()
            .any(|f| f.rule == "spec_coverage_below_threshold")
    );
    assert!(
        rep.findings
            .iter()
            .any(|f| f.rule == "spec_traceability_summary"
                && f.detail.contains("2/4 requirements linked"))
    );
}

#[test]
fn sqlite_ref_paths_cover_affected_and_risk_propagation() {
    let (_ws, store) = setup_gate_ws("ref_paths");
    let edges: &[&[&str]] = &[
        &[
            EDGE_IDX_FILE,
            "file:crates/a/src/lib.rs",
            "lang:rust",
            "crate:a",
        ],
        &[
            EDGE_IDX_FILE,
            "file:crates/b/src/lib.rs",
            "lang:rust",
            "crate:b",
        ],
        &[EDGE_IDX_DEP, "crate:b", "crate:a"],
        &[EDGE_RUN_FUZZ_TRACE, "fn:crash_ref", "status:crash"],
        &[EDGE_RUN_FUZZ_TRACE, "fn:ok_ref", "status:ok"],
        &[EDGE_IDX_C11_SINK, "file:rt/c.c", "sink:malloc", "line:1"],
        &[
            EDGE_IDX_SECURITY,
            "file:src/s.rs",
            "rule:hardcoded_k",
            "line:1",
        ],
        &[EDGE_IDX_SECURITY, "fn:solo_sec"],
    ];
    for e in edges {
        store.record_edge(e, 1, 0).unwrap();
    }

    let aff1 = store
        .query_affected_sqlite_ref(&["crates/a/src/lib.rs".to_owned()])
        .unwrap();
    let aff2 = store
        .query_affected_sqlite_ref(&["file:crates/a/src/lib.rs".to_owned()])
        .unwrap();
    assert!(aff1.iter().any(|u| u == "crate:b"));
    assert_eq!(aff1, aff2);

    assert!(propagate_risk_sqlite_ref(&store, -0.5, 1, 5).is_err());
    let risks = propagate_risk_sqlite_ref(&store, 0.5, 2, 20).unwrap();
    assert!(
        risks
            .iter()
            .any(|r| r.node_key == "fn:solo_sec" && r.initial_risk > 0.9)
    );
    assert!(
        risks
            .iter()
            .any(|r| r.node_key == "fn:crash_ref" && r.observed && r.initial_risk > 0.9)
    );
    assert!(
        risks
            .iter()
            .any(|r| r.node_key == "fn:ok_ref" && r.observed && r.initial_risk < 0.01)
    );
}

#[test]
fn fail_closed_triage_combines_fuzz_crashes_advisories_and_non_trivial_clones() {
    let (ws, mut store) = setup_gate_ws("ref_triage");
    store
        .record_edge(
            &[
                EDGE_RUN_FUZZ_TRACE,
                "fn:crash_t",
                "status:crash",
                "branch:main",
            ],
            1,
            0,
        )
        .unwrap();
    record_over_cc_fn(&store, "src/big.rs");
    for (name, cc, lines) in [
        ("small1", 2, 7),
        ("oneline1", 2, 1),
        ("wrapper1", 1, 14),
        ("wrapper2", 1, 14),
        ("large1", 2, 8),
        ("large2", 2, 8),
    ] {
        store
            .record_edge(
                &[
                    EDGE_IDX_FN,
                    "file:src/c.rs",
                    &format!("fn:src/c.rs::{name}"),
                    "cc_bucket:ok",
                    "fnlen_bucket:ok",
                    "nesting_bucket:ok",
                ],
                cc,
                lines,
            )
            .unwrap();
    }
    let mut v1 = [0i8; HYPERVEC_DIM];
    let mut v2 = [0i8; HYPERVEC_DIM];
    v1[0] = 100;
    v2[0] = 100;
    v2[1] = 2;
    store
        .flush_vectors(&[
            vec_rec("fn:src/c.rs::small1", v1, "hs1"),
            vec_rec("fn:src/c.rs::oneline1", v1, "ho1"),
            vec_rec("fn:src/c.rs::wrapper1", v1, "hw1"),
            vec_rec("fn:src/c.rs::wrapper2", v1, "hw2"),
            vec_rec("fn:src/c.rs::large1", v1, "hl1"),
            vec_rec("fn:src/c.rs::large2", v2, "hl2"),
        ])
        .unwrap();

    let triage = store
        .query_fail_closed_triage(ws.path(), "comp1", 10)
        .unwrap();
    assert!(
        triage
            .iter()
            .any(|e| e.source == "exact_gate" && e.rule == "fuzz_crash")
    );
    assert!(
        triage
            .iter()
            .any(|e| e.source == "vector_triage" && e.rule == "max_cc")
    );
    assert!(triage.iter().any(|e| {
        e.rule == "clone_candidate" && e.subject.contains("large1") && e.subject.contains("large2")
    }));
    for excluded in ["small1", "oneline1", "wrapper1", "wrapper2"] {
        assert!(
            !triage
                .iter()
                .any(|e| e.rule == "clone_candidate" && e.subject.contains(excluded)),
            "trivial helper {excluded} leaked into triage: {triage:?}"
        );
    }
}

#[test]
fn perf_strategy_caps_complexity_fanout_and_type2_clusters() {
    let ws = TempWorkspace::new("ua_perf_caps");
    let mut store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();

    store
        .record_edge(&[EDGE_IDX_FN, "file:src/x.rs", "fn:src/x.rs::cc20"], 20, 10)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_FN, "file:src/x.rs", "fn:src/x.rs::cc25"], 25, 10)
        .unwrap();
    for (hub, n) in [("fn:src/x.rs::h1", 3), ("fn:src/x.rs::h2", 4)] {
        for i in 0..n {
            store
                .record_edge(
                    &[EDGE_IDX_FN_CALL, "file:src/x.rs", hub, &format!("fn:c{i}")],
                    1,
                    0,
                )
                .unwrap();
        }
    }
    let mut v = [0i8; HYPERVEC_DIM];
    v[1] = 100;
    store
        .flush_vectors(&[
            vec_rec("fn:src/x.rs::a1", v, "cluster_a_hash!!"),
            vec_rec("fn:src/x.rs::a2", v, "cluster_a_hash!!"),
            vec_rec("fn:src/x.rs::b1", v, "cluster_b_hash!!"),
            vec_rec("fn:src/x.rs::b2", v, "cluster_b_hash!!"),
            vec_rec("fn:src/x.rs::b3", v, "cluster_b_hash!!"),
        ])
        .unwrap();

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::Performance]),
        high_fan_out_threshold: 3,
        max_findings_per_detector: 1,
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg).unwrap();

    let cc: Vec<_> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "high_complexity_opt_candidate")
        .collect();
    assert_eq!(cc.len(), 1);
    assert_eq!(cc[0].subject, "fn:src/x.rs::cc25");

    let fan: Vec<_> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "high_fanout_opt_candidate")
        .collect();
    assert_eq!(fan.len(), 1);
    assert_eq!(fan[0].subject, "fn:src/x.rs::h2");

    let t2: Vec<_> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "hypervec_type2_exact_clone")
        .collect();
    assert_eq!(t2.len(), 1);
    assert!(t2[0].detail.contains("3 alpha-normalized"));
}

#[test]
fn triage_filters_trivial_wrappers_before_topk_clone_scoring() {
    let (ws, mut store) = setup_gate_ws("triage_trivial_filter");
    let mut v_triv = [0i8; HYPERVEC_DIM];
    v_triv[0] = 100;
    let mut v_real_a = [0i8; HYPERVEC_DIM];
    v_real_a[2] = 100;
    let mut v_real_b = [0i8; HYPERVEC_DIM];
    v_real_b[2] = 100;
    v_real_b[3] = 5;

    let mut vecs = Vec::new();
    for i in 0..20 {
        let key = format!("fn:crates/prpl-diag/src/m.rs::diag_{i}");
        let lines = if i % 2 == 0 { 1 } else { 14 };
        store
            .record_edge(
                &[
                    EDGE_IDX_FN,
                    "file:crates/prpl-diag/src/m.rs",
                    &key,
                    "cc_bucket:ok",
                    "fnlen_bucket:ok",
                    "nesting_bucket:ok",
                ],
                1,
                lines,
            )
            .unwrap();
        vecs.push(vec_rec(&key, v_triv, &format!("h_diag_{i}")));
    }
    for (name, vec, hash) in [
        ("real_a", v_real_a, "h_real_a"),
        ("real_b", v_real_b, "h_real_b"),
    ] {
        let key = format!("fn:crates/real/src/lib.rs::{name}");
        store
            .record_edge(
                &[
                    EDGE_IDX_FN,
                    "file:crates/real/src/lib.rs",
                    &key,
                    "cc_bucket:ok",
                    "fnlen_bucket:ok",
                    "nesting_bucket:ok",
                ],
                3,
                12,
            )
            .unwrap();
        vecs.push(vec_rec(&key, vec, hash));
    }
    store.flush_vectors(&vecs).unwrap();

    let triage = store
        .query_fail_closed_triage(ws.path(), "comp1", 10)
        .unwrap();
    let clones: Vec<_> = triage
        .iter()
        .filter(|e| e.rule == "clone_candidate")
        .collect();
    assert_eq!(clones.len(), 1, "expected only real clone: {clones:?}");
    assert!(
        clones[0].subject.contains("real_a") && clones[0].subject.contains("real_b"),
        "unexpected clone subject: {:?}",
        clones[0]
    );
}
