//! Table-driven unit and integration tests for versioned graph-to-graph migrations
//! and compact portable `.prplg` snapshots.

use prpl_query::sqlite_store::migrations::{
    BASE_GRAPH_SCHEMA_VERSION, CURRENT_GRAPH_SCHEMA_VERSION, CURRENT_PRPL_LANG_VERSION,
    GraphMigration, MIGRATION_V1_NAME, MIGRATION_V2_NAME, MigrationBackend, MigrationPolicy,
    MigrationRegistry, read_user_version, run_migrations, run_migrations_on_backend,
};
use prpl_query::sqlite_store::snapshot::{
    DEFAULT_COMPRESSION_LEVEL, GraphSnapshotBackend, GraphSnapshotData, GraphSnapshotReader,
    SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_BYTES, SNAPSHOT_SHA256_OFFSET, SnapshotConfig,
    export_snapshot, export_snapshot_from_backend, import_snapshot, import_snapshot_into_backend,
    inspect_snapshot,
};
use prpl_query::uuid_v7;
use rusqlite::{Connection, params};
use std::path::PathBuf;

const FUTURE_SCHEMA_VERSION: u32 = 99;
const MAGIC_BYTE_INDEX: usize = 0;
const FORMAT_VER_BYTE_INDEX: usize = 8;
const SCHEMA_VER_BYTE_INDEX: usize = 12;
const CHECKSUM_BYTE_INDEX: usize = SNAPSHOT_SHA256_OFFSET;

const SQL_SEED_V1_SCHEMA: &str = "\
CREATE TABLE nodes (id TEXT PRIMARY KEY, key BLOB UNIQUE NOT NULL);
CREATE TABLE edges (id TEXT PRIMARY KEY, samples INTEGER NOT NULL, total_ns INTEGER NOT NULL);
CREATE TABLE incidence (edge_id TEXT NOT NULL, node_id TEXT NOT NULL, position INTEGER NOT NULL, PRIMARY KEY (edge_id, position));
CREATE INDEX incidence_by_node ON incidence(node_id);
CREATE TABLE node_vectors (node_id TEXT NOT NULL, vec_kind TEXT NOT NULL, dim INTEGER NOT NULL, qvec BLOB NOT NULL, body_t2_hash TEXT NOT NULL DEFAULT '', PRIMARY KEY (node_id, vec_kind));
CREATE TABLE graph_snapshots (snap_id TEXT PRIMARY KEY, created_at TEXT NOT NULL, edges_json TEXT NOT NULL, vectors_json TEXT NOT NULL);
PRAGMA user_version = 1;";

const SQL_COUNT_NODES: &str = "SELECT COUNT(*) FROM nodes";
const SQL_COUNT_EDGES: &str = "SELECT COUNT(*) FROM edges";
const SQL_COUNT_INCIDENCE: &str = "SELECT COUNT(*) FROM incidence";
const SQL_COUNT_LEDGER: &str = "SELECT COUNT(*) FROM graph_migrations";
const SQL_HAS_INDEX: &str = "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1";

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

fn temp_path(label: &str, ext: &str) -> TempFileGuard {
    TempFileGuard(std::env::temp_dir().join(format!("prpl_mig_{label}_{}.{ext}", uuid_v7())))
}

fn seed_sample_graph(conn: &Connection) {
    let nodes = [
        (
            "01900000-0000-7000-8000-000000000001",
            b"file:src/main.prpl".as_slice(),
        ),
        (
            "01900000-0000-7000-8000-000000000002",
            b"fn:main".as_slice(),
        ),
        (
            "01900000-0000-7000-8000-000000000003",
            b"fn:helper".as_slice(),
        ),
    ];
    for (id, key) in nodes {
        conn.execute(
            "INSERT INTO nodes(id, key) VALUES(?1, ?2)",
            params![id, key],
        )
        .unwrap();
    }
    let edges = [
        ("01900000-0000-7000-8000-000000000101", 3_i64, 1_200_i64),
        ("01900000-0000-7000-8000-000000000102", 7_i64, 4_500_i64),
    ];
    for (id, samples, total_ns) in edges {
        conn.execute(
            "INSERT INTO edges(id, samples, total_ns) VALUES(?1, ?2, ?3)",
            params![id, samples, total_ns],
        )
        .unwrap();
    }
    let incs = [
        (edges[0].0, nodes[0].0, 0_i64),
        (edges[0].0, nodes[1].0, 1_i64),
        (edges[1].0, nodes[1].0, 0_i64),
        (edges[1].0, nodes[2].0, 1_i64),
    ];
    for (eid, nid, pos) in incs {
        conn.execute(
            "INSERT INTO incidence(edge_id, node_id, position) VALUES(?1, ?2, ?3)",
            params![eid, nid, pos],
        )
        .unwrap();
    }
}

fn graph_counts(conn: &Connection) -> (i64, i64, i64) {
    let n: i64 = conn.query_row(SQL_COUNT_NODES, [], |r| r.get(0)).unwrap();
    let e: i64 = conn.query_row(SQL_COUNT_EDGES, [], |r| r.get(0)).unwrap();
    let i: i64 = conn
        .query_row(SQL_COUNT_INCIDENCE, [], |r| r.get(0))
        .unwrap();
    (n, e, i)
}

