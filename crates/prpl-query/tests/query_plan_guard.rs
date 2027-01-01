//! `EXPLAIN QUERY PLAN` guardrails and Phase 1-2 `SQLite` hotspot regression tests (`Task 4.1`).
//!
//! Verifies that every hot-path `QueryFactory` query executes with zero `SCAN incidence`,
//! zero `SCAN nodes`, zero `SCAN edges`, zero `SCAN node_vectors`, and zero `TEMP B-TREE`,
//! that `incidence_by_node` is dropped while `idx_nv_kind_t2` is active, and that
//! `KeysetCursor` pagination + `BEGIN IMMEDIATE` batching preserve exact semantics.

#![forbid(unsafe_code)]

use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DECL_RAW, EDGE_IDX_DEP, EDGE_IDX_FILE, EDGE_IDX_FN,
    EDGE_IDX_MUT_SITE, EDGE_RUN_FUZZ_TRACE, EDGE_RUN_GATE, EDGE_RUN_MUTANT, HYPERVEC_DIM,
    VEC_KIND_FN_STRUCT,
};
use prpl_query::sqlite_store::{KeysetCursor, QueryFactory, SqliteHyperGraph};
use prpl_query::uuid_v7;
use prpl_query::vector_embed::NodeVectorRecord;
use rusqlite::ToSql;
use std::collections::BTreeSet;
use std::path::PathBuf;

struct TempDbGuard(PathBuf);

impl TempDbGuard {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "prpl_query_plan_guard_{label}_{}.sqlite",
            uuid_v7()
        ));
        Self(path)
    }
}

impl Drop for TempDbGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

fn explain_plan(store: &SqliteHyperGraph, sql: &str, params: &[&dyn ToSql]) -> Vec<String> {
    let eqp_sql = format!("EXPLAIN QUERY PLAN {sql}");
    let mut stmt = store.conn().prepare(&eqp_sql).expect("prepare EQP");
    stmt.query_map(params, |r| r.get::<_, String>(3))
        .expect("run EQP")
        .collect::<rusqlite::Result<Vec<_>>>()
        .expect("collect EQP")
}

fn assert_hot_plan_clean(name: &str, plan: &[String]) {
    let forbidden = [
        "SCAN incidence",
        "SCAN nodes",
        "SCAN edges",
        "SCAN node_vectors",
        "TEMP B-TREE",
    ];
    for line in plan {
        for bad in forbidden {
            assert!(
                !line.contains(bad),
                "hot query `{name}` violated query_plan_guard ({bad}):\n{}",
                plan.join("\n")
            );
        }
    }
}

fn seed_edges(store: &mut SqliteHyperGraph) {
    let edges: Vec<(&[&str], u64, u64)> = vec![
        (
            &[
                EDGE_IDX_FILE,
                "file:crates/a/src/lib.rs",
                "lang:rust",
                "crate:a",
                "file_sha:aaa111",
            ],
            1,
            0,
        ),
        (&[EDGE_IDX_DEP, "crate:b", "crate:a"], 1, 0),
        (
            &[
                EDGE_IDX_MUT_SITE,
                "file:crates/a/src/lib.rs",
                "fn:crates/a/src/lib.rs::f",
                "op:add",
                "repl:sub",
                "mut_id:m1",
                "line:10",
            ],
            1,
            0,
        ),
        (
            &[
                EDGE_RUN_GATE,
                "gate:fmt",
                "input:in1",
                "compiler:c1",
                "status:ok",
            ],
            1,
            5_000_000,
        ),
        (
            &[
                EDGE_RUN_MUTANT,
                "mut_id:m1",
                "closure:cl1",
                "compiler:c1",
                "status:killed",
                "killer:test_f",
                "unit:a",
            ],
            1,
            2_000_000,
        ),
        (
            &[EDGE_IDX_C11_SINK, "file:runtime/c11/x.c", "sink:memcpy"],
            1,
            0,
        ),
        (
            &[
                EDGE_IDX_FN,
                "file:crates/a/src/lib.rs",
                "fn:crates/a/src/lib.rs::f",
                "cc_ok",
                "len_ok",
                "nest_ok",
            ],
            3,
            25,
        ),
    ];
    let ids = store.record_edges_batch(&edges).expect("batch seed");
    assert_eq!(ids.len(), edges.len());
}

