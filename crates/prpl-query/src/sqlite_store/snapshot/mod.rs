//! Backend-agnostic compact portable `.prplg` snapshot export, import, and inspection.
//!
//! Decouples snapshot I/O from storage via `GraphSnapshotReader` and
//! `GraphSnapshotBackend`, with thin `SqliteSnapshotReader` / `SqliteSnapshotBackend`
//! adapters and TOML-configurable `SnapshotConfig`.

mod codec;

pub use codec::{
    LANG_VERSION_BYTES, SNAPSHOT_FORMAT_VERSION, SNAPSHOT_HEADER_BYTES, SNAPSHOT_MAGIC,
    SNAPSHOT_MAGIC_BYTES, SNAPSHOT_SHA256_OFFSET,
};

use super::migrations::{
    BASE_GRAPH_SCHEMA_VERSION, CURRENT_PRPL_LANG_VERSION, DEFAULT_FAIL_ON_FUTURE_VERSION,
    GraphMigration, INITIAL_SCHEMA_VERSION, MigrationBackend, MigrationPolicy, MigrationRegistry,
    SqliteMigrationBackend, read_user_version, run_migrations_on_backend, set_user_version_sql,
};
use codec::{
    DecodedHeader, ZERO_BYTE, decode_header, decode_payload, encode_header, encode_payload,
    hex_lower, invalid_data, sha256_bytes,
};
use prpl_constants::graph::SQLITE_BUSY_TIMEOUT_MS;
use prpl_stdlib::pure_modules::compress::{gzip_compress, gzip_decompress};
use rusqlite::{Connection, Row, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::time::Duration;

/// Default Gzip compression level recorded in `SnapshotConfig`.
pub const DEFAULT_COMPRESSION_LEVEL: u8 = 6;
/// Default checksum verification policy on snapshot import.
pub const DEFAULT_VERIFY_CHECKSUM: bool = true;
/// Default automatic schema migration policy on older snapshot import.
pub const DEFAULT_AUTO_MIGRATE_ON_IMPORT: bool = true;

const SQL_SELECT_NODES: &str = "SELECT id, key FROM nodes ORDER BY id ASC";
const SQL_SELECT_EDGES: &str = "SELECT id, samples, total_ns FROM edges ORDER BY id ASC";
const SQL_SELECT_INCIDENCE: &str =
    "SELECT edge_id, node_id, position FROM incidence ORDER BY edge_id ASC, position ASC";
const SQL_CLEAR_TABLES: &str = "DELETE FROM incidence; DELETE FROM edges; DELETE FROM nodes;";
const SQL_INSERT_NODE: &str = "INSERT INTO nodes(id, key) VALUES(?1, ?2)";
const SQL_INSERT_EDGE: &str = "INSERT INTO edges(id, samples, total_ns) VALUES(?1, ?2, ?3)";
const SQL_INSERT_INCIDENCE: &str =
    "INSERT INTO incidence(edge_id, node_id, position) VALUES(?1, ?2, ?3)";
const SQL_BASE_TABLES_DDL: &str = "\
CREATE TABLE IF NOT EXISTS nodes (id TEXT PRIMARY KEY, key BLOB UNIQUE NOT NULL);
CREATE TABLE IF NOT EXISTS edges (id TEXT PRIMARY KEY, samples INTEGER NOT NULL, total_ns INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS incidence (edge_id TEXT NOT NULL, node_id TEXT NOT NULL, position INTEGER NOT NULL, PRIMARY KEY (edge_id, position));";

const COL_ID: usize = 0;
const COL_SECOND: usize = 1;
const COL_THIRD: usize = 2;

/// TOML-deserializable configuration for `.prplg` snapshot export and import.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SnapshotConfig {
    /// Gzip compression level (`0..=9`).
    pub compression_level: u8,
    /// Verify header SHA-256 against compressed payload before touching the store.
    pub verify_checksum: bool,
    /// Automatically migrate imported older snapshots to the current schema version.
    pub auto_migrate_on_import: bool,
    /// Reject snapshots whose schema version exceeds the registry target.
    pub fail_on_future_version: bool,
}

impl Default for SnapshotConfig {
    fn default() -> Self {
        Self {
            compression_level: DEFAULT_COMPRESSION_LEVEL,
            verify_checksum: DEFAULT_VERIFY_CHECKSUM,
            auto_migrate_on_import: DEFAULT_AUTO_MIGRATE_ON_IMPORT,
            fail_on_future_version: DEFAULT_FAIL_ON_FUTURE_VERSION,
        }
    }
}

impl SnapshotConfig {
    /// Parse a `SnapshotConfig` from a TOML string, filling omitted fields with defaults.
    pub fn from_toml_str(raw: &str) -> io::Result<Self> {
        toml::from_str(raw).map_err(|err| invalid_data(err.to_string()))
    }
}

/// Metadata extracted from a `.prplg` snapshot header.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotMetadata {
    /// Binary container format version.
    pub format_version: u32,
    /// Hypergraph schema version recorded in the snapshot.
    pub schema_version: u32,
    /// Global PRPL language version that produced the snapshot.
    pub lang_version: String,
    /// Total node rows stored in the snapshot.
    pub node_count: u64,
    /// Total hyperedge rows stored in the snapshot.
    pub edge_count: u64,
    /// Total incidence rows stored in the snapshot.
    pub incidence_count: u64,
    /// Compressed payload length in bytes.
    pub payload_len: u64,
    /// Lowercase hexadecimal SHA-256 digest of the compressed payload.
    pub sha256_hex: String,
}

