//! Integration tests for zero-copy `Blob::reopen` SQ8 vector I/O (`Task 4.4`).

#![forbid(unsafe_code)]

use prpl_constants::graph::{HYPERVEC_DIM, VEC_KIND_FN_STRUCT};
use prpl_query::sqlite_store::{SqliteHyperGraph, load_v1_vector_slab};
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
        Self(std::env::temp_dir().join(format!("prpl_blob_vec_{label}_{}.sqlite", uuid_v7())))
    }
}

impl Drop for TempDbGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

fn synthetic_vector(seed: usize) -> [i8; HYPERVEC_DIM] {
    let mut q = [0i8; HYPERVEC_DIM];
    for (i, slot) in q.iter_mut().enumerate() {
        let rem = i16::try_from((seed.wrapping_mul(31).wrapping_add(i * 7)) % 251).unwrap_or(0);
        *slot = i8::try_from(rem - 125).unwrap_or(0);
    }
    q
}

#[test]
fn blob_vectors_v2_round_trip_and_v1_parity() {
    let guard = TempDbGuard::new("roundtrip");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");

    let mut records = Vec::new();
    for i in 0..128usize {
        records.push(NodeVectorRecord {
            node_key: format!("fn:crates/m/src/lib.rs::f_{i}"),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: synthetic_vector(i),
            body_t2_hash: format!("t2_{i:04}"),
        });
    }

    let rowids = store
        .write_vectors_blob(&records)
        .expect("write_vectors_blob");
    assert_eq!(rowids.len(), records.len());

    let slab = store
        .load_fn_vector_slab(VEC_KIND_FN_STRUCT)
        .expect("load_fn_vector_slab");
    assert_eq!(slab.len(), records.len());
    for (idx, rec) in records.iter().enumerate() {
        assert_eq!(slab.node_keys[idx], rec.node_key);
        assert_eq!(slab.body_t2_hashes[idx], rec.body_t2_hash);
        assert_eq!(slab.vector_at(idx), Some(&rec.qvec));
    }

    // Verify v1 Blob::reopen loader parity too.
    store.flush_vectors(&records).expect("flush v1 vectors");
    let v1_slab = load_v1_vector_slab(store.conn(), VEC_KIND_FN_STRUCT).expect("load v1 slab");
    assert_eq!(v1_slab.len(), records.len());
    assert_eq!(v1_slab.data, slab.data);
}

#[test]
fn blob_vectors_19k_load_throughput() {
    let guard = TempDbGuard::new("bench19k");
    let mut store = SqliteHyperGraph::open(&guard.0).expect("open store");

    let count = 19_200usize;
    let mut records = Vec::with_capacity(count);
    for i in 0..count {
        records.push(NodeVectorRecord {
            node_key: format!("fn:crates/bench/src/f_{}.rs::fn_{i}", i / 100),
            vec_kind: VEC_KIND_FN_STRUCT.to_string(),
            qvec: synthetic_vector(i),
            body_t2_hash: format!("h{i:06x}"),
        });
    }
    store
        .write_vectors_blob(&records)
        .expect("seed 19.2k vectors");

    let start = Instant::now();
    let slab = store
        .load_fn_vector_slab(VEC_KIND_FN_STRUCT)
        .expect("load 19.2k slab");
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let db_bytes = db_total_bytes(&guard.0);
    #[cfg(not(debug_assertions))]
    let (profile, target_ms, budget_ms) = ("release", 4.0_f64, 4.0_f64);
    #[cfg(debug_assertions)]
    let (profile, target_ms, budget_ms) = ("debug", 4.0_f64, 150.0_f64);

    println!(
        "[blob_vectors_19k_load_throughput] profile={profile} vectors={} dim={HYPERVEC_DIM} db_bytes={db_bytes} max_db_bytes={MAX_DB_BYTES} elapsed_ms={elapsed_ms:.3} target_ms={target_ms:.3} budget_ms={budget_ms:.3}",
        slab.len()
    );

    assert_eq!(slab.len(), count);
    assert_eq!(slab.vector_at(0), Some(&records[0].qvec));
    assert_eq!(slab.vector_at(count - 1), Some(&records[count - 1].qvec));
    assert!(
        db_bytes <= MAX_DB_BYTES,
        "19.2k vector DB ({profile}) size {db_bytes} bytes exceeds 30 MB budget ({MAX_DB_BYTES} bytes)"
    );
    assert!(
        elapsed_ms < budget_ms,
        "load_fn_vector_slab ({profile}) on {count} vectors took {elapsed_ms:.3} ms (budget {budget_ms:.3} ms, db_bytes={db_bytes})"
    );
}