fn seed_vectors(store: &mut SqliteHyperGraph) {
    let vecs = vec![
        NodeVectorRecord {
            node_key: "fn:crates/a/src/lib.rs::f".to_string(),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: [10i8; HYPERVEC_DIM],
            body_t2_hash: "hash_alpha_00000001".to_string(),
        },
        NodeVectorRecord {
            node_key: "fn:crates/a/src/lib.rs::g".to_string(),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: [10i8; HYPERVEC_DIM],
            body_t2_hash: "hash_alpha_00000001".to_string(),
        },
        NodeVectorRecord {
            node_key: "fn:crates/a/src/lib.rs::empty".to_string(),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: [5i8; HYPERVEC_DIM],
            body_t2_hash: String::new(),
        },
    ];
    store.flush_vectors(&vecs).expect("flush vectors");
}

fn seed_store(store: &mut SqliteHyperGraph) {
    seed_edges(store);
    seed_vectors(store);
}

fn check_plan(store: &SqliteHyperGraph, name: &str, sql: &str, params: &[&dyn ToSql]) {
    assert_hot_plan_clean(name, &explain_plan(store, sql, params));
}

fn check_index_and_paging_plans(store: &SqliteHyperGraph) {
    let (idx_lo, idx_hi) = QueryFactory::prefix_bounds(b"idx:");
    let (sha_lo, sha_hi) = QueryFactory::prefix_bounds(b"file_sha:");
    let (crate_lo, crate_hi) = QueryFactory::prefix_bounds(b"crate:");
    let (comp_lo, comp_hi) = QueryFactory::prefix_bounds(b"compiler:");
    let (pass_lo, pass_hi) = QueryFactory::prefix_bounds(b"pass:");
    let (subj_lo, subj_hi) = QueryFactory::prefix_bounds(b"subject:");
    let (out_lo, out_hi) = QueryFactory::prefix_bounds(b"out:");
    let f = b"file:crates/a/src/lib.rs".as_slice();
    let c = b"compiler:c1".as_slice();
    let lim: i64 = 64;
    let empty = "";
    let init_t2 = "\u{10FFFF}";

    check_plan(
        store,
        "SQL_STATIC_FILE_EDGES",
        QueryFactory::SQL_STATIC_FILE_EDGES,
        &[&f, &idx_lo, &idx_hi],
    );
    check_plan(
        store,
        "SQL_GC_STALE_EDGES",
        QueryFactory::SQL_GC_STALE_EDGES,
        &[&comp_lo, &comp_hi, &c],
    );
    check_plan(
        store,
        "SQL_HYDRATE_QUERY_MEMOS",
        QueryFactory::SQL_HYDRATE_QUERY_MEMOS,
        &[&c, &pass_lo, &pass_hi, &subj_lo, &subj_hi, &out_lo, &out_hi],
    );
    check_plan(
        store,
        "SQL_STORED_FILE_SHA",
        QueryFactory::SQL_STORED_FILE_SHA,
        &[&f, &sha_lo, &sha_hi],
    );
    check_plan(
        store,
        "SQL_COLLECT_SEED_UNITS",
        QueryFactory::SQL_COLLECT_SEED_UNITS,
        &[&f, &crate_lo, &crate_hi],
    );
    check_plan(
        store,
        "SQL_CRATE_CLOSURE_DIGEST",
        QueryFactory::SQL_CRATE_CLOSURE_DIGEST,
        &[&"crate:b", &sha_lo, &sha_hi],
    );
    check_plan(
        store,
        "SQL_CALLEE_SUMMARIES",
        QueryFactory::SQL_CALLEE_SUMMARIES,
        &[],
    );
    check_plan(
        store,
        "SQL_MUT_SITES_PAGE",
        QueryFactory::SQL_MUT_SITES_PAGE,
        &[&EDGE_IDX_MUT_SITE.as_bytes(), &empty, &lim],
    );
    check_plan(
        store,
        "SQL_VECTORS_PAGE",
        QueryFactory::SQL_VECTORS_PAGE,
        &[&VEC_KIND_FN_STRUCT, &empty, &lim],
    );
    check_plan(
        store,
        "SQL_TYPE2_VECTORS_PAGE",
        QueryFactory::SQL_TYPE2_VECTORS_PAGE,
        &[&VEC_KIND_FN_STRUCT, &empty, &init_t2, &lim],
    );
    check_plan(
        store,
        "SQL_GATE_RUNS_PAGE",
        QueryFactory::SQL_GATE_RUNS_PAGE,
        &[&EDGE_RUN_GATE.as_bytes(), &empty, &lim],
    );
}

