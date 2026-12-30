#![forbid(unsafe_code)]
//! Targeted mutation-killing tests for `unified_analyzer/{config,mod,context,sast}.rs`.

use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DECL_RAW, EDGE_IDX_DEP, EDGE_IDX_ENV_READ, EDGE_IDX_FILE,
    EDGE_IDX_FN, EDGE_IDX_SECURITY, EDGE_IDX_STRIDE,
};
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_query::unified_analyzer::{
    AnalysisConfig, AnalysisDomain, AnalysisFinding, AnalysisPipeline, AnalysisStrategy, Severity,
    analyze_workspace, analyze_workspace_with_config, coverage_specs, evaluate_unified_gates,
    is_blocking_gate_finding, memory_perf, sast,
};
use prpl_test_support::{TempWorkspace, minimal_manifest};
use std::collections::BTreeSet;

fn open_db(ws: &TempWorkspace) -> SqliteHyperGraph {
    SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap()
}

#[test]
fn analysis_config_parses_sanitizes_loads_and_filters_strategies() {
    let standalone = "\
min_clone_similarity = 2.5
max_bucket_compare = 1
high_mut_gap_sites = 0
";
    let cfg = AnalysisConfig::from_toml_str(standalone).unwrap();
    assert!((cfg.min_clone_similarity - 1.0).abs() < 1e-6);
    assert_eq!(cfg.max_bucket_compare, 2);
    assert_eq!(cfg.high_mut_gap_sites, 1);

    let wrapped = "\
[analysis]
min_clone_similarity = nan
disabled_strategies = [\"sast_cxast\"]
enabled_domains = [\"memory\", \"sast_cxast\"]
enabled_strategies = [\"memory_leaks\", \"sast_cxast\"]
";
    let cfg2 = AnalysisConfig::from_toml_str(wrapped).unwrap();
    assert!(cfg2.min_clone_similarity.is_finite());
    assert!(!cfg2.allows_strategy(sast::STRATEGY_SAST_CXAST, AnalysisDomain::SastCxast));
    assert!(cfg2.allows_strategy(memory_perf::STRATEGY_MEMORY_LEAKS, AnalysisDomain::Memory));
    assert!(!cfg2.allows_strategy(
        memory_perf::STRATEGY_PERF_CLONES,
        AnalysisDomain::Performance
    ));
    assert!(!cfg2.allows_strategy("other_mem", AnalysisDomain::Memory));

    // Domain filter alone (with empty enabled_strategies) must block other domains.
    let dom_only = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::Memory]),
        ..AnalysisConfig::default()
    };
    assert!(dom_only.allows_strategy("any_id", AnalysisDomain::Memory));
    assert!(!dom_only.allows_strategy("any_id", AnalysisDomain::Performance));

    assert!(AnalysisConfig::from_toml_str("= invalid =").is_err());
}

#[test]
fn analysis_config_load_from_workspace_handles_missing_invalid_and_overrides() {
    let ws = TempWorkspace::new("ua_cfg");
    let def_max = AnalysisConfig::default().max_findings_per_detector;
    assert_eq!(
        AnalysisConfig::load_from_workspace(ws.path())
            .unwrap()
            .max_findings_per_detector,
        def_max
    );
    std::fs::write(ws.path().join("pkg.toml"), "not = [valid").unwrap();
    assert_eq!(
        AnalysisConfig::load_from_workspace(ws.path())
            .unwrap()
            .max_findings_per_detector,
        def_max
    );
    std::fs::write(ws.path().join("pkg.toml"), "name = \"demo\"\n").unwrap();
    assert_eq!(
        AnalysisConfig::load_from_workspace(ws.path())
            .unwrap()
            .max_findings_per_detector,
        def_max
    );
    std::fs::write(
        ws.path().join("pkg.toml"),
        "name = \"demo\"\n[analysis]\nmax_findings_per_detector = 7\n",
    )
    .unwrap();
    assert_eq!(
        AnalysisConfig::load_from_workspace(ws.path())
            .unwrap()
            .max_findings_per_detector,
        7
    );
}

#[test]
fn blocking_gate_filter_and_strategy_ids_match_contract() {
    let mk = |domain: AnalysisDomain, severity: Severity| AnalysisFinding {
        domain,
        severity,
        rule: "r".to_owned(),
        subject: "s".to_owned(),
        detail: "d".to_owned(),
    };
    for (domain, sev, want) in [
        (AnalysisDomain::SastCxast, Severity::Critical, true),
        (AnalysisDomain::Memory, Severity::High, true),
        (AnalysisDomain::SastCxast, Severity::Medium, false),
        (AnalysisDomain::Performance, Severity::Critical, false),
        (AnalysisDomain::QualityMutants, Severity::Critical, false),
    ] {
        assert_eq!(
            is_blocking_gate_finding(&mk(domain, sev), Severity::High),
            want
        );
    }

    assert_eq!(sast::SastCxastStrategy.id(), sast::STRATEGY_SAST_CXAST);
    assert_eq!(
        memory_perf::MemoryLeakStrategy.id(),
        memory_perf::STRATEGY_MEMORY_LEAKS
    );
    assert_eq!(
        memory_perf::PerfCloneStrategy.id(),
        memory_perf::STRATEGY_PERF_CLONES
    );
    assert_eq!(
        coverage_specs::MutantGapStrategy.id(),
        coverage_specs::STRATEGY_MUTANT_GAPS
    );
    assert_eq!(
        coverage_specs::SpecTraceabilityStrategy.id(),
        coverage_specs::STRATEGY_SPEC_TRACE
    );
}