/// Canonical, deterministically ordered graph payload exchanged with any backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphSnapshotData {
    /// Schema version of the exported/imported graph.
    pub schema_version: u32,
    /// Global PRPL language version of the graph.
    pub lang_version: String,
    /// Deterministically sorted `(id, key)` node rows.
    pub nodes: Vec<(String, Vec<u8>)>,
    /// Deterministically sorted `(id, samples, total_ns)` edge rows.
    pub edges: Vec<(String, i64, i64)>,
    /// Deterministically sorted `(edge_id, node_id, position)` incidence rows.
    pub incidences: Vec<(String, String, i64)>,
}

/// Backend-agnostic read contract for streaming canonical graph data into `.prplg`.
pub trait GraphSnapshotReader {
    /// Read canonical sorted nodes, edges, incidences, and schema version.
    fn read_snapshot_data(&self) -> io::Result<GraphSnapshotData>;
}

/// Backend-agnostic write contract for atomically loading `.prplg` data and migrating.
pub trait GraphSnapshotBackend: GraphSnapshotReader + MigrationBackend {
    /// Replace graph rows atomically and set the store's schema version.
    fn write_snapshot_data_atomic(&mut self, data: &GraphSnapshotData) -> io::Result<()>;
}

/// Thin read-only `SQLite` adapter implementing `GraphSnapshotReader`.
pub struct SqliteSnapshotReader<'a>(pub &'a Connection);

impl<'a> SqliteSnapshotReader<'a> {
    /// Wrap a `rusqlite::Connection` reference for snapshot export.
    #[must_use]
    pub const fn new(conn: &'a Connection) -> Self {
        Self(conn)
    }
}

impl GraphSnapshotReader for SqliteSnapshotReader<'_> {
    fn read_snapshot_data(&self) -> io::Result<GraphSnapshotData> {
        read_sqlite_snapshot_data(self.0)
    }
}

/// Thin read-write `SQLite` adapter implementing `GraphSnapshotBackend`.
pub struct SqliteSnapshotBackend<'a>(pub &'a mut Connection);

impl<'a> SqliteSnapshotBackend<'a> {
    /// Wrap a mutable `rusqlite::Connection` for snapshot import and migration.
    #[must_use]
    pub fn new(conn: &'a mut Connection) -> Self {
        Self(conn)
    }
}

impl GraphSnapshotReader for SqliteSnapshotBackend<'_> {
    fn read_snapshot_data(&self) -> io::Result<GraphSnapshotData> {
        read_sqlite_snapshot_data(self.0)
    }
}

impl MigrationBackend for SqliteSnapshotBackend<'_> {
    fn schema_version(&self) -> io::Result<u32> {
        read_user_version(self.0)
    }
    fn apply_atomic(
        &mut self,
        migration: &dyn GraphMigration,
        record_ledger: bool,
    ) -> io::Result<()> {
        SqliteMigrationBackend::new(self.0).apply_atomic(migration, record_ledger)
    }
}