fn check_cache_plans(store: &SqliteHyperGraph) {
    let (c, g, inp) = (
        b"compiler:c1".as_slice(),
        b"gate:fmt".as_slice(),
        b"input:in1".as_slice(),
    );
    let (ok, killed) = (b"status:ok".as_slice(), b"status:killed".as_slice());
    let (mid, cl) = (b"mut_id:m1".as_slice(), b"closure:cl1".as_slice());
    let (obs, subj, prov) = (
        b"obs:bench".as_slice(),
        b"file:a.rs".as_slice(),
        b"prov:local".as_slice(),
    );
    let cases: &[(&str, &str, &[&dyn ToSql])] = &[
        (
            "SQL_CHECK_GATE_CACHED",
            QueryFactory::SQL_CHECK_GATE_CACHED,
            &[&g, &inp, &c],
        ),
        (
            "SQL_FIND_GATE_RUN",
            QueryFactory::SQL_FIND_GATE_RUN,
            &[&g, &inp, &c, &ok],
        ),
        (
            "SQL_FIND_OBSERVATION",
            QueryFactory::SQL_FIND_OBSERVATION,
            &[&obs, &subj, &prov],
        ),
        (
            "SQL_CHECK_MUTANT_KILLED",
            QueryFactory::SQL_CHECK_MUTANT_KILLED,
            &[&mid, &cl, &c],
        ),
        (
            "SQL_FIND_MUTANT_RUN",
            QueryFactory::SQL_FIND_MUTANT_RUN,
            &[&mid, &cl, &c, &killed],
        ),
    ];
    for &(name, sql, params) in cases {
        check_plan(store, name, sql, params);
    }
}

fn check_triage_plans(store: &SqliteHyperGraph) {
    let killed = b"status:killed".as_slice();
    let cases: &[(&str, &str, &[&dyn ToSql])] = &[
        (
            "SQL_SUPPLY_CHAIN_C11_SINKS",
            QueryFactory::SQL_SUPPLY_CHAIN_C11_SINKS,
            &[&EDGE_IDX_C11_SINK.as_bytes()],
        ),
        (
            "SQL_INDEXED_FILE_SHAS",
            QueryFactory::SQL_INDEXED_FILE_SHAS,
            &[],
        ),
        (
            "SQL_QUERY_AFFECTED_REF",
            QueryFactory::SQL_QUERY_AFFECTED_REF,
            &[&"crate:a"],
        ),
        (
            "SQL_COUNT_EDGES_BY_KIND",
            QueryFactory::SQL_COUNT_EDGES_BY_KIND,
            &[&EDGE_IDX_FILE.as_bytes()],
        ),
        (
            "SQL_EDGES_BY_KIND",
            QueryFactory::SQL_EDGES_BY_KIND,
            &[&EDGE_IDX_FILE.as_bytes()],
        ),
        (
            "SQL_COUNT_MUTANT_STATUS",
            QueryFactory::SQL_COUNT_MUTANT_STATUS,
            &[&killed],
        ),
        (
            "SQL_FUZZ_CRASHES",
            QueryFactory::SQL_FUZZ_CRASHES,
            &[&EDGE_RUN_FUZZ_TRACE.as_bytes()],
        ),
        (
            "SQL_FN_TRIAGE_STATS",
            QueryFactory::SQL_FN_TRIAGE_STATS,
            &[&EDGE_IDX_FN.as_bytes(), &EDGE_IDX_DECL_RAW.as_bytes()],
        ),
        (
            "SQL_THREE_SLOT_EDGES_BY_KIND",
            QueryFactory::SQL_THREE_SLOT_EDGES_BY_KIND,
            &[&b"run:parity".as_slice()],
        ),
        (
            "SQL_TWO_SLOT_EDGE_SAMPLES_BY_KIND",
            QueryFactory::SQL_TWO_SLOT_EDGE_SAMPLES_BY_KIND,
            &[&b"obs:perf_baseline".as_slice()],
        ),
    ];
    for &(name, sql, params) in cases {
        check_plan(store, name, sql, params);
    }
}