fn has_index(conn: &Connection, name: &str) -> bool {
    let count: i64 = conn
        .query_row(SQL_HAS_INDEX, params![name], |r| r.get(0))
        .unwrap();
    count == 1
}

#[test]
fn migration_v0_clean_sheet_and_idempotence() {
    let db = temp_path("v0_clean", "sqlite");
    let mut conn = Connection::open(&db.0).unwrap();
    let reg = MigrationRegistry::default_registry();

    let first = run_migrations(&mut conn, &reg).unwrap();
    assert_eq!(first.from_version, 0);
    assert_eq!(first.to_version, CURRENT_GRAPH_SCHEMA_VERSION);
    assert!(first.clean_sheet);
    assert_eq!(first.applied, vec![MIGRATION_V1_NAME, MIGRATION_V2_NAME]);
    assert_eq!(
        read_user_version(&conn).unwrap(),
        CURRENT_GRAPH_SCHEMA_VERSION
    );
    assert!(has_index(&conn, "idx_node_vectors_kind_node"));
    assert!(!has_index(&conn, "incidence_by_node"));

    let ledger_rows: i64 = conn.query_row(SQL_COUNT_LEDGER, [], |r| r.get(0)).unwrap();
    assert_eq!(ledger_rows, 2);
    assert_v1_ledger_entry(&conn);

    // Second run must be an O(1) idempotent no-op.
    let second = run_migrations(&mut conn, &reg).unwrap();
    assert_eq!(second.from_version, CURRENT_GRAPH_SCHEMA_VERSION);
    assert_eq!(second.to_version, CURRENT_GRAPH_SCHEMA_VERSION);
    assert!(!second.clean_sheet);
    assert!(second.applied.is_empty());
}

