//! Table-driven unit tests for the unified multi-domain hypergraph + `HyperVec` analyzer.

use super::*;
use crate::sqlite_store::SqliteHyperGraph;
use crate::vector_embed::{NodeVectorRecord, embed_function_struct};
use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_CALL_IN_LOOP, EDGE_IDX_DEP, EDGE_IDX_ENV_READ, EDGE_IDX_FILE,
    EDGE_IDX_FN, EDGE_IDX_FN_ALLOC, EDGE_IDX_FN_CALL, EDGE_IDX_LOOP_REWIND_STATUS,
    EDGE_IDX_MUT_SITE, EDGE_IDX_SECURITY, EDGE_IDX_STRIDE, VEC_KIND_FN_STRUCT,
};
use std::path::PathBuf;

struct TempWorkspace {
    root: PathBuf,
    db_path: PathBuf,
}

impl TempWorkspace {
    fn new(tag: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("prpl_unified_analyzer_{tag}_{}", crate::uuid_v7()));
        std::fs::create_dir_all(&root).expect("create temp workspace");
        let db_path = root.join("hypergraph.sqlite");
        Self { root, db_path }
    }

    fn open_store(&self) -> SqliteHyperGraph {
        SqliteHyperGraph::open(&self.db_path).expect("open temp sqlite hypergraph")
    }

    fn write_rel(&self, rel: &str, content: &str) {
        let full = self.root.join(rel);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(full, content).expect("write temp file");
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn domain_and_severity_metadata_table() {
    let domain_cases = [
        (AnalysisDomain::SastCxast, "sast_cxast", "SAST/CxAST"),
        (AnalysisDomain::Memory, "memory", "Memory"),
        (AnalysisDomain::Performance, "performance", "Performance"),
        (
            AnalysisDomain::QualityMutants,
            "quality_mutants",
            "Mutant/Test Gaps",
        ),
        (
            AnalysisDomain::SpecTraceability,
            "spec_traceability",
            "Spec Traceability",
        ),
    ];
    assert_eq!(AnalysisDomain::ALL.len(), domain_cases.len());
    for (domain, key, label) in domain_cases {
        assert_eq!(domain.as_str(), key);
        assert_eq!(domain.label(), label);
    }

    let sev_cases = [
        (Severity::Critical, "critical"),
        (Severity::High, "high"),
        (Severity::Medium, "medium"),
        (Severity::Low, "low"),
        (Severity::Info, "info"),
    ];
    for (sev, expected) in sev_cases {
        assert_eq!(sev.as_str(), expected);
    }
    assert!(Severity::Critical < Severity::High);
    assert!(Severity::High < Severity::Medium);
    assert!(Severity::Medium < Severity::Low);
    assert!(Severity::Low < Severity::Info);
}

fn seed_sast_fixtures(store: &SqliteHyperGraph) {
    let edges: &[&[&str]] = &[
        &[
            EDGE_IDX_SECURITY,
            "file:crates/app/src/lib.rs",
            "rule:hardcoded_github_token",
            "line:12",
        ],
        &[
            EDGE_IDX_SECURITY,
            "file:runtime/c11/unsafe.c",
            "rule:c11_banned_unsafe_api",
            "line:44",
        ],
        &[
            EDGE_IDX_FILE,
            "file:crates/app/src/lib.rs",
            "lang:rust",
            "crate:app",
            "file_sha:a",
            "loc_bucket:ok",
        ],
        &[
            EDGE_IDX_FILE,
            "file:crates/ffi/src/native.c",
            "lang:c11",
            "crate:ffi",
            "file_sha:b",
            "loc_bucket:ok",
        ],
        &[EDGE_IDX_ENV_READ, "file:crates/app/src/lib.rs", "line:9"],
        &[EDGE_IDX_DEP, "crate:app", "crate:ffi"],
        &[
            EDGE_IDX_C11_SINK,
            "file:crates/ffi/src/native.c",
            "sink:popen",
            "line:20",
        ],
        &[
            EDGE_IDX_STRIDE,
            "file:security/stride.toml",
            "stride:test_linked_ctrl",
        ],
        &[
            EDGE_IDX_STRIDE,
            "file:security/stride.toml",
            "stride:test_missing_ctrl",
        ],
        &[
            EDGE_IDX_FN,
            "file:tests/security/run.py",
            "fn:tests/security/run.py::test_linked_ctrl",
            "cc_bucket:ok",
            "fnlen_bucket:ok",
            "nesting_bucket:ok",
        ],
    ];
    for e in edges {
        store.record_edge(e, 1, 0).unwrap();
    }
}

#[test]
fn sast_detects_secrets_reachability_unsafe_policy_and_stride_gaps() {
    let ws = TempWorkspace::new("sast");
    ws.write_rel(
        "crates/app/Cargo.toml",
        "name = \"app\"\nversion = \"0.1.0\"\n",
    );
    ws.write_rel(
        "crates/safe/Cargo.toml",
        "name = \"safe\"\n[lints]\nworkspace = true\n",
    );
    let store = ws.open_store();
    seed_sast_fixtures(&store);

    let report = analyze_workspace(&store, &ws.root).unwrap();
    let rules: Vec<(&str, Severity, &str)> = report
        .findings
        .iter()
        .filter(|f| f.domain == AnalysisDomain::SastCxast)
        .map(|f| (f.rule.as_str(), f.severity, f.subject.as_str()))
        .collect();

    for expected in [
        (
            "sast_hardcoded_github_token",
            Severity::Critical,
            "crates/app/src/lib.rs:line:12",
        ),
        (
            "sast_c11_banned_unsafe_api",
            Severity::High,
            "runtime/c11/unsafe.c:line:44",
        ),
        (
            "sast_source_to_sink_reachability",
            Severity::High,
            "crate:app -> crate:ffi",
        ),
        (
            "sast_missing_unsafe_forbid",
            Severity::High,
            "crates/app/Cargo.toml",
        ),
        (
            "stride_control_unlinked",
            Severity::High,
            "stride:test_missing_ctrl",
        ),
    ] {
        assert!(rules.contains(&expected), "missing {expected:?}");
    }
    assert!(
        !rules
            .iter()
            .any(|(_, _, s)| *s == "stride:test_linked_ctrl")
    );
}

fn seed_memory_perf_graph(store: &mut SqliteHyperGraph) {
    store
        .record_edge(
            &[
                EDGE_IDX_LOOP_REWIND_STATUS,
                "file:crates/core/src/worker.prpl",
                "fn:crates/core/src/worker.prpl::process",
                "loop:crates/core/src/worker.prpl::process::L1",
                "rewind_status:non_rewindable",
                "rewind_reason:outer_container_assign",
            ],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_CALL_IN_LOOP,
                "file:crates/core/src/worker.prpl",
                "fn:crates/core/src/worker.prpl::process",
                "loop:crates/core/src/worker.prpl::process::L1",
                "fn:crates/core/src/worker.prpl::alloc_helper",
                "line:18",
            ],
            1,
            0,
        )
        .unwrap();
    for line in 1..=7 {
        store
            .record_edge(
                &[
                    EDGE_IDX_FN_ALLOC,
                    "file:crates/core/src/worker.prpl",
                    "fn:crates/core/src/worker.prpl::alloc_helper",
                    "alloc_kind:record",
                    &format!("line:{line}"),
                ],
                1,
                0,
            )
            .unwrap();
    }
    store
        .record_edge(
            &[
                EDGE_IDX_FN,
                "file:crates/core/src/engine.rs",
                "fn:crates/core/src/engine.rs::heavy",
                "cc_bucket:over_15",
                "fnlen_bucket:over_80",
                "nesting_bucket:ok",
            ],
            22,
            95,
        )
        .unwrap();
    for callee_idx in 0..13 {
        store
            .record_edge(
                &[
                    EDGE_IDX_FN_CALL,
                    "file:crates/core/src/engine.rs",
                    "fn:crates/core/src/engine.rs::dispatcher",
                    &format!("fn:crates/core/src/engine.rs::c{callee_idx}"),
                ],
                1,
                0,
            )
            .unwrap();
    }
}