#[test]
fn hot_indexes_present_and_legacy_incidence_index_dropped() {
    let guard = TempDbGuard::new("indexes");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    seed_store(&mut store);
    store.ensure_hot_indexes().expect("ensure hot indexes");

    let count_idx = |name: &str| -> i64 {
        store
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
                [name],
                |r| r.get(0),
            )
            .expect("query sqlite_master")
    };
    assert_eq!(count_idx("incidence_by_node"), 0, "legacy index dropped");
    assert_eq!(count_idx("incidence_by_node_pos"), 1);
    assert_eq!(count_idx("idx_node_vectors_kind_node"), 1);
    assert_eq!(count_idx("idx_nv_kind_t2"), 1);
    assert_eq!(count_idx("idx_nv_t2_node"), 1);
    assert_eq!(count_idx("idx_nv_node_t2"), 1);
}

fn assert_plan_forbids(name: &str, plan: &[String], forbidden: &[&str]) {
    for line in plan {
        for bad in forbidden {
            assert!(
                !line.contains(bad),
                "view `{name}` violated query_plan_guard ({bad}):\n{}",
                plan.join("\n")
            );
        }
    }
}

fn seed_policy_view_fixture(store: &mut SqliteHyperGraph) {
    seed_store(store);
    let old_edges: Vec<(&[&str], u64, u64)> = vec![
        (
            &[
                "idx:fn_call",
                "file:crates/a/src/lib.rs",
                "fn:crates/a/src/lib.rs::f",
                "fn_sym:crates/a/src/lib.rs::f",
            ],
            1,
            0,
        ),
        (
            &[
                EDGE_RUN_GATE,
                "gate:mut_bundle:a",
                "input:digest_old",
                "compiler:c1",
                "status:error",
            ],
            1,
            1_000_000,
        ),
    ];
    store.record_edges_batch(&old_edges).expect("seed old");
    let extra_edges: Vec<(&[&str], u64, u64)> = vec![
        (
            &[
                EDGE_RUN_GATE,
                "gate:mut_bundle:a",
                "input:digest_new",
                "compiler:c1",
                "status:ok",
            ],
            1,
            2_000_000,
        ),
        (
            &[
                EDGE_RUN_MUTANT,
                "mut_id:m2",
                "closure:cl1",
                "compiler:c1",
                "status:survived",
                "killer:none",
                "unit:a",
            ],
            1,
            2_000_000,
        ),
        (
            &[
                EDGE_RUN_GATE,
                "gate:unit_test:a",
                "input:ut_digest",
                "compiler:c1",
                "status:ok",
            ],
            1,
            1_000_000,
        ),
    ];
    store.record_edges_batch(&extra_edges).expect("seed views");
}

