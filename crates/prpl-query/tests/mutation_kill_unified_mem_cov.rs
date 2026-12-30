#![forbid(unsafe_code)]
//! Targeted mutation-killing tests for `unified_analyzer/{coverage_specs,memory_perf}.rs`
//! and `is_non_production_path` / `context.rs`.

use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_CALL_IN_LOOP, EDGE_IDX_DECL_RAW, EDGE_IDX_FN, EDGE_IDX_FN_ALLOC,
    EDGE_IDX_FN_CALL, EDGE_IDX_LOOP_REWIND_STATUS, EDGE_IDX_MUT_SITE, HYPERVEC_DIM,
    VEC_KIND_FN_STRUCT,
};
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_query::unified_analyzer::{
    AnalysisConfig, AnalysisDomain, Severity, analyze_workspace_with_config,
};
use prpl_query::vector_embed::NodeVectorRecord;
use prpl_test_support::TempWorkspace;
use std::collections::BTreeSet;

fn open_db(ws: &TempWorkspace) -> SqliteHyperGraph {
    SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap()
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
fn non_production_path_filters_all_prefixes_suffixes_and_vendor_segments() {
    let ws = TempWorkspace::new("ua_nonprod");
    let store = open_db(&ws);

    let non_prod = [
        "tests/a.rs",
        "examples/a.rs",
        "benchmarks/a.rs",
        "web/vendor/a.js",
        "web/pkg/a.js",
        "site/a.js",
        "pkg/vendor/a.rs",
        "src/foo_test.rs",
        "src/foo_test.prpl",
        "src/tests.rs",
        "editors/ext.ts",
    ];
    let prod = [
        "src/tests/x.rs",
        "src/examples/x.rs",
        "src/benchmarks/x.rs",
        "src/web/vendor",
        "src/web/pkg_x.rs",
        "src/site/x.rs",
        "_test.rs/prod.rs",
        "_test.prpl/prod.prpl",
        "tests.rs/prod.rs",
    ];

    for (i, rel) in non_prod.iter().enumerate() {
        store
            .record_edge(
                &[
                    EDGE_IDX_FN,
                    &format!("file:{rel}"),
                    &format!("fn:{rel}::np_{i}"),
                ],
                25,
                100,
            )
            .unwrap();
    }
    for (i, rel) in prod.iter().enumerate() {
        store
            .record_edge(
                &[
                    EDGE_IDX_FN,
                    &format!("file:{rel}"),
                    &format!("fn:{rel}::p_{i}"),
                ],
                25,
                100,
            )
            .unwrap();
    }

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::Performance]),
        max_findings_per_detector: 50,
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg).unwrap();

    for (i, rel) in non_prod.iter().enumerate() {
        let key = format!("fn:{rel}::np_{i}");
        assert!(
            !rep.findings.iter().any(|f| f.subject == key),
            "should skip {key}"
        );
    }
    for (i, rel) in prod.iter().enumerate() {
        let key = format!("fn:{rel}::p_{i}");
        assert!(
            rep.findings.iter().any(|f| f.subject == key),
            "should emit {key}"
        );
    }
}

fn seed_coverage_files(ws: &TempWorkspace) {
    let files = [
        ("crates/a/src/untested_hi.rs", "pub fn a() -> i32 { 1 }\n"),
        ("crates/a/src/untested_med.rs", "pub fn b() -> i32 { 2 }\n"),
        ("crates/a/src/covered.rs", "pub fn c() -> i32 { 3 }\n"),
        ("crates/a/src/has_test_attr.rs", "#[test]\nfn t() {}\n"),
        ("crates/a/src/has_cfg_test.rs", "#[cfg(test)]\nmod t {}\n"),
        ("crates/a/src/has_mod_tests.rs", "mod tests;\n"),
        ("crates/a/src/sub/with_sib.rs", "pub fn s() {}\n"),
        ("crates/a/src/sub/tests.rs", "#[test]\nfn t() {}\n"),
        ("crates/a/no_src_dir.rs", "pub fn n() {}\n"),
        ("src/outside_crates.rs", "pub fn o() {}\n"),
        ("src/untested.prpl", "fn p(): int { return 1 }\n"),
        ("src/inline.prpl", "test `ok` { assert(true) }\n"),
        ("src/with_sib.prpl", "fn q(): int { return 2 }\n"),
        ("src/with_sib_test.prpl", "test `q` { assert(true) }\n"),
    ];
    for (rel, content) in files {
        let p = ws.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }
    std::fs::create_dir_all(ws.path().join("openspec/specs/demo")).unwrap();
    std::fs::write(
        ws.path().join("openspec/specs/demo/spec.md"),
        "### Requirement: Quantum Widget\nMust compute quantum widget.\n### Requirement: Orphan Nebula\nMust handle orphan nebula.\n",
    )
    .unwrap();
}