fn seed_clone_vectors(store: &mut SqliteHyperGraph) {
    let body_a = "fn alpha(x: i32, y: i32) -> i32 {\n let mut acc = 0;\n for i in 0..x {\n if i > y {\n acc += i * 2;\n } else {\n acc += i + 1;\n }\n }\n return acc;\n}";
    let body_b = "fn beta(p: i32, q: i32) -> i32 {\n let mut total = 0;\n for k in 0..p {\n if k > q {\n total += k * 2;\n } else {\n total += k + 1;\n }\n }\n return total;\n}";
    let body_c = "fn gamma(p: i32, q: i32) -> i32 {\n let mut total = 0;\n for k in 0..p {\n if k > q {\n total += k * 2;\n } else {\n total += k + 1;\n }\n }\n if p > 0 {\n return total;\n }\n return total;\n}";
    let (qa, ha) = embed_function_struct(body_a, 4, 15, 2);
    let (qb, hb) = embed_function_struct(body_b, 4, 15, 2);
    let (qc, hc) = embed_function_struct(body_c, 5, 16, 2);
    assert_eq!(ha, hb);
    assert_ne!(ha, hc);
    assert!(crate::vector_embed::cosine_sq8(&qa, &qc) >= config::DEFAULT_MIN_CLONE_SIMILARITY);
    store
        .flush_vectors(&[
            NodeVectorRecord {
                node_key: "fn:crates/core/src/a.rs::alpha".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: qa,
                body_t2_hash: ha,
            },
            NodeVectorRecord {
                node_key: "fn:crates/core/src/b.rs::beta".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: qb,
                body_t2_hash: hb,
            },
            NodeVectorRecord {
                node_key: "fn:crates/core/src/c.rs::gamma".to_string(),
                vec_kind: VEC_KIND_FN_STRUCT.to_string(),
                qvec: qc,
                body_t2_hash: hc,
            },
        ])
        .unwrap();
}