fn assert_policy_view_plans(store: &SqliteHyperGraph) {
    for view in ["v_mutants", "v_unit_tests", "v_files", "v_functions"] {
        let plan = explain_plan(store, &format!("SELECT * FROM {view}"), &[]);
        assert_hot_plan_clean(view, &plan);
    }
    let mutants_plan = explain_plan(store, "SELECT * FROM v_mutants", &[]);
    assert_plan_forbids("v_mutants", &mutants_plan, &["CORRELATED SCALAR SUBQUERY"]);

    let opt_plan = explain_plan(store, "SELECT * FROM v_opt_candidates", &[]);
    assert_plan_forbids(
        "v_opt_candidates",
        &opt_plan,
        &[
            "SCAN incidence",
            "SCAN nodes",
            "SCAN edges",
            "USE TEMP B-TREE FOR ORDER BY",
        ],
    );

    let clones_plan = explain_plan(store, "SELECT * FROM v_clones", &[]);
    assert_plan_forbids(
        "v_clones",
        &clones_plan,
        &["SCAN incidence", "SCAN nodes", "TEMP B-TREE"],
    );
    assert!(
        clones_plan.iter().any(|l| l.contains("COVERING INDEX")),
        "v_clones must use covering index:\n{}",
        clones_plan.join("\n")
    );
}

fn assert_policy_view_parity(store: &SqliteHyperGraph) {
    let mut_rows = store
        .execute_readonly_hql("SELECT * FROM v_mutants WHERE crate_name = 'a'", 10, 50_000)
        .expect("query v_mutants");
    assert_eq!(mut_rows.len(), 1);
    assert_eq!(mut_rows[0]["closure_digest"], "digest_new");
    assert_eq!(mut_rows[0]["status"], "ok");
    assert_eq!(mut_rows[0]["killed"], 1);
    assert_eq!(mut_rows[0]["survived"], 1);
    assert_eq!(mut_rows[0]["kill_pct"], 50);
    assert_eq!(mut_rows[0]["is_fresh"], 1);

    let opt_rows = store
        .execute_readonly_hql(
            "SELECT * FROM v_opt_candidates WHERE name = 'crates/a/src/lib.rs::f'",
            10,
            50_000,
        )
        .expect("query v_opt_candidates");
    assert_eq!(opt_rows.len(), 1);
    assert_eq!(opt_rows[0]["language"], "rust");
    assert_eq!(opt_rows[0]["fan_in"], 1);
    assert_eq!(opt_rows[0]["fan_out"], 1);
    assert_eq!(opt_rows[0]["has_vector"], 1);
    assert_eq!(opt_rows[0]["clone_cluster_size"], 2);
    assert_eq!(opt_rows[0]["opt_score"], 3 * 2 + 25 + 10);
}

#[test]
fn policy_views_query_plans_and_semantic_parity() {
    let guard = TempDbGuard::new("policy_views");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    seed_policy_view_fixture(&mut store);
    assert_policy_view_plans(&store);
    assert_policy_view_parity(&store);
}

fn seed_hotspots_and_skill_fixture(store: &mut SqliteHyperGraph) {
    seed_policy_view_fixture(store);
    let edges: Vec<(&[&str], u64, u64)> = vec![
        (
            &[
                EDGE_IDX_FN,
                "file:crates/a/src/lib.rs",
                "fn:crates/a/src/lib.rs::g",
                "cc_ok",
                "len_ok",
                "nest_ok",
            ],
            7,
            40,
        ),
        (
            &[
                EDGE_IDX_FILE,
                "file:crates/b/src/main.rs",
                "lang:rust",
                "crate:b",
                "file_sha:bbb222",
            ],
            1,
            0,
        ),
        (
            &[
                EDGE_IDX_FN,
                "file:crates/b/src/main.rs",
                "fn:crates/b/src/main.rs::run",
                "cc_ok",
                "len_ok",
                "nest_ok",
            ],
            2,
            10,
        ),
        (
            &[
                "idx:skill_finding",
                "file:.agents/skills/evil/SKILL.md",
                "rule:SKILL-PIPE-SHELL-001",
                "severity:critical",
                "line:4",
            ],
            1,
            0,
        ),
        (
            &[
                "idx:skill_finding",
                "file:docs/skills/audit.md",
                "rule:SKILL-INJECT-001",
                "severity:high",
                "line:12",
                "detail:hidden html directive",
            ],
            1,
            0,
        ),
    ];
    store
        .record_edges_batch(&edges)
        .expect("seed hotspots and skills");
}

