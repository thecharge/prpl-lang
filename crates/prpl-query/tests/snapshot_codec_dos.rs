//! Negative regression tests verifying `.prplg` snapshot decoding rejects crafted
//! section counts before allocating memory (prevents OOM `DoS`).

use prpl_query::sqlite_store::migrations::MigrationRegistry;
use prpl_query::sqlite_store::snapshot::{
    SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_BYTES, SNAPSHOT_MAGIC, SNAPSHOT_SHA256_OFFSET,
    import_snapshot,
};
use prpl_stdlib::pure_modules::compress::gzip_compress;
use prpl_test_support::TempWorkspace;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::io::ErrorKind;

fn build_crafted_snapshot(node_count: u64, edge_count: u64, incidence_count: u64) -> Vec<u8> {
    let mut raw_payload = Vec::with_capacity(24);
    raw_payload.extend_from_slice(&node_count.to_le_bytes());
    raw_payload.extend_from_slice(&edge_count.to_le_bytes());
    raw_payload.extend_from_slice(&incidence_count.to_le_bytes());

    let compressed = gzip_compress(&raw_payload);
    let digest = Sha256::digest(&compressed);

    let mut hdr = [0u8; SNAPSHOT_HEADER_BYTES];
    hdr[0..8].copy_from_slice(SNAPSHOT_MAGIC);
    hdr[8..12].copy_from_slice(&SNAPSHOT_FORMAT_VERSION.to_le_bytes());
    hdr[12..16].copy_from_slice(&1u32.to_le_bytes());
    hdr[16..21].copy_from_slice(b"1.0.0");
    hdr[48..56].copy_from_slice(&node_count.to_le_bytes());
    hdr[56..64].copy_from_slice(&edge_count.to_le_bytes());
    hdr[64..72].copy_from_slice(&incidence_count.to_le_bytes());
    hdr[72..80].copy_from_slice(&(compressed.len() as u64).to_le_bytes());
    hdr[SNAPSHOT_SHA256_OFFSET..SNAPSHOT_HEADER_BYTES].copy_from_slice(&digest);

    let mut out = Vec::with_capacity(SNAPSHOT_HEADER_BYTES + compressed.len());
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&compressed);
    out
}

#[test]
fn crafted_huge_section_counts_fail_cleanly_without_oom() {
    let ws = TempWorkspace::new("prpl-snapshot-codec-dos");
    let registry = MigrationRegistry::default_registry();

    let cases = [
        ("huge_nodes.prplg", u64::MAX, 0, 0),
        ("huge_nodes_i64.prplg", i64::MAX as u64, 0, 0),
        ("huge_edges.prplg", 0, 1_000_000_000, 0),
        ("huge_incidences.prplg", 0, 0, 1_000_000_000),
    ];

    for (name, nodes, edges, incidences) in cases {
        let snap_path = ws.path().join(name);
        std::fs::write(&snap_path, build_crafted_snapshot(nodes, edges, incidences)).unwrap();
        let mut conn = Connection::open_in_memory().unwrap();
        let err = import_snapshot(&mut conn, &snap_path, &registry)
            .expect_err("crafted snapshot with huge section count must return Err");
        assert_eq!(
            err.kind(),
            ErrorKind::InvalidData,
            "case {name}: expected InvalidData, got {err:?}"
        );
    }
}