#[test]
fn memory_and_performance_detects_loop_leaks_hotspots_and_hypervec_clones() {
    let ws = TempWorkspace::new("mem_perf");
    let mut store = ws.open_store();
    seed_memory_perf_graph(&mut store);
    seed_clone_vectors(&mut store);

    let report = analyze_workspace(&store, &ws.root).unwrap();
    for (domain, rule) in [
        (AnalysisDomain::Memory, "loop_transitive_alloc_leak"),
        (AnalysisDomain::Memory, "memory_alloc_hotspot"),
        (AnalysisDomain::Performance, "high_complexity_opt_candidate"),
        (AnalysisDomain::Performance, "high_fanout_opt_candidate"),
        (AnalysisDomain::Performance, "hypervec_type2_exact_clone"),
        (AnalysisDomain::Performance, "hypervec_type3_semantic_clone"),
    ] {
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.domain == domain && f.rule == rule),
            "missing {rule}"
        );
    }
}

#[test]
fn mutant_test_gaps_and_openspec_traceability_cover_all_branches() {
    let ws = TempWorkspace::new("cov_spec");
    ws.write_rel(
        "crates/demo/src/untested.rs",
        "pub fn calc(x: i32) -> i32 { x + 1 }\n",
    );
    ws.write_rel(
        "crates/demo/src/tested.rs",
        "pub fn ok(x: i32) -> i32 { x }\n#[cfg(test)]\nmod tests { #[test] fn t() {} }\n",
    );
    ws.write_rel(
        "openspec/specs/hypergraph-engine/spec.md",
        "# Spec\n\n### Requirement: Hypergraph packed projection\nDetails.\n\n### Requirement: Zyxwvut nonexistent widget\nDetails.\n",
    );

    let store = ws.open_store();
    for line in 1..=12 {
        store
            .record_edge(
                &[
                    EDGE_IDX_MUT_SITE,
                    "file:crates/demo/src/untested.rs",
                    "crate:demo",
                    "lang:rust",
                    "mut_op:cond",
                    &format!("mut_id:u{line}"),
                    &format!("line:{line}"),
                ],
                1,
                0,
            )
            .unwrap();
    }
    store
        .record_edge(
            &[
                EDGE_IDX_MUT_SITE,
                "file:crates/demo/src/tested.rs",
                "crate:demo",
                "lang:rust",
                "mut_op:cond",
                "mut_id:t1",
                "line:1",
            ],
            1,
            0,
        )
        .unwrap();
    store
        .record_edge(
            &[
                EDGE_IDX_FILE,
                "file:crates/demo/src/hypergraph.rs",
                "lang:rust",
                "crate:demo",
                "file_sha:1",
                "loc_bucket:ok",
            ],
            20,
            0,
        )
        .unwrap();

    let report = analyze_workspace(&store, &ws.root).unwrap();
    let mut_findings: Vec<&AnalysisFinding> = report
        .findings
        .iter()
        .filter(|f| f.domain == AnalysisDomain::QualityMutants)
        .collect();
    assert_eq!(mut_findings.len(), 1);
    assert_eq!(mut_findings[0].severity, Severity::High);
    assert_eq!(mut_findings[0].subject, "crates/demo/src/untested.rs");

    assert_eq!(report.spec_traceability.total_specs, 1);
    assert_eq!(report.spec_traceability.total_requirements, 2);
    assert_eq!(report.spec_traceability.linked_requirements, 1);
    assert_eq!(report.spec_traceability.unlinked_requirements, 1);
    assert_eq!(report.spec_traceability.coverage_pct_x10, 500);
    assert!(report.findings.iter().any(|f| {
        f.domain == AnalysisDomain::SpecTraceability && f.rule == "spec_requirement_unlinked"
    }));
}