fn assert_file_hotspots_parity(store: &SqliteHyperGraph) {
    let hotspots = store
        .execute_readonly_hql(
            "SELECT file, fn_count, total_lines, max_complexity, total_opt_score, max_opt_score \
             FROM v_file_hotspots ORDER BY file ASC",
            10,
            50_000,
        )
        .expect("query v_file_hotspots");
    assert_eq!(hotspots.len(), 2);
    let expected_a = (3 * 2 + 25 + 10) + (7 * 2 + 40);
    assert_eq!(
        (
            hotspots[0]["file"].as_str(),
            hotspots[0]["fn_count"].as_i64(),
            hotspots[0]["total_lines"].as_i64(),
            hotspots[0]["max_complexity"].as_i64(),
            hotspots[0]["total_opt_score"].as_i64(),
            hotspots[0]["max_opt_score"].as_i64(),
        ),
        (
            Some("crates/a/src/lib.rs"),
            Some(2),
            Some(65),
            Some(7),
            Some(expected_a),
            Some(7 * 2 + 40),
        )
    );
    assert_eq!(
        (
            hotspots[1]["file"].as_str(),
            hotspots[1]["fn_count"].as_i64(),
            hotspots[1]["total_lines"].as_i64(),
            hotspots[1]["max_complexity"].as_i64(),
            hotspots[1]["total_opt_score"].as_i64(),
            hotspots[1]["max_opt_score"].as_i64(),
        ),
        (
            Some("crates/b/src/main.rs"),
            Some(1),
            Some(10),
            Some(2),
            Some(14),
            Some(14),
        )
    );
}

fn assert_skill_findings_parity(store: &SqliteHyperGraph) {
    let findings = store
        .execute_readonly_hql(
            "SELECT file, rule_id, severity, line, detail \
             FROM v_skill_findings ORDER BY line ASC",
            10,
            50_000,
        )
        .expect("query v_skill_findings");
    assert_eq!(findings.len(), 2);
    assert_eq!(
        (
            findings[0]["file"].as_str(),
            findings[0]["rule_id"].as_str(),
            findings[0]["severity"].as_str(),
            findings[0]["line"].as_i64(),
            findings[0]["detail"].as_str(),
        ),
        (
            Some(".agents/skills/evil/SKILL.md"),
            Some("SKILL-PIPE-SHELL-001"),
            Some("critical"),
            Some(4),
            Some(""),
        )
    );
    assert_eq!(
        (
            findings[1]["file"].as_str(),
            findings[1]["rule_id"].as_str(),
            findings[1]["severity"].as_str(),
            findings[1]["line"].as_i64(),
            findings[1]["detail"].as_str(),
        ),
        (
            Some("docs/skills/audit.md"),
            Some("SKILL-INJECT-001"),
            Some("high"),
            Some(12),
            Some("hidden html directive"),
        )
    );
}

#[test]
fn file_hotspots_and_skill_findings_views_plans_and_parity() {
    let guard = TempDbGuard::new("hotspots_skills");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    seed_hotspots_and_skill_fixture(&mut store);

    let hotspot_plan = explain_plan(&store, "SELECT * FROM v_file_hotspots", &[]);
    assert_plan_forbids(
        "v_file_hotspots",
        &hotspot_plan,
        &[
            "SCAN incidence",
            "SCAN nodes",
            "SCAN edges",
            "USE TEMP B-TREE FOR ORDER BY",
        ],
    );

    let skill_plan = explain_plan(&store, "SELECT * FROM v_skill_findings", &[]);
    assert_hot_plan_clean("v_skill_findings", &skill_plan);

    assert_file_hotspots_parity(&store);
    assert_skill_findings_parity(&store);
}