fn seed_coverage_workspace(ws: &TempWorkspace, store: &SqliteHyperGraph) {
    seed_coverage_files(ws);
    for _ in 0..3 {
        store
            .record_edge(
                &[
                    EDGE_IDX_MUT_SITE,
                    "file:crates/a/src/untested_hi.rs",
                    "site:1",
                    "lang:rust",
                ],
                1,
                0,
            )
            .unwrap();
    }
    for (rel, lang) in [
        ("crates/a/src/untested_med.rs", "lang:rust"),
        ("crates/a/src/missing_on_disk.rs", "lang:rust"),
        ("crates/a/src/covered.rs", "lang:rust"),
        ("crates/a/src/has_test_attr.rs", "lang:rust"),
        ("crates/a/src/has_cfg_test.rs", "lang:rust"),
        ("crates/a/src/has_mod_tests.rs", "lang:rust"),
        ("crates/a/src/sub/with_sib.rs", "lang:rust"),
        ("crates/a/no_src_dir.rs", "lang:rust"),
        ("src/outside_crates.rs", "lang:rust"),
        ("src/untested.prpl", "lang:prpl"),
        ("src/inline.prpl", "lang:prpl"),
        ("src/with_sib.prpl", "lang:prpl"),
        ("src/ignored.c", "lang:c11"),
    ] {
        store
            .record_edge(
                &[EDGE_IDX_MUT_SITE, &format!("file:{rel}"), "site:1", lang],
                1,
                0,
            )
            .unwrap();
    }
    store
        .record_edge(
            &["idx:covers", "test:t1", "file:crates/a/src/covered.rs"],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_FN,
                "file:crates/a/src/quantum_widget.rs",
                "fn:crates/a/src/quantum_widget.rs::quantum_widget",
            ],
            1,
            5,
        )
        .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_FN,
                "file:tests/test_quantum_widget.rs",
                "fn:tests/test_quantum_widget.rs::test_quantum_widget",
            ],
            1,
            5,
        )
        .unwrap();
}

#[test]
fn coverage_specs_detects_mutant_gaps_linked_tests_and_spec_thresholds() {
    let ws = TempWorkspace::new("ua_cov");
    let store = open_db(&ws);
    seed_coverage_workspace(&ws, &store);

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([
            AnalysisDomain::QualityMutants,
            AnalysisDomain::SpecTraceability,
        ]),
        high_mut_gap_sites: 3,
        min_spec_coverage_pct_x10: 600,
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg.clone()).unwrap();

    let gaps: Vec<(&str, Severity)> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "untested_mutable_file")
        .map(|f| (f.subject.as_str(), f.severity))
        .collect();
    assert_eq!(gaps[0], ("crates/a/src/untested_hi.rs", Severity::High));
    assert!(gaps.contains(&("crates/a/src/untested_med.rs", Severity::Medium)));
    assert!(gaps.contains(&("crates/a/src/missing_on_disk.rs", Severity::Medium)));
    assert!(gaps.contains(&("src/untested.prpl", Severity::Medium)));
    assert_eq!(gaps.len(), 4, "unexpected gaps: {gaps:?}");
    assert_eq!(rep.spec_traceability.coverage_pct_x10, 500);
    assert!(
        rep.findings
            .iter()
            .any(|f| f.rule == "spec_coverage_below_threshold")
    );

    let eq_cfg = AnalysisConfig {
        min_spec_coverage_pct_x10: 500,
        max_findings_per_detector: 1,
        ..cfg
    };
    let rep_eq = analyze_workspace_with_config(&store, ws.path(), eq_cfg).unwrap();
    assert!(
        !rep_eq
            .findings
            .iter()
            .any(|f| f.rule == "spec_coverage_below_threshold")
    );
    assert_eq!(
        rep_eq
            .findings
            .iter()
            .filter(|f| f.rule == "untested_mutable_file")
            .count(),
        1
    );
}

