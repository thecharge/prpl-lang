//! Integration tests for `SQLite` Schema v2 migration, binary `UUIDv7` BLOBs,
//! `V2BatchWriter` (`FxHashMap` + 64-row multi-row `INSERT`), and 3-way `UNION` gate (`Task 4.2`).

#![forbid(unsafe_code)]

use prpl_constants::graph::{
    EDGE_IDX_DEP, EDGE_IDX_FILE, EDGE_IDX_FN, HYPERVEC_DIM, VEC_KIND_FN_STRUCT,
};
use prpl_query::repo_index::collect_heuristic_fn_advisories;
use prpl_query::sqlite_store::{
    SqliteHyperGraph, blob16_to_uuid_str, read_rev_seq, uuid_str_to_blob16,
};
use prpl_query::uuid_v7;
use prpl_query::vector_embed::NodeVectorRecord;
use std::path::{Path, PathBuf};
use std::time::Instant;

const MAX_DB_BYTES: u64 = 30 * 1024 * 1024;

fn db_total_bytes(path: &Path) -> u64 {
    let main = std::fs::metadata(path).map_or(0, |m| m.len());
    let wal = std::fs::metadata(format!("{}-wal", path.display())).map_or(0, |m| m.len());
    main.saturating_add(wal)
}

struct TempDbGuard(PathBuf);

impl TempDbGuard {
    fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!("prpl_schema_v2_{label}_{}.sqlite", uuid_v7())))
    }
}

impl Drop for TempDbGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

#[test]
fn schema_v2_uuid_blob16_round_trip() {
    for _ in 0..32 {
        let id = uuid_v7();
        let blob = uuid_str_to_blob16(&id);
        assert_eq!(blob.len(), 16);
        let decoded = blob16_to_uuid_str(&blob);
        assert_eq!(decoded, id);
    }
}

#[test]
fn schema_v2_v1_to_v2_migration_parity_and_hoisted_kind_id() {
    let guard = TempDbGuard::new("mig");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");

    let edges: Vec<(&[&str], u64, u64)> = vec![
        (
            &[
                EDGE_IDX_FILE,
                "file:crates/a/src/lib.rs",
                "lang:rust",
                "crate:a",
                "file_sha:abc123",
            ],
            42,
            0,
        ),
        (&[EDGE_IDX_DEP, "crate:b", "crate:a"], 1, 0),
        (
            &[
                EDGE_IDX_FN,
                "file:crates/a/src/lib.rs",
                "fn:crates/a/src/lib.rs::hot",
                "cc_bucket:over_15",
                "fnlen_bucket:ok",
                "nesting_bucket:ok",
            ],
            19,
            100,
        ),
    ];
    store.record_edges_batch(&edges).expect("seed v1 edges");
    store
        .flush_vectors(&[NodeVectorRecord {
            node_key: "fn:crates/a/src/lib.rs::hot".to_string(),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: [7i8; HYPERVEC_DIM],
            body_t2_hash: "t2hash01".to_string(),
        }])
        .expect("seed v1 vector");

    let stats = store.migrate_to_v2().expect("migrate v1->v2");
    assert!(stats.nodes_migrated >= 10);
    assert_eq!(stats.edges_migrated, 3);
    assert_eq!(stats.vectors_migrated, 1);
    assert!(stats.rev_seq >= 1);
    assert_eq!(read_rev_seq(store.conn()).expect("rev_seq"), stats.rev_seq);

    let parity = store.verify_v1_v2_parity().expect("verify parity");
    assert!(parity.exact_match, "parity mismatch: {parity:?}");

    // Confirm hoisted kind_id on edges_v2 matches slot-0 node_oid for every edge.
    let mismatched_kinds: i64 = store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM edges_v2 e \
             JOIN incidence_v2 i ON i.edge_oid = e.oid AND i.position = 0 \
             WHERE e.kind_id != i.node_oid",
            [],
            |r| r.get(0),
        )
        .expect("check hoisted kind_id");
    assert_eq!(mismatched_kinds, 0);

    // Confirm 3-way UNION brace_fn_buckets catches violating idx:fn edge.
    let advisories =
        collect_heuristic_fn_advisories(&store, std::path::Path::new(".")).expect("advisories");
    assert!(advisories.iter().any(|v| v.rule == "max_cc"));
}

#[test]
fn schema_v2_batch_writer_1k_edges_fast() {
    let guard = TempDbGuard::new("batch1k");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    let mut writer = store.v2_batch_writer().expect("v2 writer");

    let start = Instant::now();
    for i in 0..1000usize {
        let f = format!("file:crates/mod_{}/src/lib.rs", i % 50);
        let fn_k = format!("fn:crates/mod_{}/src/lib.rs::f_{i}", i % 50);
        let _ = writer.queue_edge(
            &[
                EDGE_IDX_FN,
                &f,
                &fn_k,
                "cc_bucket:ok",
                "fnlen_bucket:ok",
                "nesting_bucket:ok",
            ],
            3,
            15,
        );
    }
    let stats = writer.flush().expect("flush 1k edges");
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let db_bytes = db_total_bytes(&guard.0);
    #[cfg(not(debug_assertions))]
    let (profile, target_ms, budget_ms) = ("release", 15.0_f64, 15.0_f64);
    #[cfg(debug_assertions)]
    let (profile, target_ms, budget_ms) = ("debug", 15.0_f64, 150.0_f64);

    println!(
        "[schema_v2_batch_writer_1k_edges_fast] profile={profile} edges={} incidences={} db_bytes={db_bytes} max_db_bytes={MAX_DB_BYTES} elapsed_ms={elapsed_ms:.3} target_ms={target_ms:.3} budget_ms={budget_ms:.3}",
        stats.edges_written, stats.incidences_written
    );

    assert_eq!(stats.edges_written, 1000);
    assert_eq!(stats.incidences_written, 6000);
    assert!(
        db_bytes <= MAX_DB_BYTES,
        "1k-edge Schema v2 DB ({profile}) size {db_bytes} bytes exceeds 30 MB budget ({MAX_DB_BYTES} bytes)"
    );
    assert!(
        elapsed_ms < budget_ms,
        "1k-edge Schema v2 batch ({profile}) took {elapsed_ms:.3} ms (budget {budget_ms:.3} ms, db_bytes={db_bytes})"
    );
    assert!(read_rev_seq(store.conn()).expect("rev_seq") >= 1);
}