fn assert_v1_ledger_entry(conn: &Connection) {
    let (v1_lang, v1_ns, v1_sha): (String, i64, String) = conn
        .query_row(
            "SELECT lang_version, applied_at_ns, schema_sha256 FROM graph_migrations WHERE version = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(v1_lang, CURRENT_PRPL_LANG_VERSION);
    assert!(v1_ns > 0);
    assert_eq!(v1_sha.len(), 64);
    assert_ne!(
        v1_sha,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn migration_v1_inplace_preserves_data_and_matches_clean_sheet() {
    let db = temp_path("v1_inplace", "sqlite");
    let mut conn = Connection::open(&db.0).unwrap();
    conn.execute_batch(SQL_SEED_V1_SCHEMA).unwrap();
    seed_sample_graph(&conn);
    assert!(has_index(&conn, "incidence_by_node"));

    let reg = MigrationRegistry::default_registry();
    let rep = run_migrations(&mut conn, &reg).unwrap();
    assert_eq!(rep.from_version, BASE_GRAPH_SCHEMA_VERSION);
    assert_eq!(rep.to_version, CURRENT_GRAPH_SCHEMA_VERSION);
    assert!(!rep.clean_sheet);
    assert_eq!(rep.applied, vec![MIGRATION_V2_NAME]);
    assert_eq!(graph_counts(&conn), (3, 2, 4));
    assert!(!has_index(&conn, "incidence_by_node"));
    assert!(has_index(&conn, "incidence_by_node_pos"));
    assert!(has_index(&conn, "idx_node_vectors_kind_node"));
}

#[test]
fn migration_rejects_future_schema_version_fail_closed() {
    let db = temp_path("future_ver", "sqlite");
    let mut conn = Connection::open(&db.0).unwrap();
    conn.execute_batch(&format!("PRAGMA user_version = {FUTURE_SCHEMA_VERSION};"))
        .unwrap();
    let reg = MigrationRegistry::default_registry();
    let err = run_migrations(&mut conn, &reg).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(read_user_version(&conn).unwrap(), FUTURE_SCHEMA_VERSION);
}

#[test]
fn snapshot_export_import_bit_parity_and_deterministic_reproducibility() {
    let src_db = temp_path("snap_src", "sqlite");
    let dst_db = temp_path("snap_dst", "sqlite");
    let snap_a = temp_path("snap_a", "prplg");
    let snap_b = temp_path("snap_b", "prplg");
    let reg = MigrationRegistry::default_registry();

    let mut src = Connection::open(&src_db.0).unwrap();
    run_migrations(&mut src, &reg).unwrap();
    seed_sample_graph(&src);

    let meta_a = export_snapshot(&src, &snap_a.0).unwrap();
    let meta_b = export_snapshot(&src, &snap_b.0).unwrap();
    assert_eq!(meta_a, meta_b);
    assert_eq!(meta_a.format_version, SNAPSHOT_FORMAT_VERSION);
    assert_eq!(meta_a.schema_version, CURRENT_GRAPH_SCHEMA_VERSION);
    assert_eq!(meta_a.sha256_hex.len(), 64);
    assert_ne!(meta_a.sha256_hex, "0".repeat(64));
    assert_eq!(
        (meta_a.node_count, meta_a.edge_count, meta_a.incidence_count),
        (3, 2, 4)
    );
    assert_eq!(
        std::fs::read(&snap_a.0).unwrap(),
        std::fs::read(&snap_b.0).unwrap()
    );

    let inspected = inspect_snapshot(&snap_a.0).unwrap();
    assert_eq!(inspected, meta_a);

    let mut dst = Connection::open(&dst_db.0).unwrap();
    let imported = import_snapshot(&mut dst, &snap_a.0, &reg).unwrap();
    assert_eq!(imported, meta_a);
    assert_eq!(graph_counts(&dst), (3, 2, 4));
    assert_eq!(
        read_user_version(&dst).unwrap(),
        CURRENT_GRAPH_SCHEMA_VERSION
    );
}

#[test]
fn snapshot_tamper_and_future_version_table_driven_fail_closed() {
    let src_db = temp_path("tamper_src", "sqlite");
    let dst_db = temp_path("tamper_dst", "sqlite");
    let valid_snap = temp_path("tamper_valid", "prplg");
    let reg = MigrationRegistry::default_registry();

    let mut src = Connection::open(&src_db.0).unwrap();
    run_migrations(&mut src, &reg).unwrap();
    seed_sample_graph(&src);
    export_snapshot(&src, &valid_snap.0).unwrap();
    let original = std::fs::read(&valid_snap.0).unwrap();

    let cases: &[(&str, usize, u8)] = &[
        ("bad_magic", MAGIC_BYTE_INDEX, 0xFF),
        ("bad_format_version", FORMAT_VER_BYTE_INDEX, 99),
        ("future_schema_version", SCHEMA_VER_BYTE_INDEX, 99),
        ("bad_checksum", CHECKSUM_BYTE_INDEX, 0xAA),
        ("bad_payload", SNAPSHOT_HEADER_BYTES, 0x55),
    ];

    let mut dst = Connection::open(&dst_db.0).unwrap();
    run_migrations(&mut dst, &reg).unwrap();
    assert_eq!(graph_counts(&dst), (0, 0, 0));

    for &(label, offset, xor_mask) in cases {
        let mut mutated = original.clone();
        mutated[offset] ^= xor_mask;
        let bad_snap = temp_path(label, "prplg");
        std::fs::write(&bad_snap.0, &mutated).unwrap();
        let err = import_snapshot(&mut dst, &bad_snap.0, &reg).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "case={label}");
        assert_eq!(
            graph_counts(&dst),
            (0, 0, 0),
            "destination DB mutated on failed case={label}"
        );
    }
}

#[test]
fn snapshot_cross_version_v1_import_triggers_automatic_migration() {
    let v1_db = temp_path("xver_v1", "sqlite");
    let dst_db = temp_path("xver_dst", "sqlite");
    let v1_snap = temp_path("xver_v1_snap", "prplg");
    let reg = MigrationRegistry::default_registry();

    let v1_conn = Connection::open(&v1_db.0).unwrap();
    v1_conn.execute_batch(SQL_SEED_V1_SCHEMA).unwrap();
    seed_sample_graph(&v1_conn);

    let exported = export_snapshot(&v1_conn, &v1_snap.0).unwrap();
    assert_eq!(exported.schema_version, BASE_GRAPH_SCHEMA_VERSION);

    let mut dst = Connection::open(&dst_db.0).unwrap();
    let imported = import_snapshot(&mut dst, &v1_snap.0, &reg).unwrap();
    assert_eq!(imported.schema_version, BASE_GRAPH_SCHEMA_VERSION);
    assert_eq!(
        read_user_version(&dst).unwrap(),
        CURRENT_GRAPH_SCHEMA_VERSION
    );
    assert_eq!(graph_counts(&dst), (3, 2, 4));
    assert!(has_index(&dst, "idx_node_vectors_kind_node"));
    assert!(!has_index(&dst, "incidence_by_node"));
}

#[test]
fn migration_policy_and_snapshot_config_toml_deserialization() {
    let default_policy = MigrationPolicy::from_toml_str("").unwrap();
    assert_eq!(default_policy, MigrationPolicy::default());

    let custom_policy = MigrationPolicy::from_toml_str(
        "fail_on_future_version = false\nrecord_audit_ledger = false\n",
    )
    .unwrap();
    assert!(!custom_policy.fail_on_future_version);
    assert!(!custom_policy.record_audit_ledger);

    let default_cfg = SnapshotConfig::from_toml_str("").unwrap();
    assert_eq!(default_cfg, SnapshotConfig::default());
    assert_eq!(default_cfg.compression_level, DEFAULT_COMPRESSION_LEVEL);

    let custom_cfg = SnapshotConfig::from_toml_str(
        "compression_level = 9\nverify_checksum = true\nauto_migrate_on_import = false\n",
    )
    .unwrap();
    assert_eq!(custom_cfg.compression_level, 9);
    assert!(custom_cfg.verify_checksum);
    assert!(!custom_cfg.auto_migrate_on_import);
}

struct InMemoryBackend {
    version: u32,
    applied_versions: Vec<(u32, String)>,
    data: GraphSnapshotData,
}

impl MigrationBackend for InMemoryBackend {
    fn schema_version(&self) -> std::io::Result<u32> {
        Ok(self.version)
    }

    fn apply_atomic(
        &mut self,
        migration: &dyn GraphMigration,
        _record_ledger: bool,
    ) -> std::io::Result<()> {
        self.version = migration.version();
        self.data.schema_version = migration.version();
        self.applied_versions
            .push((migration.version(), migration.lang_version().to_string()));
        Ok(())
    }
}

impl GraphSnapshotReader for InMemoryBackend {
    fn read_snapshot_data(&self) -> std::io::Result<GraphSnapshotData> {
        Ok(self.data.clone())
    }
}

impl GraphSnapshotBackend for InMemoryBackend {
    fn write_snapshot_data_atomic(&mut self, data: &GraphSnapshotData) -> std::io::Result<()> {
        self.version = data.schema_version;
        self.data = data.clone();
        Ok(())
    }
}

#[test]
fn backend_agnostic_in_memory_rolling_migration_and_snapshot_roundtrip() {
    let snap = temp_path("inmem_roundtrip", "prplg");
    let reg = MigrationRegistry::default_registry();
    let cfg = SnapshotConfig::default();

    let mut src = InMemoryBackend {
        version: BASE_GRAPH_SCHEMA_VERSION,
        applied_versions: Vec::new(),
        data: GraphSnapshotData {
            schema_version: BASE_GRAPH_SCHEMA_VERSION,
            lang_version: CURRENT_PRPL_LANG_VERSION.to_string(),
            nodes: vec![("n1".to_string(), b"file:a.prpl".to_vec())],
            edges: vec![("e1".to_string(), 2, 500)],
            incidences: vec![("e1".to_string(), "n1".to_string(), 0)],
        },
    };
    let meta = export_snapshot_from_backend(&src, &snap.0, &cfg).unwrap();
    assert_eq!(meta.lang_version, CURRENT_PRPL_LANG_VERSION);

    let mut dst = InMemoryBackend {
        version: 0,
        applied_versions: Vec::new(),
        data: GraphSnapshotData {
            schema_version: 0,
            lang_version: String::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            incidences: Vec::new(),
        },
    };
    import_snapshot_into_backend(&mut dst, &snap.0, &reg, &cfg).unwrap();
    assert_eq!(dst.version, CURRENT_GRAPH_SCHEMA_VERSION);
    assert_eq!(dst.data.nodes, src.data.nodes);
    assert_eq!(dst.applied_versions.len(), 1);
    assert_eq!(dst.applied_versions[0].1, CURRENT_PRPL_LANG_VERSION);

    // Rolling migration on backend is idempotent.
    let rep = run_migrations_on_backend(&mut src, &reg, &MigrationPolicy::default()).unwrap();
    assert_eq!(rep.to_version, CURRENT_GRAPH_SCHEMA_VERSION);
    assert_eq!(rep.lang_version, CURRENT_PRPL_LANG_VERSION);
}

#[test]
fn snapshot_path_helpers_migrate_db_at_and_overwrite_existing_db() {
    let base = std::env::temp_dir().join(format!("prpl_path_helpers_{}", uuid_v7()));
    let src_db = base.join("nested_a/src.sqlite");
    let dst_db = base.join("nested_b/dst.sqlite");
    let snap = base.join("nested_c/graph.prplg");

    let mig = prpl_query::sqlite_store::migrations::migrate_db_at(&src_db).unwrap();
    assert_eq!(mig.to_version, CURRENT_GRAPH_SCHEMA_VERSION);
    let src_conn = Connection::open(&src_db).unwrap();
    seed_sample_graph(&src_conn);
    drop(src_conn);

    let meta = prpl_query::sqlite_store::snapshot::export_snapshot_at(&src_db, &snap).unwrap();
    assert_eq!(
        (meta.node_count, meta.edge_count, meta.incidence_count),
        (3, 2, 4)
    );

    // Import into a brand-new nested destination path.
    let imp = prpl_query::sqlite_store::snapshot::import_snapshot_at(&dst_db, &snap).unwrap();
    assert_eq!(imp, meta);
    let dst_conn = Connection::open(&dst_db).unwrap();
    assert_eq!(graph_counts(&dst_conn), (3, 2, 4));

    // Add an extra node to dst_db and re-import to verify SQL_CLEAR_TABLES wipes stale rows.
    dst_conn
        .execute("INSERT INTO nodes(id, key) VALUES('extra', X'01')", [])
        .unwrap();
    assert_eq!(graph_counts(&dst_conn), (4, 2, 4));
    drop(dst_conn);
    prpl_query::sqlite_store::snapshot::import_snapshot_at(&dst_db, &snap).unwrap();
    let dst_conn = Connection::open(&dst_db).unwrap();
    assert_eq!(graph_counts(&dst_conn), (3, 2, 4));
    drop(dst_conn);

    // Error paths for missing snapshot file and directory-as-db.
    assert!(inspect_snapshot(&base.join("missing.prplg")).is_err());
    assert!(prpl_query::sqlite_store::snapshot::export_snapshot_at(&base, &snap).is_err());
    assert!(prpl_query::sqlite_store::migrations::migrate_db_at(&base).is_err());

    let _ = std::fs::remove_dir_all(&base);
}

fn build_prplg_with_raw_payload(
    schema_version: u32,
    node_count: u64,
    edge_count: u64,
    incidence_count: u64,
    raw_payload: &[u8],
) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let compressed = prpl_stdlib::pure_modules::compress::gzip_compress(raw_payload);
    let sha = Sha256::digest(&compressed);
    let mut hdr = [0u8; SNAPSHOT_HEADER_BYTES];
    hdr[0..8].copy_from_slice(b"PRPLG\0\0\0");
    hdr[8..12].copy_from_slice(&SNAPSHOT_FORMAT_VERSION.to_le_bytes());
    hdr[12..16].copy_from_slice(&schema_version.to_le_bytes());
    hdr[16..20].copy_from_slice(b"1.0\0");
    hdr[48..56].copy_from_slice(&node_count.to_le_bytes());
    hdr[56..64].copy_from_slice(&edge_count.to_le_bytes());
    hdr[64..72].copy_from_slice(&incidence_count.to_le_bytes());
    hdr[72..80].copy_from_slice(&(compressed.len() as u64).to_le_bytes());
    hdr[80..112].copy_from_slice(&sha);
    let mut out = Vec::with_capacity(hdr.len() + compressed.len());
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&compressed);
    out
}