fn seed_memory_leak_edges(store: &SqliteHyperGraph) {
    let rewinds: &[&[&str]] = &[
        &[
            EDGE_IDX_LOOP_REWIND_STATUS,
            "file:src/loop.rs",
            "fn:src/loop.rs::run1",
            "loop:src/loop.rs:10",
            "rewind_status:non_rewindable",
            "rewind_reason:escapes",
        ],
        &[
            EDGE_IDX_LOOP_REWIND_STATUS,
            "file:src/loop.rs",
            "fn:src/loop.rs::run2",
            "loop:src/loop.rs:15",
            "rewind_status:non_rewindable",
            "rewind_reason:escapes",
        ],
        &[
            EDGE_IDX_LOOP_REWIND_STATUS,
            "file:src/loop.rs",
            "fn:src/loop.rs::ok",
            "loop:src/loop.rs:20",
            "rewind_status:rewindable",
            "rewind_reason:escapes",
        ],
        &[
            EDGE_IDX_LOOP_REWIND_STATUS,
            "file:tests/loop.rs",
            "fn:tests/loop.rs::t",
            "loop:tests/loop.rs:5",
            "rewind_status:non_rewindable",
            "rewind_reason:escapes",
        ],
        &[
            EDGE_IDX_CALL_IN_LOOP,
            "file:src/loop.rs",
            "fn:src/loop.rs::run1",
            "loop:src/loop.rs:10",
            "fn:src/loop.rs::mid",
        ],
        &[
            EDGE_IDX_FN_CALL,
            "file:src/loop.rs",
            "fn:src/loop.rs::mid",
            "fn:src/loop.rs::mid",
        ],
        &[
            EDGE_IDX_FN_CALL,
            "file:src/loop.rs",
            "fn:src/loop.rs::mid",
            "fn:src/loop.rs::leaf",
        ],
        &[
            EDGE_IDX_FN_ALLOC,
            "file:src/loop.rs",
            "fn:src/loop.rs::leaf",
            "alloc:vec",
        ],
        &[
            EDGE_IDX_FN_ALLOC,
            "file:src/loop.rs",
            "loop:src/loop.rs:15",
            "alloc:box",
        ],
        &[
            EDGE_IDX_FN_ALLOC,
            "file:tests/loop.rs",
            "loop:tests/loop.rs:5",
            "alloc:box",
        ],
    ];
    for e in rewinds {
        store.record_edge(e, 1, 0).unwrap();
    }
}

fn seed_memory_hotspot_edges(store: &SqliteHyperGraph) {
    let alloc_batches = [
        ("file:src/mem.rs", "fn:src/mem.rs::hi", "h", 6usize),
        ("file:src/mem.rs", "other:skip", "o", 6),
        ("file:tests/mem.rs", "fn:tests/mem.rs::t", "t", 6),
        ("file:src/mem.rs", "fn:src/mem.rs::med", "m", 3),
        ("file:src/mem.rs", "fn:src/mem.rs::lo", "l", 2),
    ];
    for (file, owner, tag, count) in alloc_batches {
        for i in 0..count {
            store
                .record_edge(
                    &[EDGE_IDX_FN_ALLOC, file, owner, &format!("alloc:{tag}{i}")],
                    1,
                    0,
                )
                .unwrap();
        }
    }
    let c11_batches = [
        ("file:runtime/a.c", "sink:malloc", 3usize),
        ("file:runtime/d.c", "sink:printf", 3),
        ("file:runtime/b.c", "sink:malloc", 2),
        ("file:runtime/c.c", "sink:malloc", 1),
    ];
    for (file, sink, count) in c11_batches {
        for i in 0..count {
            store
                .record_edge(&[EDGE_IDX_C11_SINK, file, sink, &format!("line:{i}")], 1, 0)
                .unwrap();
        }
    }
}

#[test]
fn memory_strategy_detects_loop_leaks_alloc_and_c11_hotspots_with_caps() {
    let ws = TempWorkspace::new("ua_mem");
    let store = open_db(&ws);
    seed_memory_leak_edges(&store);
    seed_memory_hotspot_edges(&store);

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::Memory]),
        hotspot_alloc_threshold: 3,
        high_alloc_threshold: 6,
        c11_memory_sink_threshold: 2,
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg.clone()).unwrap();

    let count_rule = |r: &prpl_query::unified_analyzer::UnifiedAnalysisReport, rule: &str| {
        r.findings.iter().filter(|f| f.rule == rule).count()
    };
    assert_eq!(count_rule(&rep, "loop_transitive_alloc_leak"), 2);
    let allocs: Vec<(&str, Severity)> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "memory_alloc_hotspot")
        .map(|f| (f.subject.as_str(), f.severity))
        .collect();
    assert_eq!(
        allocs,
        vec![
            ("fn:src/mem.rs::hi", Severity::High),
            ("fn:src/mem.rs::med", Severity::Medium)
        ]
    );
    let c11s: Vec<&str> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "c11_memory_sink_hotspot")
        .map(|f| f.subject.as_str())
        .collect();
    assert_eq!(c11s, vec!["runtime/a.c", "runtime/b.c"]);

    let capped_cfg = AnalysisConfig {
        max_findings_per_detector: 1,
        ..cfg
    };
    let capped = analyze_workspace_with_config(&store, ws.path(), capped_cfg).unwrap();
    assert_eq!(count_rule(&capped, "loop_transitive_alloc_leak"), 1);
    assert_eq!(count_rule(&capped, "memory_alloc_hotspot"), 1);
    assert_eq!(count_rule(&capped, "c11_memory_sink_hotspot"), 1);
}