impl GraphSnapshotBackend for SqliteSnapshotBackend<'_> {
    fn write_snapshot_data_atomic(&mut self, data: &GraphSnapshotData) -> io::Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sqlite_err)?;
        tx.execute_batch(SQL_BASE_TABLES_DDL).map_err(sqlite_err)?;
        tx.execute_batch(SQL_CLEAR_TABLES).map_err(sqlite_err)?;
        insert_payload_rows(&tx, data)?;
        tx.execute_batch(&set_user_version_sql(data.schema_version))
            .map_err(sqlite_err)?;
        tx.commit().map_err(sqlite_err)
    }
}

/// Export a deterministic `.prplg` snapshot from any `GraphSnapshotReader`.
pub fn export_snapshot_from_backend<R: GraphSnapshotReader>(
    reader: &R,
    out_path: &Path,
    _config: &SnapshotConfig,
) -> io::Result<SnapshotMetadata> {
    let data = reader.read_snapshot_data()?;
    let schema_version = if data.schema_version == INITIAL_SCHEMA_VERSION {
        BASE_GRAPH_SCHEMA_VERSION
    } else {
        data.schema_version
    };
    let compressed = gzip_compress(&encode_payload(&data)?);
    let sha256 = sha256_bytes(&compressed);
    let meta = SnapshotMetadata {
        format_version: SNAPSHOT_FORMAT_VERSION,
        schema_version,
        lang_version: data.lang_version,
        node_count: data.nodes.len() as u64,
        edge_count: data.edges.len() as u64,
        incidence_count: data.incidences.len() as u64,
        payload_len: compressed.len() as u64,
        sha256_hex: hex_lower(&sha256),
    };
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = Vec::with_capacity(SNAPSHOT_HEADER_BYTES + compressed.len());
    out.extend_from_slice(&encode_header(&meta, &sha256)?);
    out.extend_from_slice(&compressed);
    std::fs::write(out_path, out)?;
    Ok(meta)
}

/// Verify and import a `.prplg` snapshot into any `GraphSnapshotBackend`.
pub fn import_snapshot_into_backend<B: GraphSnapshotBackend>(
    backend: &mut B,
    in_path: &Path,
    registry: &MigrationRegistry,
    config: &SnapshotConfig,
) -> io::Result<SnapshotMetadata> {
    let bytes = std::fs::read(in_path)?;
    let header_arr: &[u8; SNAPSHOT_HEADER_BYTES] = bytes
        .get(..SNAPSHOT_HEADER_BYTES)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| invalid_data("snapshot shorter than fixed header"))?;
    let decoded = decode_header(header_arr)?;
    validate_import_header(&decoded.meta, registry, config)?;
    let compressed = &bytes[SNAPSHOT_HEADER_BYTES..];
    verify_compressed_payload(compressed, &decoded, config)?;
    let raw = gzip_decompress(compressed).map_err(invalid_data)?;
    let data = decode_payload(&raw, &decoded.meta)?;
    backend.write_snapshot_data_atomic(&data)?;
    if config.auto_migrate_on_import && decoded.meta.schema_version < registry.target_version() {
        let policy =
            MigrationPolicy::default().with_fail_on_future_version(config.fail_on_future_version);
        run_migrations_on_backend(backend, registry, &policy)?;
    }
    Ok(decoded.meta)
}

/// Export `nodes`, `edges`, and `incidence` from `SQLite` into a `.prplg` snapshot.
pub fn export_snapshot(conn: &Connection, out_path: &Path) -> io::Result<SnapshotMetadata> {
    export_snapshot_from_backend(
        &SqliteSnapshotReader::new(conn),
        out_path,
        &SnapshotConfig::default(),
    )
}

/// Inspect a `.prplg` snapshot header in O(1) without decompressing its payload.
pub fn inspect_snapshot(in_path: &Path) -> io::Result<SnapshotMetadata> {
    let mut file = File::open(in_path)?;
    let mut buf = [ZERO_BYTE; SNAPSHOT_HEADER_BYTES];
    file.read_exact(&mut buf)?;
    Ok(decode_header(&buf)?.meta)
}

/// Verify and import a `.prplg` snapshot into `SQLite` using default `SnapshotConfig`.
pub fn import_snapshot(
    conn: &mut Connection,
    in_path: &Path,
    registry: &MigrationRegistry,
) -> io::Result<SnapshotMetadata> {
    import_snapshot_into_backend(
        &mut SqliteSnapshotBackend::new(conn),
        in_path,
        registry,
        &SnapshotConfig::default(),
    )
}