fn empty_in_memory_backend() -> InMemoryBackend {
    InMemoryBackend {
        version: 0,
        applied_versions: Vec::new(),
        data: GraphSnapshotData {
            schema_version: 0,
            lang_version: String::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            incidences: Vec::new(),
        },
    }
}

#[test]
fn snapshot_config_flags_and_header_validation() {
    let reg = MigrationRegistry::default_registry();
    let cfg = SnapshotConfig::default();
    let mut dst = empty_in_memory_backend();
    let v0_src = InMemoryBackend {
        version: 0,
        applied_versions: Vec::new(),
        data: GraphSnapshotData {
            schema_version: 0,
            lang_version: "1.0.0".to_string(),
            nodes: vec![("n1".to_string(), b"k1".to_vec())],
            edges: vec![("e1".to_string(), 1, 2)],
            incidences: vec![("e1".to_string(), "n1".to_string(), 0)],
        },
    };
    let snap_v0 = temp_path("v0_norm", "prplg");
    let meta_v0 = export_snapshot_from_backend(&v0_src, &snap_v0.0, &cfg).unwrap();
    assert_eq!(meta_v0.schema_version, BASE_GRAPH_SCHEMA_VERSION);

    let mut long_lang = v0_src;
    long_lang.data.lang_version = "x".repeat(40);
    assert!(export_snapshot_from_backend(&long_lang, &snap_v0.0, &cfg).is_err());

    let no_mig = SnapshotConfig {
        auto_migrate_on_import: false,
        ..SnapshotConfig::default()
    };
    import_snapshot_into_backend(&mut dst, &snap_v0.0, &reg, &no_mig).unwrap();
    assert_eq!(dst.version, BASE_GRAPH_SCHEMA_VERSION);

    let mut flipped = std::fs::read(&snap_v0.0).unwrap();
    flipped[CHECKSUM_BYTE_INDEX] ^= 0xFF;
    let snap_flip = temp_path("flip_ok", "prplg");
    std::fs::write(&snap_flip.0, &flipped).unwrap();
    let no_ck = SnapshotConfig {
        verify_checksum: false,
        ..SnapshotConfig::default()
    };
    import_snapshot_into_backend(&mut dst, &snap_flip.0, &reg, &no_ck).unwrap();

    let short_snap = temp_path("short", "prplg");
    std::fs::write(&short_snap.0, vec![0u8; SNAPSHOT_HEADER_BYTES - 1]).unwrap();
    assert!(import_snapshot_into_backend(&mut dst, &short_snap.0, &reg, &cfg).is_err());

    let mut bad_utf8 = std::fs::read(&snap_v0.0).unwrap();
    bad_utf8[16] = 0xFF;
    std::fs::write(&short_snap.0, &bad_utf8).unwrap();
    assert!(inspect_snapshot(&short_snap.0).is_err());

    let mut ver0 = std::fs::read(&snap_v0.0).unwrap();
    ver0[12..16].copy_from_slice(&0u32.to_le_bytes());
    std::fs::write(&short_snap.0, &ver0).unwrap();
    assert!(import_snapshot_into_backend(&mut dst, &short_snap.0, &reg, &cfg).is_err());

    let mut extra_byte = std::fs::read(&snap_v0.0).unwrap();
    extra_byte.push(0x00);
    std::fs::write(&short_snap.0, &extra_byte).unwrap();
    assert!(import_snapshot_into_backend(&mut dst, &short_snap.0, &reg, &cfg).is_err());
}