fn seed_perf_complexity(store: &SqliteHyperGraph) {
    let fns: &[(&str, &str, &str, u64, u64)] = &[
        (
            EDGE_IDX_FN,
            "file:src/p.rs",
            "fn:src/p.rs::at_limit",
            15,
            80,
        ),
        (
            EDGE_IDX_FN,
            "file:src/p.rs",
            "fn:src/p.rs::over_lines",
            2,
            81,
        ),
        (
            EDGE_IDX_DECL_RAW,
            "file_ast:src/p.prpl",
            "decl_raw:file_ast:src/p.prpl::at_lim",
            15,
            80,
        ),
        (
            EDGE_IDX_DECL_RAW,
            "file_ast:src/p.prpl",
            "decl_raw:file_ast:src/p.prpl::big_cc",
            16,
            10,
        ),
        (
            EDGE_IDX_DECL_RAW,
            "file_ast:src/p.prpl",
            "decl_raw:file_ast:src/p.prpl::big_ln",
            2,
            81,
        ),
        (
            EDGE_IDX_DECL_RAW,
            "file_ast:tests/p.prpl",
            "decl_raw:file_ast:tests/p.prpl::skip",
            30,
            200,
        ),
        (EDGE_IDX_FN, "file:src/c.rs", "fn:src/c.rs::short_fn", 1, 9),
        (EDGE_IDX_FN, "file:src/c.rs", "fn:src/c.rs::exact_fn", 1, 10),
    ];
    for &(kind, file, key, cc, lines) in fns {
        store.record_edge(&[kind, file, key], cc, lines).unwrap();
    }
    for (file, hub, n) in [
        ("file:src/fan.rs", "fn:src/fan.rs::hub", 3usize),
        ("file:src/fan.rs", "fn:src/fan.rs::small", 2),
        ("file:tests/fan.rs", "fn:tests/fan.rs::t_hub", 4),
    ] {
        for i in 1..=n {
            store
                .record_edge(&[EDGE_IDX_FN_CALL, file, hub, &format!("fn:c{i}")], 1, 0)
                .unwrap();
        }
    }
}

fn seed_perf_complexity_and_clones(store: &mut SqliteHyperGraph) {
    seed_perf_complexity(store);
    let mut va = [0i8; HYPERVEC_DIM];
    let mut vb = [0i8; HYPERVEC_DIM];
    let mut v_other = [0i8; HYPERVEC_DIM];
    let mut v_dim55 = [0i8; HYPERVEC_DIM];
    va[5] = 100;
    va[6] = 10;
    vb[5] = 100;
    vb[6] = 11;
    v_other[20] = 100;
    v_dim55[55] = 127;
    v_dim55[5] = 50;
    store
        .flush_vectors(&[
            vec_rec("fn:src/c.rs::short_fn", va, "short_same_hash!"),
            vec_rec("fn:src/c.rs::exact_fn", va, "short_same_hash!"),
            vec_rec("fn:src/c.rs::empty1", v_other, ""),
            vec_rec("fn:src/c.rs::empty2", v_other, ""),
            vec_rec("fn:src/c.rs::t2_1", v_other, "0123456789abcdef"),
            vec_rec("fn:src/c.rs::t2_2", v_other, "0123456789abcdef"),
            vec_rec("fn:src/c.rs::t2_3", v_other, "0123456789abcdef"),
            vec_rec("fn:src/c.rs::t2_4", v_other, "0123456789abcdef"),
            vec_rec("fn:src/c.rs::t3_a", va, "hash_t3_a"),
            vec_rec("fn:src/c.rs::t3_b", vb, "hash_t3_b"),
            vec_rec("fn:src/c.rs::t3_extra", v_dim55, "hash_t3_extra"),
        ])
        .unwrap();
}