#[test]
fn pipeline_sorts_findings_populates_summaries_and_filters_gates() {
    let ws = TempWorkspace::new("ua_pipe");
    let store = open_db(&ws);
    std::fs::create_dir_all(ws.path().join("openspec/specs/s1")).unwrap();
    std::fs::write(
        ws.path().join("openspec/specs/s1/spec.md"),
        "### Requirement: Alpha Beta Gamma\nMust enforce alpha beta gamma.\n",
    )
    .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_SECURITY,
                "file:src/z.rs",
                "rule:c11_banned_unsafe_api",
                "line:9",
            ],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_SECURITY,
                "file:src/a.rs",
                "rule:hardcoded_token",
                "line:1",
            ],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(
            &[EDGE_IDX_FN, "file:src/big.rs", "fn:src/big.rs::big"],
            30,
            120,
        )
        .unwrap();

    let rep = analyze_workspace(&store, ws.path()).unwrap();
    assert_eq!(rep.spec_traceability.total_requirements, 1);
    let sast_sum = &rep.domain_summaries[AnalysisDomain::SastCxast.as_str()];
    assert!(sast_sum.total >= 2 && sast_sum.critical >= 1 && sast_sum.high >= 1);
    for pair in rep.findings.windows(2) {
        let a = (
            &pair[0].domain,
            &pair[0].severity,
            &pair[0].rule,
            &pair[0].subject,
            &pair[0].detail,
        );
        let b = (
            &pair[1].domain,
            &pair[1].severity,
            &pair[1].rule,
            &pair[1].subject,
            &pair[1].detail,
        );
        assert!(a <= b, "unsorted findings: {a:?} > {b:?}");
    }

    let cfg = AnalysisConfig {
        disabled_strategies: BTreeSet::from([coverage_specs::STRATEGY_SPEC_TRACE.to_owned()]),
        ..AnalysisConfig::default()
    };
    let rep_no_spec = AnalysisPipeline::with_default_builtins(cfg)
        .run(&store, ws.path())
        .unwrap();
    assert_eq!(rep_no_spec.spec_traceability.total_requirements, 0);

    let gates = evaluate_unified_gates(&store, ws.path()).unwrap();
    assert!(gates.iter().any(|g| g.rule == "sast_hardcoded_token"));
    assert!(
        !gates
            .iter()
            .any(|g| g.rule == "high_complexity_opt_candidate")
    );
}

fn seed_sast_reachability(store: &SqliteHyperGraph) {
    let edges: &[&[&str]] = &[
        &[
            EDGE_IDX_SECURITY,
            "file:src/a.rs",
            "rule:hardcoded_a",
            "line:1",
        ],
        &[
            EDGE_IDX_SECURITY,
            "file:src/b.rs",
            "rule:hardcoded_b",
            "line:2",
        ],
        &[
            EDGE_IDX_FILE,
            "file:crates/prpl-config/src/lib.rs",
            "lang:rust",
            "crate:cfg",
        ],
        &[
            EDGE_IDX_ENV_READ,
            "file:crates/prpl-config/src/lib.rs",
            "line:1",
        ],
        &[
            EDGE_IDX_FILE,
            "file:src/crates/prpl-config/x.rs",
            "lang:rust",
            "crate:app",
        ],
        &[
            EDGE_IDX_ENV_READ,
            "file:src/crates/prpl-config/x.rs",
            "line:2",
        ],
        &[
            EDGE_IDX_FILE,
            "file:src/app2/y.rs",
            "lang:rust",
            "crate:app2",
        ],
        &[EDGE_IDX_ENV_READ, "file:src/app2/y.rs", "line:3"],
        &[EDGE_IDX_DEP, "crate:app", "crate:rt_med"],
        &[EDGE_IDX_DEP, "crate:app", "crate:mid"],
        &[EDGE_IDX_DEP, "crate:mid", "crate:rt_crit"],
        &[EDGE_IDX_DEP, "crate:app2", "crate:rt_crit"],
        &[
            EDGE_IDX_FILE,
            "file:runtime/med.c",
            "lang:c11",
            "crate:rt_med",
        ],
        &[EDGE_IDX_C11_SINK, "file:runtime/med.c", "sink:s1", "line:1"],
        &[EDGE_IDX_C11_SINK, "file:runtime/med.c", "sink:s2", "line:1"],
        &[EDGE_IDX_C11_SINK, "file:runtime/med.c", "sink:s3", "line:1"],
        &[EDGE_IDX_C11_SINK, "file:runtime/med.c", "sink:s4", "line:1"],
        &[EDGE_IDX_C11_SINK, "file:runtime/med.c", "sink:s5", "line:1"],
        &[
            EDGE_IDX_FILE,
            "file:runtime/crit.c",
            "lang:c11",
            "crate:rt_crit",
        ],
        &[
            EDGE_IDX_C11_SINK,
            "file:runtime/crit.c",
            "sink:benign",
            "line:1",
        ],
        &[
            EDGE_IDX_C11_SINK,
            "file:runtime/crit.c",
            "sink:system",
            "line:2",
        ],
    ];
    for e in edges {
        store.record_edge(e, 1, 0).unwrap();
    }
}