#[test]
fn empty_workspace_produces_clean_deterministic_report() {
    let ws = TempWorkspace::new("empty");
    let store = ws.open_store();
    let rep1 = analyze_workspace(&store, &ws.root).unwrap();
    let rep2 = analyze_workspace(&store, &ws.root).unwrap();
    assert_eq!(rep1.db_revision, rep2.db_revision);
    assert_eq!(rep1.findings, rep2.findings);
    assert_eq!(rep1.domain_summaries.len(), 5);
    assert_eq!(rep1.spec_traceability.total_specs, 0);
    assert!(evaluate_unified_gates(&store, &ws.root).unwrap().is_empty());
}

#[test]
fn end_to_end_prpl_project_index_and_analyze() {
    let ws = TempWorkspace::new("e2e_prpl");
    // Build a realistic user PRPL project under src/ with:
    // - a non-rewinding loop that transitively allocates (Memory)
    // - two near-identical helper functions (Performance / HyperVec clone)
    // - a hardcoded token (SAST)
    // - mutable sites with zero unit tests (QualityMutants)
    let leaky_prpl = [
        "fn make_item(x: Int) -> List[Int] {",
        "    return [x, x + 1, x + 2]",
        "}",
        "fn process_items(n: Int) -> List[Int] {",
        "    let mut out = []",
        "    for i in 0..n {",
        "        let chunk = make_item(i)",
        "        out = chunk",
        "    }",
        "    return out",
        "}",
        "fn token_leak() -> Text {",
        concat!("    return \"gh", "p_1234567890abcdefghijklmnop\""),
        "}",
    ]
    .join("\n");
    ws.write_rel("src/worker.prpl", &leaky_prpl);

    let mut store = ws.open_store();
    let idx_summary = crate::repo_index::index_repo(&mut store, &ws.root).unwrap();
    assert!(idx_summary.scanned >= 1);
    assert!(idx_summary.updated >= 1);

    let report = analyze_workspace(&store, &ws.root).unwrap();
    assert!(report.csr_nodes > 0);
    assert!(report.csr_edges > 0);
    assert!(report.findings.iter().any(|f| {
        f.domain == AnalysisDomain::SastCxast && f.rule == "sast_hardcoded_github_token"
    }));
    assert!(
        report.findings.iter().any(|f| {
            f.domain == AnalysisDomain::Memory && f.rule == "loop_transitive_alloc_leak"
        })
    );

    let gates = evaluate_unified_gates(&store, &ws.root).unwrap();
    assert!(
        gates
            .iter()
            .any(|g| g.rule == "sast_hardcoded_github_token")
    );
    assert!(gates.iter().any(|g| g.rule == "loop_transitive_alloc_leak"));
}