/// Open a `SQLite` database file and export it to a `.prplg` snapshot.
pub fn export_snapshot_at(db_path: &Path, out_path: &Path) -> io::Result<SnapshotMetadata> {
    export_snapshot(&open_conn(db_path)?, out_path)
}

/// Open or create a `SQLite` database file and import a `.prplg` snapshot into it.
pub fn import_snapshot_at(db_path: &Path, in_path: &Path) -> io::Result<SnapshotMetadata> {
    if let Some(parent) = db_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let mut conn = open_conn(db_path)?;
    import_snapshot(&mut conn, in_path, &MigrationRegistry::default_registry())
}

fn open_conn(db_path: &Path) -> io::Result<Connection> {
    let conn = Connection::open(db_path).map_err(sqlite_err)?;
    conn.busy_timeout(Duration::from_millis(SQLITE_BUSY_TIMEOUT_MS))
        .map_err(sqlite_err)?;
    Ok(conn)
}

fn read_sqlite_snapshot_data(conn: &Connection) -> io::Result<GraphSnapshotData> {
    Ok(GraphSnapshotData {
        schema_version: read_user_version(conn)?,
        lang_version: CURRENT_PRPL_LANG_VERSION.to_string(),
        nodes: query_all(conn, SQL_SELECT_NODES, |r| {
            Ok((r.get(COL_ID)?, r.get(COL_SECOND)?))
        })?,
        edges: query_all(conn, SQL_SELECT_EDGES, |r| {
            Ok((r.get(COL_ID)?, r.get(COL_SECOND)?, r.get(COL_THIRD)?))
        })?,
        incidences: query_all(conn, SQL_SELECT_INCIDENCE, |r| {
            Ok((r.get(COL_ID)?, r.get(COL_SECOND)?, r.get(COL_THIRD)?))
        })?,
    })
}

fn query_all<T, F>(conn: &Connection, sql: &str, map_row: F) -> io::Result<Vec<T>>
where
    F: FnMut(&Row<'_>) -> rusqlite::Result<T>,
{
    let mut stmt = conn.prepare(sql).map_err(sqlite_err)?;
    let rows = stmt.query_map([], map_row).map_err(sqlite_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sqlite_err)
}

fn insert_payload_rows(tx: &Transaction<'_>, data: &GraphSnapshotData) -> io::Result<()> {
    let mut ins_n = tx.prepare(SQL_INSERT_NODE).map_err(sqlite_err)?;
    for (id, key) in &data.nodes {
        ins_n.execute(params![id, key]).map_err(sqlite_err)?;
    }
    let mut ins_e = tx.prepare(SQL_INSERT_EDGE).map_err(sqlite_err)?;
    for (id, samples, total_ns) in &data.edges {
        ins_e
            .execute(params![id, samples, total_ns])
            .map_err(sqlite_err)?;
    }
    let mut ins_i = tx.prepare(SQL_INSERT_INCIDENCE).map_err(sqlite_err)?;
    for (edge_id, node_id, position) in &data.incidences {
        ins_i
            .execute(params![edge_id, node_id, position])
            .map_err(sqlite_err)?;
    }
    Ok(())
}

fn validate_import_header(
    meta: &SnapshotMetadata,
    registry: &MigrationRegistry,
    config: &SnapshotConfig,
) -> io::Result<()> {
    let target = registry.target_version();
    if meta.schema_version == INITIAL_SCHEMA_VERSION {
        return Err(invalid_data("snapshot schema version 0 is invalid"));
    }
    if config.fail_on_future_version && meta.schema_version > target {
        return Err(invalid_data(format!(
            "snapshot schema version {} exceeds supported version {target}",
            meta.schema_version
        )));
    }
    Ok(())
}

fn verify_compressed_payload(
    compressed: &[u8],
    decoded: &DecodedHeader,
    config: &SnapshotConfig,
) -> io::Result<()> {
    if compressed.len() as u64 != decoded.meta.payload_len {
        return Err(invalid_data("snapshot payload length mismatch"));
    }
    if config.verify_checksum && sha256_bytes(compressed) != decoded.sha256 {
        return Err(invalid_data("snapshot SHA-256 checksum mismatch"));
    }
    Ok(())
}

#[allow(clippy::needless_pass_by_value)]
fn sqlite_err(err: rusqlite::Error) -> io::Error {
    io::Error::other(err.to_string())
}