#[test]
fn sast_covers_limits_and_source_to_sink_reachability() {
    let ws = TempWorkspace::new("ua_sast_r");
    let store = open_db(&ws);
    seed_sast_reachability(&store);

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::SastCxast]),
        max_findings_per_detector: 10,
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg.clone()).unwrap();

    let s2s_med = rep
        .findings
        .iter()
        .find(|f| f.subject == "crate:app -> crate:rt_med")
        .expect("med reachability");
    assert_eq!(s2s_med.severity, Severity::Medium);
    assert_eq!(s2s_med.detail.matches(", ").count(), 3);

    let s2s_crit = rep
        .findings
        .iter()
        .find(|f| f.subject == "crate:app -> crate:rt_crit")
        .expect("2-hop crit reachability");
    assert_eq!(s2s_crit.severity, Severity::High);
    assert!(
        !rep.findings
            .iter()
            .any(|f| f.subject.starts_with("crate:cfg ->"))
    );

    let capped_cfg = AnalysisConfig {
        max_findings_per_detector: 1,
        ..cfg
    };
    let capped = analyze_workspace_with_config(&store, ws.path(), capped_cfg).unwrap();
    assert_eq!(
        capped
            .findings
            .iter()
            .filter(|f| f.rule.starts_with("sast_hardcoded_"))
            .count(),
        1
    );
    assert_eq!(
        capped
            .findings
            .iter()
            .filter(|f| f.rule == "sast_source_to_sink_reachability")
            .count(),
        1
    );
}

#[test]
fn sast_checks_crate_unsafe_policy_and_stride_traceability() {
    let ws = TempWorkspace::new("ua_sast_p");
    let store = open_db(&ws);

    for (name, extra) in [
        ("ok_ws", "[lints]\nworkspace = true\n"),
        ("ok_exp", "[lints.rust]\nunsafe_code = \"forbid\"\n"),
        ("bad_partial", "[lints]\n"),
        ("bad_none", ""),
    ] {
        let d = ws.path().join("crates").join(name);
        std::fs::create_dir_all(&d).unwrap();
        let body = format!("{}\n{extra}", minimal_manifest(name, "0.1.0"));
        std::fs::write(d.join("Cargo.toml"), body).unwrap();
    }

    store
        .record_edge(
            &[EDGE_IDX_FN, "file:src/a.rs", "fn:src/a.rs::ctrl_fn"],
            1,
            10,
        )
        .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_DECL_RAW,
                "file_ast:a.prpl",
                "decl_raw:file_ast:a.prpl::ctrl_decl",
            ],
            1,
            12,
        )
        .unwrap();
    for ctrl in ["stride:ctrl_fn", "stride:ctrl_decl", "stride:ctrl_missing"] {
        store
            .record_edge(&[EDGE_IDX_STRIDE, "file:security/stride.toml", ctrl], 1, 0)
            .unwrap();
    }

    let cfg = AnalysisConfig {
        enabled_domains: BTreeSet::from([AnalysisDomain::SastCxast]),
        ..AnalysisConfig::default()
    };
    let rep = analyze_workspace_with_config(&store, ws.path(), cfg).unwrap();

    for expected in [
        "crates/bad_partial/Cargo.toml",
        "crates/bad_none/Cargo.toml",
        "stride:ctrl_missing",
    ] {
        assert!(
            rep.findings.iter().any(|f| f.subject == expected),
            "missing {expected}"
        );
    }
    for absent in [
        "crates/ok_ws/Cargo.toml",
        "crates/ok_exp/Cargo.toml",
        "stride:ctrl_fn",
        "stride:ctrl_decl",
    ] {
        assert!(
            !rep.findings.iter().any(|f| f.subject == absent),
            "unexpected {absent}"
        );
    }
}