#[test]
fn snapshot_payload_truncation_and_count_mismatch() {
    let reg = MigrationRegistry::default_registry();
    let cfg = SnapshotConfig::default();
    let mut dst = empty_in_memory_backend();
    let src = InMemoryBackend {
        version: 1,
        applied_versions: Vec::new(),
        data: GraphSnapshotData {
            schema_version: 1,
            lang_version: "1.0.0".to_string(),
            nodes: vec![("n1".to_string(), b"k1".to_vec())],
            edges: vec![("e1".to_string(), 1, 2)],
            incidences: vec![("e1".to_string(), "n1".to_string(), 0)],
        },
    };
    let snap = temp_path("trunc_src", "prplg");
    export_snapshot_from_backend(&src, &snap.0, &cfg).unwrap();
    let valid_bytes = std::fs::read(&snap.0).unwrap();
    let raw =
        prpl_stdlib::pure_modules::compress::gzip_decompress(&valid_bytes[SNAPSHOT_HEADER_BYTES..])
            .unwrap();
    let bad = temp_path("trunc_bad", "prplg");
    for cut in 0..raw.len() {
        let trunc = build_prplg_with_raw_payload(2, 1, 1, 1, &raw[..cut]);
        std::fs::write(&bad.0, &trunc).unwrap();
        assert!(
            import_snapshot_into_backend(&mut dst, &bad.0, &reg, &cfg).is_err(),
            "cut={cut} should fail"
        );
    }
    let mut trailing = raw.clone();
    trailing.push(0x42);
    std::fs::write(&bad.0, build_prplg_with_raw_payload(2, 1, 1, 1, &trailing)).unwrap();
    assert!(import_snapshot_into_backend(&mut dst, &bad.0, &reg, &cfg).is_err());

    for (n, e, i) in [(2, 1, 1), (1, 2, 1), (1, 1, 2)] {
        std::fs::write(&bad.0, build_prplg_with_raw_payload(2, n, e, i, &raw)).unwrap();
        assert!(import_snapshot_into_backend(&mut dst, &bad.0, &reg, &cfg).is_err());
    }
    let mut bad_id = raw;
    bad_id[12] = 0xFF;
    std::fs::write(&bad.0, build_prplg_with_raw_payload(2, 1, 1, 1, &bad_id)).unwrap();
    assert!(import_snapshot_into_backend(&mut dst, &bad.0, &reg, &cfg).is_err());
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FailPoint {
    None,
    Read,
    Write,
    Version,
    Apply,
}

struct FailingBackend(FailPoint);

impl MigrationBackend for FailingBackend {
    fn schema_version(&self) -> std::io::Result<u32> {
        if self.0 == FailPoint::Version {
            return Err(std::io::Error::other("ver err"));
        }
        Ok(BASE_GRAPH_SCHEMA_VERSION)
    }
    fn apply_atomic(&mut self, _: &dyn GraphMigration, _: bool) -> std::io::Result<()> {
        if self.0 == FailPoint::Apply {
            return Err(std::io::Error::other("apply err"));
        }
        Ok(())
    }
}

impl GraphSnapshotReader for FailingBackend {
    fn read_snapshot_data(&self) -> std::io::Result<GraphSnapshotData> {
        if self.0 == FailPoint::Read {
            return Err(std::io::Error::other("read err"));
        }
        Ok(GraphSnapshotData {
            schema_version: BASE_GRAPH_SCHEMA_VERSION,
            lang_version: CURRENT_PRPL_LANG_VERSION.to_string(),
            nodes: Vec::new(),
            edges: Vec::new(),
            incidences: Vec::new(),
        })
    }
}

impl GraphSnapshotBackend for FailingBackend {
    fn write_snapshot_data_atomic(&mut self, _: &GraphSnapshotData) -> std::io::Result<()> {
        if self.0 == FailPoint::Write {
            return Err(std::io::Error::other("write err"));
        }
        Ok(())
    }
}

struct DummyMigration(u32);
impl GraphMigration for DummyMigration {
    fn version(&self) -> u32 {
        self.0
    }
    fn lang_version(&self) -> &'static str {
        CURRENT_PRPL_LANG_VERSION
    }
    fn kind(&self) -> prpl_query::sqlite_store::migrations::MigrationKind {
        prpl_query::sqlite_store::migrations::MigrationKind::OneOff
    }
    fn name(&self) -> &'static str {
        "dummy"
    }
    fn apply(
        &self,
        _exec: &mut dyn prpl_query::sqlite_store::migrations::MigrationExecutor,
    ) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn migration_registry_policy_and_backend_error_propagation() {
    let mut reg = MigrationRegistry::new();
    assert_eq!(
        reg.register(Box::new(DummyMigration(0)))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
    reg.register(Box::new(DummyMigration(1))).unwrap();
    assert_eq!(
        reg.register(Box::new(DummyMigration(1)))
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::AlreadyExists
    );

    let full_reg = MigrationRegistry::default_registry();
    let cfg = SnapshotConfig::default();
    let snap = temp_path("fail_prop", "prplg");

    let fb_read = FailingBackend(FailPoint::Read);
    assert!(export_snapshot_from_backend(&fb_read, &snap.0, &cfg).is_err());

    let fb_ok = FailingBackend(FailPoint::None);
    export_snapshot_from_backend(&fb_ok, &snap.0, &cfg).unwrap();

    let mut fb_write = FailingBackend(FailPoint::Write);
    assert!(import_snapshot_into_backend(&mut fb_write, &snap.0, &full_reg, &cfg).is_err());

    let mut fb_ver = FailingBackend(FailPoint::Version);
    assert!(
        run_migrations_on_backend(&mut fb_ver, &full_reg, &MigrationPolicy::default()).is_err()
    );

    let mut fb_apply = FailingBackend(FailPoint::Apply);
    assert!(import_snapshot_into_backend(&mut fb_apply, &snap.0, &full_reg, &cfg).is_err());

    // Policy: fail_on_future_version = false & record_audit_ledger = false & negative user_version.
    let db = temp_path("pol_db", "sqlite");
    let mut conn = Connection::open(&db.0).unwrap();
    let no_ledger = MigrationPolicy::default().with_record_audit_ledger(false);
    prpl_query::sqlite_store::migrations::run_migrations_with_policy(
        &mut conn, &full_reg, &no_ledger,
    )
    .unwrap();
    let ledger_rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM graph_migrations", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ledger_rows, 0);

    conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    let allow_future = MigrationPolicy::default().with_fail_on_future_version(false);
    let rep = prpl_query::sqlite_store::migrations::run_migrations_with_policy(
        &mut conn,
        &full_reg,
        &allow_future,
    )
    .unwrap();
    assert_eq!(rep.from_version, 99);
    assert!(rep.applied.is_empty());

    conn.execute_batch("PRAGMA user_version = -1;").unwrap();
    assert!(read_user_version(&conn).is_err());

    // SQLite export error when tables are missing.
    let empty_db = temp_path("empty_err", "sqlite");
    let empty_conn = Connection::open(&empty_db.0).unwrap();
    assert!(export_snapshot(&empty_conn, &snap.0).is_err());
}

#[test]
fn snapshot_sqlite_error_paths_and_boundary_invariants() {
    let reg = MigrationRegistry::default_registry();
    let cfg = SnapshotConfig::default();
    let snap = temp_path("err_snap", "prplg");

    // 32-byte exact lang_version succeeds; v2 import does not re-run migrations.
    let exact_lang = "a".repeat(prpl_query::sqlite_store::snapshot::LANG_VERSION_BYTES);
    let src_v2 = InMemoryBackend {
        version: CURRENT_GRAPH_SCHEMA_VERSION,
        applied_versions: Vec::new(),
        data: GraphSnapshotData {
            schema_version: CURRENT_GRAPH_SCHEMA_VERSION,
            lang_version: exact_lang.clone(),
            nodes: vec![("n1".to_string(), b"k1".to_vec())],
            edges: vec![("e1".to_string(), 1, 2)],
            incidences: vec![("e1".to_string(), "n1".to_string(), 0)],
        },
    };
    export_snapshot_from_backend(&src_v2, &snap.0, &cfg).unwrap();
    assert_eq!(inspect_snapshot(&snap.0).unwrap().lang_version, exact_lang);
    let mut dst_v2 = empty_in_memory_backend();
    import_snapshot_into_backend(&mut dst_v2, &snap.0, &reg, &cfg).unwrap();
    assert!(dst_v2.applied_versions.is_empty());

    // Exact header-length file (112B, 0 payload) fails gzip decompression.
    let hdr_only = temp_path("hdr_only", "prplg");
    let mut hdr_bytes = std::fs::read(&snap.0).unwrap()[..SNAPSHOT_HEADER_BYTES].to_vec();
    hdr_bytes[72..80].copy_from_slice(&0u64.to_le_bytes());
    std::fs::write(&hdr_only.0, &hdr_bytes).unwrap();
    let no_ck = SnapshotConfig {
        verify_checksum: false,
        fail_on_future_version: false,
        auto_migrate_on_import: false,
        ..SnapshotConfig::default()
    };
    assert!(import_snapshot_into_backend(&mut dst_v2, &hdr_only.0, &reg, &no_ck).is_err());

    // Future schema version accepted when fail_on_future_version = false.
    let mut fut_bytes = std::fs::read(&snap.0).unwrap();
    fut_bytes[12..16].copy_from_slice(&FUTURE_SCHEMA_VERSION.to_le_bytes());
    std::fs::write(&hdr_only.0, &fut_bytes).unwrap();
    import_snapshot_into_backend(&mut dst_v2, &hdr_only.0, &reg, &no_ck).unwrap();

    // Header payload_len mismatch fails even when verify_checksum = false.
    let mut bad_len = std::fs::read(&snap.0).unwrap();
    bad_len[72..80].copy_from_slice(&0u64.to_le_bytes());
    std::fs::write(&hdr_only.0, &bad_len).unwrap();
    assert!(import_snapshot_into_backend(&mut dst_v2, &hdr_only.0, &reg, &no_ck).is_err());

    // Missing file on import, short file on inspect, directory path on export.
    let missing = temp_path("no_such_file", "prplg");
    assert!(import_snapshot_into_backend(&mut dst_v2, &missing.0, &reg, &cfg).is_err());
    std::fs::write(&hdr_only.0, b"tiny").unwrap();
    assert!(inspect_snapshot(&hdr_only.0).is_err());
    assert!(export_snapshot_from_backend(&src_v2, std::env::temp_dir().as_path(), &cfg).is_err());
}

#[test]
fn sqlite_snapshot_and_migration_row_and_trigger_error_paths() {
    let reg = MigrationRegistry::default_registry();
    let snap = temp_path("row_err_snap", "prplg");
    let src_db = temp_path("row_err_src", "sqlite");
    let mut src_conn = Connection::open(&src_db.0).unwrap();
    run_migrations(&mut src_conn, &reg).unwrap();
    seed_sample_graph(&src_conn);
    assert_eq!(
        prpl_query::sqlite_store::snapshot::SqliteSnapshotBackend::new(&mut src_conn)
            .schema_version()
            .unwrap(),
        CURRENT_GRAPH_SCHEMA_VERSION
    );
    export_snapshot(&src_conn, &snap.0).unwrap();

    // Missing edges or incidence tables fail export_snapshot.
    let partial_db = temp_path("partial_tables", "sqlite");
    let partial = Connection::open(&partial_db.0).unwrap();
    partial
        .execute_batch("CREATE TABLE nodes (id TEXT, key BLOB);")
        .unwrap();
    assert!(export_snapshot(&partial, &snap.0).is_err());
    partial
        .execute_batch("CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER);")
        .unwrap();
    assert!(export_snapshot(&partial, &snap.0).is_err());

    // NULL columns in nodes, edges, incidence fail row decoding cleanly.
    let null_cases = [
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO nodes VALUES (NULL, X'01');",
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO nodes VALUES ('n', NULL);",
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO edges VALUES (NULL, 1, 2);",
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO edges VALUES ('e', NULL, 2);",
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO edges VALUES ('e', 1, NULL);",
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO incidence VALUES (NULL, 'n', 0);",
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO incidence VALUES ('e', NULL, 0);",
        "CREATE TABLE nodes (id TEXT, key BLOB); CREATE TABLE edges (id TEXT, samples INTEGER, total_ns INTEGER); CREATE TABLE incidence (edge_id TEXT, node_id TEXT, position INTEGER); INSERT INTO incidence VALUES ('e', 'n', NULL);",
    ];
    for (idx, sql) in null_cases.iter().enumerate() {
        let db = temp_path(&format!("null_case_{idx}"), "sqlite");
        let c = Connection::open(&db.0).unwrap();
        c.execute_batch(sql).unwrap();
        assert!(export_snapshot(&c, &snap.0).is_err(), "null case {idx}");
    }

    // BEFORE INSERT triggers on nodes, edges, incidence fail import_snapshot cleanly.
    for tbl in ["nodes", "edges", "incidence"] {
        let db = temp_path(&format!("trig_{tbl}"), "sqlite");
        let mut c = Connection::open(&db.0).unwrap();
        run_migrations(&mut c, &reg).unwrap();
        c.execute_batch(&format!(
            "CREATE TRIGGER abort_{tbl} BEFORE INSERT ON {tbl} BEGIN SELECT RAISE(ABORT, 'fail'); END;"
        ))
        .unwrap();
        assert!(
            import_snapshot(&mut c, &snap.0, &reg).is_err(),
            "trig {tbl}"
        );
    }

    // Read-only SQLite connection fails both import_snapshot and run_migrations cleanly.
    let mut ro =
        Connection::open_with_flags(&src_db.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert!(import_snapshot(&mut ro, &snap.0, &reg).is_err());
    let fresh_ro_db = temp_path("ro_mig", "sqlite");
    drop(Connection::open(&fresh_ro_db.0).unwrap());
    let mut ro_mig =
        Connection::open_with_flags(&fresh_ro_db.0, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    assert!(run_migrations(&mut ro_mig, &reg).is_err());
}

#[test]
fn sqlite_store_open_and_write_error_propagation() {
    let fut_db = temp_path("open_future", "sqlite");
    let fc = Connection::open(&fut_db.0).unwrap();
    fc.execute_batch("PRAGMA user_version = 99;").unwrap();
    drop(fc);
    assert!(prpl_query::SqliteHyperGraph::open(&fut_db.0).is_err());
    assert!(prpl_query::SqliteHyperGraph::open(&fut_db.0.join("child.sqlite")).is_err());
    assert!(
        prpl_query::sqlite_store::migrations::migrate_db_at(&fut_db.0.join("child.sqlite"))
            .is_err()
    );

    let err_store_db = temp_path("store_err", "sqlite");
    let err_store = prpl_query::SqliteHyperGraph::open(&err_store_db.0).unwrap();
    err_store
        .conn()
        .execute_batch(
            "CREATE TRIGGER tr_n BEFORE INSERT ON nodes BEGIN SELECT RAISE(ABORT, 'n'); END;",
        )
        .unwrap();
    assert!(err_store.intern_node("new_node").is_err());
    assert!(err_store.record_edge(&["a", "b"], 1, 1).is_err());
    err_store
        .conn()
        .execute_batch("DROP TABLE nodes; DROP TABLE edges;")
        .unwrap();
    assert!(err_store.intern_node("x").is_err());
    assert!(err_store.record_edge(&["a"], 1, 1).is_err());
}