struct CustomAuditStrategy;

impl AnalysisStrategy for CustomAuditStrategy {
    fn id(&self) -> &'static str {
        "custom_audit"
    }

    fn domain(&self) -> AnalysisDomain {
        AnalysisDomain::SastCxast
    }

    fn evaluate(
        &self,
        _ctx: &AnalysisContext,
        _cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>> {
        Ok(vec![AnalysisFinding {
            domain: AnalysisDomain::SastCxast,
            severity: Severity::Low,
            rule: "custom_policy_note".to_string(),
            subject: "workspace".to_string(),
            detail: "custom registered strategy executed".to_string(),
        }])
    }
}

#[test]
fn toml_config_loads_and_parses_domains() {
    let ws = TempWorkspace::new("cfg_toml");
    ws.write_rel(
        "pkg.toml",
        "[analysis]\nmin_clone_similarity = 0.95\nhigh_mut_gap_sites = 5\nfail_on_severity = \"critical\"\nmin_spec_coverage_pct_x10 = 800\n",
    );
    let loaded = AnalysisConfig::load_from_workspace(&ws.root).unwrap();
    assert!((loaded.min_clone_similarity - 0.95).abs() < 1e-5);
    assert_eq!(loaded.high_mut_gap_sites, 5);
    assert_eq!(loaded.fail_on_severity, Severity::Critical);
    assert_eq!(loaded.min_spec_coverage_pct_x10, 800);
    assert!(AnalysisConfig::from_toml_str("not = [valid").is_err());

    for (raw, expected) in [
        ("sast", Some(AnalysisDomain::SastCxast)),
        ("mem", Some(AnalysisDomain::Memory)),
        ("perf", Some(AnalysisDomain::Performance)),
        ("mutants", Some(AnalysisDomain::QualityMutants)),
        ("specs", Some(AnalysisDomain::SpecTraceability)),
        ("unknown", None),
    ] {
        assert_eq!(AnalysisDomain::parse_str(raw), expected);
    }
}

#[test]
fn custom_strategy_registration_and_filtering() {
    let ws = TempWorkspace::new("cfg_strat");
    let store = ws.open_store();
    let mut reg = AnalysisRegistry::with_builtins();
    reg.register(Box::new(CustomAuditStrategy));
    let mut cfg = AnalysisConfig::default();
    cfg.enabled_strategies.insert("custom_audit".to_string());
    let rep = AnalysisPipeline::new(reg, cfg)
        .run(&store, &ws.root)
        .unwrap();
    assert_eq!(rep.strategy_telemetry.len(), 1);
    assert_eq!(rep.strategy_telemetry[0].id, "custom_audit");
    assert_eq!(rep.findings.len(), 1);
    assert_eq!(rep.findings[0].rule, "custom_policy_note");
}