#[test]
fn stale_policy_views_auto_refresh_on_open_and_skip_writes_when_readonly() {
    let guard = TempDbGuard::new("view_refresh");
    let store = SqliteHyperGraph::open(&guard.0).expect("open store");
    store
        .conn()
        .execute_batch(
            "DROP VIEW IF EXISTS v_mutants; CREATE VIEW v_mutants AS SELECT 'stale' AS crate_name;",
        )
        .expect("inject stale view");

    store
        .conn()
        .execute_batch("PRAGMA query_only = ON;")
        .expect("enable query_only");
    store
        .ensure_policy_views()
        .expect("readonly ensure_policy_views must not fail or write");
    store
        .conn()
        .execute_batch("PRAGMA query_only = OFF;")
        .expect("disable query_only");
    drop(store);

    let reopened = SqliteHyperGraph::open(&guard.0).expect("reopen store");
    let sql: String = reopened
        .conn()
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'view' AND name = 'v_mutants'",
            [],
            |r| r.get(0),
        )
        .expect("read refreshed view sql");
    assert!(
        sql.contains("latest_gate_edge AS MATERIALIZED"),
        "reopening store must refresh stale view DDL, got: {sql}"
    );
}

#[test]
fn hot_path_queries_have_zero_scan_incidence_or_temp_btree() {
    let guard = TempDbGuard::new("eqp");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    seed_store(&mut store);
    store.ensure_hot_indexes().expect("ensure hot indexes");
    check_index_and_paging_plans(&store);
    check_cache_plans(&store);
    check_triage_plans(&store);
}

#[test]
fn type2_and_gate_keyset_pagination_disjoint_and_complete() {
    let guard = TempDbGuard::new("keyset_t2_gate");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    seed_store(&mut store);

    let extra: Vec<NodeVectorRecord> = (0..5)
        .map(|i| NodeVectorRecord {
            node_key: format!("fn:crates/a/src/lib.rs::dup_{i}"),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: [20i8; HYPERVEC_DIM],
            body_t2_hash: format!("hash_beta_{}", i / 2),
        })
        .collect();
    store.flush_vectors(&extra).expect("flush extra vectors");

    let mut seen_nodes = BTreeSet::new();
    let mut cursor = KeysetCursor::new(2);
    loop {
        let page = store
            .query_type2_vectors_page(VEC_KIND_FN_STRUCT, &cursor)
            .expect("type2 page");
        for (hash, nid, _) in page.items {
            assert!(!hash.is_empty(), "empty body_t2_hash must be skipped");
            assert!(seen_nodes.insert(nid), "keyset pages must be disjoint");
        }
        if !page.has_more {
            break;
        }
        cursor.after_id = page.next_cursor;
    }
    assert_eq!(seen_nodes.len(), 7, "all non-empty type2 vectors visited");

    let clusters = store.query_type2_clones(10).expect("type2 clones");
    assert_eq!(clusters.len(), 3);
    assert_eq!(clusters[0].scanned_functions, 7);

    store
        .record_gate_run("clippy", "in2", "c1", "ok", 1, 3_000_000)
        .expect("record clippy");
    store
        .record_gate_run("tests", "in3", "c1", "ok", 2, 9_000_000)
        .expect("record tests");

    let mut gate_edges = BTreeSet::new();
    let mut g_cursor = KeysetCursor::new(1);
    loop {
        let page = store.query_gate_runs_page(&g_cursor).expect("gate page");
        for (eid, _) in page.items {
            assert!(gate_edges.insert(eid), "gate pages must be disjoint");
        }
        if !page.has_more {
            break;
        }
        g_cursor.after_id = page.next_cursor;
    }
    assert_eq!(gate_edges.len(), 3);
}
