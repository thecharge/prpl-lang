//! Integration tests for `O(|delta|)` WAL/Session hook incremental CSR synchronization (`Task 4.3`).

#![forbid(unsafe_code)]

use prpl_constants::graph::{EDGE_IDX_DEP, EDGE_IDX_FILE};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::sqlite_store::{SqliteHyperGraph, WalCsrSync};
use prpl_query::uuid_v7;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn db_total_bytes(path: &Path) -> u64 {
    let main = std::fs::metadata(path).map_or(0, |m| m.len());
    let wal = std::fs::metadata(format!("{}-wal", path.display())).map_or(0, |m| m.len());
    main.saturating_add(wal)
}

struct TempDbGuard(PathBuf);

impl TempDbGuard {
    fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!("prpl_wal_sync_{label}_{}.sqlite", uuid_v7())))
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
fn wal_sync_bit_exact_csr_parity_on_insert_delete_and_rollback() {
    let guard = TempDbGuard::new("parity");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    store
        .record_edges_batch(&[
            (
                &[
                    EDGE_IDX_FILE,
                    "file:crates/core/src/lib.rs",
                    "lang:rust",
                    "crate:core",
                    "file_sha:111",
                ],
                1,
                0,
            ),
            (&[EDGE_IDX_DEP, "crate:mid", "crate:core"], 1, 0),
        ])
        .expect("seed base graph");

    let mut csr = PackedCsrGraph::from_sqlite(&store).expect("initial CSR");
    let sync = WalCsrSync::attach(&mut store).expect("attach WAL hooks");

    // 1. Committed insert: crate:top -> crate:mid
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:top", "crate:mid"], 1, 0)
        .expect("insert edge");
    let stats_add = sync.sync_csr(&store, &mut csr).expect("sync insert");
    assert_eq!(stats_add.edges_added, 1);
    assert!(stats_add.wal_commits >= 1);

    let changed = vec!["file:crates/core/src/lib.rs".to_string()];
    let got_after_add = sync
        .query_affected_warm(&store, &mut csr, &changed)
        .expect("warm query after add");
    let ref_after_add = store
        .query_affected_sqlite_ref(&changed)
        .expect("ref query after add");
    assert_eq!(got_after_add, ref_after_add);
    assert_eq!(got_after_add, vec!["crate:core", "crate:mid", "crate:top"]);

    // 2. Rolled-back transaction must NOT leak into SQLite or CSR.
    {
        let tx = store.conn_mut().transaction().expect("begin tx");
        tx.execute(
            "INSERT INTO edges(id, samples, total_ns) VALUES(?1, 1, 0)",
            rusqlite::params![uuid_v7()],
        )
        .expect("stage insert");
        tx.rollback().expect("rollback tx");
    }
    assert!(sync.rollback_count() >= 1);
    let stats_rb = sync
        .sync_csr(&store, &mut csr)
        .expect("sync after rollback");
    assert_eq!(stats_rb.edges_added, 0);
    assert_eq!(stats_rb.edges_deleted, 0);
    assert_eq!(
        SqliteHyperGraph::query_affected_with_csr(&csr, &changed),
        ref_after_add
    );

    // 3. Committed delete: remove idx:dep edges and verify CSR parity drops crate:mid/crate:top.
    store
        .delete_edges_by_kind(EDGE_IDX_DEP)
        .expect("delete dep edges");
    let stats_del = sync.sync_csr(&store, &mut csr).expect("sync delete");
    assert_eq!(stats_del.edges_deleted, 2);

    let got_after_del = SqliteHyperGraph::query_affected_with_csr(&csr, &changed);
    let ref_after_del = store
        .query_affected_sqlite_ref(&changed)
        .expect("ref query after del");
    assert_eq!(got_after_del, ref_after_del);
    assert_eq!(got_after_del, vec!["crate:core"]);

    WalCsrSync::detach(&mut store).expect("detach hooks");
}

#[test]
fn wal_sync_warm_query_affected_sub_millisecond() {
    let guard = TempDbGuard::new("warm_perf");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
    let mut batch_edges = Vec::new();
    batch_edges.push(vec![
        EDGE_IDX_FILE.to_string(),
        "file:crates/c0/src/lib.rs".to_string(),
        "lang:rust".to_string(),
        "crate:c0".to_string(),
        "file_sha:000".to_string(),
    ]);
    for i in 1..64usize {
        batch_edges.push(vec![
            EDGE_IDX_DEP.to_string(),
            format!("crate:c{i}"),
            format!("crate:c{}", i - 1),
        ]);
    }
    let mut writer = store.batch_writer().expect("writer");
    for edge in &batch_edges {
        let refs: Vec<&str> = edge.iter().map(String::as_str).collect();
        writer.queue_edge(&refs, 1, 0);
    }
    writer.flush().expect("flush");

    let mut csr = PackedCsrGraph::from_sqlite(&store).expect("initial CSR");
    let sync = WalCsrSync::attach(&mut store).expect("attach hooks");
    let changed = vec!["file:crates/c0/src/lib.rs".to_string()];

    // Warm up once, then measure warm query_affected latency.
    let first = sync
        .query_affected_warm(&store, &mut csr, &changed)
        .expect("warmup");
    assert_eq!(first.len(), 64);

    let start = Instant::now();
    let res = sync
        .query_affected_warm(&store, &mut csr, &changed)
        .expect("warm query");
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let db_bytes = db_total_bytes(&guard.0);
    #[cfg(not(debug_assertions))]
    let (profile, budget_ms) = ("release", 0.5_f64);
    #[cfg(debug_assertions)]
    let (profile, budget_ms) = ("debug", 2.0_f64);

    println!(
        "[wal_sync_warm_query_affected_sub_millisecond] profile={profile} edges={} affected={} db_bytes={db_bytes} elapsed_ms={elapsed_ms:.3} budget_ms={budget_ms:.3}",
        batch_edges.len(),
        res.len()
    );

    assert_eq!(res.len(), 64);
    assert!(
        elapsed_ms < budget_ms,
        "warm query_affected ({profile}) took {elapsed_ms:.3} ms (budget {budget_ms:.3} ms, db_bytes={db_bytes})"
    );
}
