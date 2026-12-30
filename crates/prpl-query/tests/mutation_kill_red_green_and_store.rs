#![forbid(unsafe_code)]
//! Targeted mutation-killing tests for `red_green.rs`, `sqlite_store/queries.rs`,
//! and `sqlite_store/cache.rs`.

use prpl_query::evidence::EvidenceLevel;
use prpl_query::red_green::{
    CycleFixpointOutcome, FacetKind, QueryDb, SymbolFacets, detect_cyclic_sccs, diff_symbol_facets,
};
use prpl_query::sqlite_store::{MutantRunRecord, SqliteHyperGraph};
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_rg_{tag}_{}", prpl_query::uuid_v7()));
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
fn symbol_facets_extracts_all_six_facets_and_respects_comments_and_def_headers() {
    let empty = SymbolFacets::from_source("");
    let src = "\
// leading comment
# hash comment
/* block comment */
   // inline only
def compute(x): { // trailing comment
    let a = foo_not_comment //
    let b = hash_end#
    let c = block_end/*
    print(a)
    let u = unsafe_call(b)
    for i in 0..10 { let _ = c }
}
";
    let facets = SymbolFacets::from_source(src);
    let all_kinds = [
        FacetKind::Ir,
        FacetKind::Abi,
        FacetKind::Effects,
        FacetKind::Security,
        FacetKind::Resource,
        FacetKind::Debug,
    ];
    for kind in all_kinds {
        assert!(!facets.get(kind).is_empty(), "empty digest for {kind:?}");
        assert_ne!(
            facets.get(kind),
            empty.get(kind),
            "expected {kind:?} to differ from empty"
        );
    }

    // Comment-only change alters Debug only, keeping Ir/Abi/Effects/Security/Resource identical.
    let with_extra_comment = format!("// extra\n{src}");
    let facets2 = SymbolFacets::from_source(&with_extra_comment);
    assert_eq!(facets.diff(&facets2), vec![FacetKind::Debug]);

    // Suffix-only comment markers must remain in IR (kills starts_with -> ends_with).
    let no_suffix_code =
        SymbolFacets::from_source("def compute(x): {\n    let a = foo_not_comment\n}\n");
    assert_ne!(facets.get(FacetKind::Ir), no_suffix_code.get(FacetKind::Ir));
}

#[test]
fn detect_cyclic_sccs_handles_self_loops_cycles_and_cross_edges() {
    // Diamond cross-edge: a -> b, a -> c, b -> d, c -> d (no cycle!), plus self-loop s -> s,
    // plus 2-cycle x <-> y.
    let edges: Vec<(String, String)> = [
        ("a", "b"),
        ("a", "c"),
        ("b", "d"),
        ("c", "d"),
        ("s", "s"),
        ("x", "y"),
        ("y", "x"),
    ]
    .into_iter()
    .map(|(u, v)| (u.to_owned(), v.to_owned()))
    .collect();

    let mut sccs = detect_cyclic_sccs(&edges);
    sccs.sort();
    assert_eq!(
        sccs,
        vec![vec!["s".to_owned()], vec!["x".to_owned(), "y".to_owned()],]
    );
}

#[test]
fn query_db_facet_eval_and_cyclic_scc_exact_boundary() {
    let mut db = QueryDb::new("comp1");
    let f1 = SymbolFacets::from_source("fn callee(): int { return 1 }");
    let f2 = SymbolFacets::from_source("fn callee(): int { return 2 }");
    let _ = db.eval_symbol_facets("callee_a", "s1", &f1);
    let _ = db.eval_symbol_facets("callee_b", "s2", &f2);

    let r1 = db.eval_caller_with_deps(
        "pass",
        "caller",
        "in1",
        &[("callee_a", &[FacetKind::Ir])],
        10,
        || b"v1".to_vec(),
    );
    assert_eq!(r1.0, b"v1");

    // Different callee name must NOT hit the cached entry from callee_a.
    let r2 = db.eval_caller_with_deps(
        "pass",
        "caller",
        "in1",
        &[("callee_b", &[FacetKind::Ir])],
        10,
        || b"v2".to_vec(),
    );
    assert_eq!(r2.0, b"v2");

    // Different facet kind on same callee must NOT hit.
    let r3 = db.eval_caller_with_deps(
        "pass",
        "caller",
        "in1",
        &[("callee_b", &[FacetKind::Abi])],
        10,
        || b"v3".to_vec(),
    );
    assert_eq!(r3.0, b"v3");

    // Exact convergence on final iteration `iter == budget` (kills 1..=budget -> 1..budget).
    let (out, ev) = db.eval_cyclic_scc("scc_exact", vec![0], 3, |cur, _iter| {
        if cur[0] < 2 {
            vec![cur[0] + 1]
        } else {
            cur.to_vec()
        }
    });
    assert_eq!(
        out,
        CycleFixpointOutcome::Converged {
            payload: vec![2],
            iterations: 3,
        }
    );
    assert_eq!(ev, EvidenceLevel::Bounded);

    // Non-convergent SCC widens fail-closed to Unknown.
    let (nc_out, nc_ev) = db.eval_cyclic_scc("scc_diverge", vec![0], 2, |cur, _| vec![cur[0] + 1]);
    assert_eq!(
        nc_out,
        CycleFixpointOutcome::NonConvergent { iterations: 2 }
    );
    assert_eq!(nc_ev, EvidenceLevel::Unknown);
}

#[test]
fn diff_symbol_facets_strips_fn_and_file_prefixes_and_tracks_baseline() {
    let tmp = TempDir::new("facets");
    let store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();
    let file_path = tmp.path().join("mod.rs");
    std::fs::write(&file_path, "fn alpha() {\n    let x = 1\n}\n").unwrap();

    // First call via `fn:` prefix -> no baseline, all 6 facets changed.
    let first = diff_symbol_facets(&store, tmp.path(), "fn:mod.rs::alpha").unwrap();
    assert!(!first.has_baseline);
    assert_eq!(first.changed_facets.len(), 6);

    // Second call unchanged -> has baseline, 0 changed facets.
    let second = diff_symbol_facets(&store, tmp.path(), "fn:mod.rs::alpha").unwrap();
    assert!(second.has_baseline);
    assert!(second.changed_facets.is_empty());

    // Edit body -> Ir & Debug change; verify `file:` prefix works too.
    std::fs::write(&file_path, "fn alpha() {\n    let x = 2\n}\n").unwrap();
    let third = diff_symbol_facets(&store, tmp.path(), "fn:mod.rs::alpha").unwrap();
    assert!(third.has_baseline);
    assert!(third.changed_facets.contains(&FacetKind::Ir));
    assert!(third.changed_facets.contains(&FacetKind::Debug));
    assert!(!third.changed_facets.contains(&FacetKind::Abi));

    let by_file = diff_symbol_facets(&store, tmp.path(), "file:mod.rs").unwrap();
    assert!(!by_file.has_baseline);
    assert_eq!(by_file.current, third.current);
}

#[test]
fn callee_summaries_merge_fail_closed_across_definitions() {
    let tmp = TempDir::new("callee");
    let store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();

    store
        .record_callee_summary("fn:a.rs::calc", "calc", "pure", &[true, false, true])
        .unwrap();
    store
        .record_callee_summary("fn:b.rs::calc", "calc", "readonly", &[true, true])
        .unwrap();
    store
        .record_callee_summary("fn:c.rs::imp", "imp", "impure", &[false])
        .unwrap();

    let summaries = store.query_callee_summaries().unwrap();
    assert_eq!(summaries.len(), 5);

    // Qualified entries keep their individual purity and parameter lengths.
    let a = &summaries["fn:a.rs::calc"];
    assert!(a.is_pure);
    assert!(a.is_readonly);
    assert_eq!(a.readonly_params, vec![true, false, true]);

    let b = &summaries["fn:b.rs::calc"];
    assert!(!b.is_pure);
    assert!(b.is_readonly);
    assert_eq!(b.readonly_params, vec![true, true]);

    // Unqualified merged entry intersects purity, readonly, and truncates to min param len.
    let merged = &summaries["calc"];
    assert!(!merged.is_pure);
    assert!(merged.is_readonly);
    assert_eq!(merged.readonly_params, vec![true, false]);

    let imp = &summaries["imp"];
    assert!(!imp.is_pure);
    assert!(!imp.is_readonly);
    assert_eq!(imp.readonly_params, vec![false]);
}

fn edge_metrics(store: &SqliteHyperGraph, edge_id: &str) -> (i64, i64) {
    store
        .conn()
        .query_row(
            "SELECT samples, total_ns FROM edges WHERE id = ?1",
            rusqlite::params![edge_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn edge_slot_key(store: &SqliteHyperGraph, edge_id: &str, pos: i64) -> String {
    store
        .conn()
        .query_row(
            "SELECT CAST(n.key AS TEXT) FROM incidence i JOIN nodes n ON n.id = i.node_id \
             WHERE i.edge_id = ?1 AND i.position = ?2",
            rusqlite::params![edge_id, pos],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn cache_helpers_aggregate_gate_and_observation_edges() {
    let tmp = TempDir::new("cache_go");
    let store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();

    let g1 = store
        .record_gate_run("gate-rust", "dig1", "comp1", "ok", 2, 100)
        .unwrap();
    let g2 = store
        .record_gate_run("gate-rust", "dig1", "comp1", "ok", 3, 250)
        .unwrap();
    assert_eq!(g1, g2);
    assert_eq!(edge_metrics(&store, &g1), (5, 350));

    let o1 = store
        .record_observation("obs:cpu", "fn:a", "run1", 1, 50)
        .unwrap();
    let o2 = store
        .record_observation("cpu", "fn:a", "run1", 4, 75)
        .unwrap();
    assert_eq!(o1, o2);
    assert_eq!(edge_metrics(&store, &o1), (5, 125));

    let o_suffix = store
        .record_observation("foo_obs:", "fn:b", "run1", 1, 10)
        .unwrap();
    assert_eq!(edge_slot_key(&store, &o_suffix, 0), "obs:foo_obs:");
}

#[test]
fn cache_helpers_aggregate_mutant_and_coverage_edges() {
    let tmp = TempDir::new("cache_mc");
    let store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();

    let c1 = store.record_coverage_edge("test:t1", "fn:f1").unwrap();
    let c2 = store.record_coverage_edge("foo_test:", "fn:f1").unwrap();
    assert_eq!(edge_slot_key(&store, &c1, 1), "test:t1");
    assert_eq!(edge_slot_key(&store, &c2, 1), "test:foo_test:");

    let rec = MutantRunRecord {
        mut_id: "c:f:1",
        unit: "c",
        closure_digest: "cl1",
        compiler_digest: "comp1",
        status: "killed",
        killer: "t1",
        total_ns: 40,
    };
    let m1 = store.record_mutant_run(&rec).unwrap();
    let m2 = store.record_mutant_run(&rec).unwrap();
    assert_eq!(m1, m2);
    assert_eq!(edge_metrics(&store, &m1), (2, 80));
}
