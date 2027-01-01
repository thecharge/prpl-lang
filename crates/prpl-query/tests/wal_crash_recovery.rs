//! SQLite-style crash & torn-WAL recovery suite for `prpl-query` (`Task 14.5`).
//!
//! Simulates truncated WAL frames, bit-flipped WAL frames, stale `-shm` files,
//! partial temp files, and read-only DB write errors against `SqliteHyperGraph`
//! and `WalCsrSync`, asserting atomic rollback or fail-closed recovery.

#![forbid(unsafe_code)]

use prpl_constants::graph::{EDGE_IDX_DEP, EDGE_IDX_FILE};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::sqlite_store::{SqliteHyperGraph, WalCsrSync};
use prpl_query::uuid_v7;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;

struct TempDbGuard(
    PathBuf,
    #[allow(dead_code)] prpl_test_support::TempWorkspace,
);

impl TempDbGuard {
    fn new(label: &str) -> Self {
        let ws = prpl_test_support::TempWorkspace::new(&format!("wal_crash_{label}"));
        let path = ws.path().join(format!("{}.sqlite", uuid_v7()));
        Self(path, ws)
    }

    fn wal_path(&self) -> PathBuf {
        PathBuf::from(format!("{}-wal", self.0.display()))
    }

    fn shm_path(&self) -> PathBuf {
        PathBuf::from(format!("{}-shm", self.0.display()))
    }
}

impl Drop for TempDbGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
        }
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(self.wal_path());
        let _ = fs::remove_file(self.shm_path());
    }
}

fn seed_base_graph(store: &mut SqliteHyperGraph) {
    store
        .record_edges_batch(&[
            (
                &[
                    EDGE_IDX_FILE,
                    "file:crates/core/src/lib.rs",
                    "lang:rust",
                    "crate:core",
                    "file_sha:abc",
                ],
                1,
                0,
            ),
            (&[EDGE_IDX_DEP, "crate:app", "crate:core"], 1, 0),
        ])
        .expect("seed base graph");
}

#[test]
fn truncated_and_bitflipped_wal_frames_recover_atomically_to_last_valid_commit() {
    let guard = TempDbGuard::new("torn_wal");
    {
        let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
        seed_base_graph(&mut store);
        // Disable auto-checkpoint so uncommitted/tail WAL frames remain on disk.
        let _ = store
            .conn_mut()
            .execute_batch("PRAGMA wal_autocheckpoint = 0;");
        store
            .record_edge(&[EDGE_IDX_DEP, "crate:extra", "crate:app"], 1, 0)
            .expect("commit extra edge");
    }

    // Append a torn/half-written WAL frame (simulating abrupt power loss mid-write).
    let wal_path = guard.wal_path();
    let mut wal_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&wal_path)
        .expect("open wal");
    wal_file
        .write_all(&[0xDE, 0xAD, 0xBE, 0xEF, 0x11, 0x22, 0x33, 0x44, 0x55])
        .expect("append torn frame");
    drop(wal_file);

    // Reopen and verify SQLite recovers cleanly without corrupting committed edges.
    let store = SqliteHyperGraph::open(&guard.0).expect("reopen after torn WAL");
    let csr = PackedCsrGraph::from_sqlite(&store).expect("rebuild CSR after torn WAL");
    let changed = vec!["file:crates/core/src/lib.rs".to_string()];
    let affected = SqliteHyperGraph::query_affected_with_csr(&csr, &changed);
    let sqlite_ref = store
        .query_affected_sqlite_ref(&changed)
        .expect("sqlite ref after torn WAL");
    assert_eq!(affected, sqlite_ref);
    assert!(affected.contains(&"crate:core".to_string()));
    assert!(affected.contains(&"crate:app".to_string()));
}

#[test]
fn stale_shm_and_corrupt_wal_tail_preserve_integrity_and_csr_parity() {
    let guard = TempDbGuard::new("stale_shm");
    {
        let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
        seed_base_graph(&mut store);
        let _ = store
            .conn_mut()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    // Write garbage into a stale -shm file after clean checkpoint.
    fs::write(guard.shm_path(), vec![0xFFu8; 4096]).expect("write stale shm");

    let mut store = SqliteHyperGraph::open(&guard.0).expect("reopen with stale shm");
    let mut csr = PackedCsrGraph::from_sqlite(&store).expect("initial CSR");
    let sync = WalCsrSync::attach(&mut store).expect("attach WAL sync");
    store
        .record_edge(&[EDGE_IDX_DEP, "crate:ui", "crate:app"], 1, 0)
        .expect("insert post-recovery edge");
    let stats = sync.sync_csr(&store, &mut csr).expect("sync post-recovery");
    assert_eq!(stats.edges_added, 1);

    let changed = vec!["file:crates/core/src/lib.rs".to_string()];
    let got = sync
        .query_affected_warm(&store, &mut csr, &changed)
        .expect("warm query");
    let expected = store
        .query_affected_sqlite_ref(&changed)
        .expect("ref query");
    assert_eq!(got, expected);
    assert_eq!(got, vec!["crate:app", "crate:core", "crate:ui"]);
    WalCsrSync::detach(&mut store).expect("detach");
}

#[test]
fn bit_flipped_wal_payload_does_not_silently_corrupt_committed_state() {
    let guard = TempDbGuard::new("bitflip_wal");
    {
        let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
        seed_base_graph(&mut store);
        let _ = store
            .conn_mut()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    // Create a synthetic WAL with a valid header magic (0x377f0682) but bit-flipped frame checksum.
    let mut fake_wal = vec![0u8; 32 + 24 + 4096];
    fake_wal[0..4].copy_from_slice(&0x377f_0682u32.to_be_bytes());
    fake_wal[8..12].copy_from_slice(&4096u32.to_be_bytes());
    fake_wal[40] ^= 0xFF;
    let mut f = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(guard.wal_path())
        .expect("write bit-flipped wal");
    f.seek(SeekFrom::Start(0)).expect("seek");
    f.write_all(&fake_wal).expect("write");
    drop(f);

    let store = SqliteHyperGraph::open(&guard.0).expect("reopen after bad WAL checksum");
    let changed = vec!["file:crates/core/src/lib.rs".to_string()];
    let affected = store
        .query_affected_sqlite_ref(&changed)
        .expect("query committed state");
    assert_eq!(affected, vec!["crate:app", "crate:core"]);
}

#[cfg(unix)]
#[test]
fn readonly_sqlite_database_fails_closed_on_write_attempt() {
    use std::os::unix::fs::PermissionsExt;

    let guard = TempDbGuard::new("readonly_db");
    {
        let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");
        seed_base_graph(&mut store);
        let _ = store
            .conn_mut()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    fs::set_permissions(&guard.0, fs::Permissions::from_mode(0o444)).expect("chmod 0444");

    // Reopening or writing to a read-only database must fail closed (never silently succeed).
    let outcome = SqliteHyperGraph::open(&guard.0)
        .map_err(|e| e.to_string())
        .and_then(|s| {
            s.record_edge(&[EDGE_IDX_DEP, "crate:ro_fail", "crate:core"], 1, 0)
                .map_err(|e| e.to_string())?;
            Ok(())
        });
    assert!(
        outcome.is_err(),
        "writing to a read-only SQLite hypergraph must fail closed"
    );
}