#[test]
fn perf_strategy_detects_complexity_fanout_and_type2_type3_clones() {
    let ws = TempWorkspace::new("ua_perf");
    let mut store = open_db(&ws);
    seed_perf_complexity_and_clones(&mut store);

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::Performance]),
        hotspot_cc_threshold: 15,
        hotspot_lines_threshold: 80,
        high_fan_out_threshold: 3,
        min_clone_fn_lines: 10,
        min_clone_similarity: 0.98,
        max_bucket_compare: 2,
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg).unwrap();

    let cc_subs: Vec<&str> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "high_complexity_opt_candidate")
        .map(|f| f.subject.as_str())
        .collect();
    for want in [
        "fn:src/p.rs::over_lines",
        "decl_raw:file_ast:src/p.prpl::big_cc",
        "decl_raw:file_ast:src/p.prpl::big_ln",
    ] {
        assert!(cc_subs.contains(&want), "missing {want}");
    }
    for skip in [
        "fn:src/p.rs::at_limit",
        "decl_raw:file_ast:src/p.prpl::at_lim",
    ] {
        assert!(!cc_subs.contains(&skip), "unexpected {skip}");
    }

    let fans: Vec<&str> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "high_fanout_opt_candidate")
        .map(|f| f.subject.as_str())
        .collect();
    assert_eq!(fans, vec!["fn:src/fan.rs::hub"]);

    let t2s: Vec<_> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "hypervec_type2_exact_clone")
        .collect();
    assert_eq!(t2s.len(), 1);
    assert_eq!(t2s[0].subject.matches(" <-> ").count(), 2);
    assert!(t2s[0].detail.contains("t2:0123456789ab)"));

    let t3s: Vec<_> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "hypervec_type3_semantic_clone")
        .collect();
    assert_eq!(t3s.len(), 1, "t3s={t3s:?}");
    assert!(t3s[0].subject.contains("exact_fn") && t3s[0].subject.contains("t3_a"));
    assert!(t3s[0].detail.contains("cosine=1.0000"), "{}", t3s[0].detail);
}

#[test]
fn perf_strategy_type3_similarity_threshold_sorting_and_caps() {
    let ws = TempWorkspace::new("ua_perf_t3");
    let mut store = open_db(&ws);

    let mk = |d0: usize, v0: i8, d1: usize, v1: i8| {
        let mut q = [0i8; HYPERVEC_DIM];
        q[d0] = v0;
        q[d1] = v1;
        q
    };
    let mut v_high50 = [0i8; HYPERVEC_DIM];
    v_high50[3] = 50;
    v_high50[50] = 127;

    store
        .flush_vectors(&[
            vec_rec("fn:src/t.rs::a", mk(3, 100, 4, 0), "ha"),
            vec_rec("fn:src/t.rs::b", mk(3, 100, 4, 2), "hb"),
            vec_rec("fn:src/t.rs::c", mk(3, 100, 4, 18), "hc"),
            vec_rec("fn:src/t.rs::d", mk(3, 100, 4, 100), "hd"),
            vec_rec("fn:src/t.rs::same_a", mk(3, 100, 4, 0), "ha"),
            vec_rec("fn:src/t.rs::a_exact", mk(3, 100, 4, 0), "ha_exact"),
            vec_rec("fn:src/t.rs::dim12", mk(12, 100, 4, 0), "h12"),
            vec_rec("fn:src/t.rs::dim50", v_high50, "h50"),
        ])
        .unwrap();

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::Performance]),
        min_clone_similarity: 0.95,
        max_bucket_compare: 16,
        max_findings_per_detector: 10,
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg.clone()).unwrap();

    let t3s: Vec<_> = rep
        .findings
        .iter()
        .filter(|f| f.rule == "hypervec_type3_semantic_clone")
        .collect();
    assert!(
        t3s.iter()
            .any(|f| f.subject == "fn:src/t.rs::a <-> fn:src/t.rs::b"
                && f.detail.contains("cosine=0.9998"))
    );
    assert!(
        !t3s.iter()
            .any(|f| f.subject.contains("same_a") && f.subject.contains("::a "))
    );
    assert!(!t3s.iter().any(|f| f.subject.contains("::d")));
    assert!(!t3s.iter().any(|f| f.subject.contains("dim12")));

    let capped_cfg = AnalysisConfig {
        max_findings_per_detector: 1,
        ..cfg
    };
    let capped = analyze_workspace_with_config(&store, ws.path(), capped_cfg.clone()).unwrap();
    assert_eq!(
        capped
            .findings
            .iter()
            .filter(|f| f.rule == "hypervec_type3_semantic_clone")
            .count(),
        1
    );

    let exact_cfg = AnalysisConfig {
        min_clone_similarity: 1.0,
        ..capped_cfg
    };
    let exact = analyze_workspace_with_config(&store, ws.path(), exact_cfg).unwrap();
    assert!(
        exact
            .findings
            .iter()
            .any(|f| f.rule == "hypervec_type3_semantic_clone")
    );
}
