//! `SQLite` hypergraph schema DDL, typed TOML-deserializable [`SqliteStorageConfig`],
//! optimal WAL/memory PRAGMA profile, and BLOB prefix range-scan bounds.

use super::batch_writer::BATCH_EDGE_CHUNK_SIZE;
use super::pagination::{DEFAULT_PAGE_SIZE, MAX_PAGE_SIZE};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// Current `graph_snapshots` schema version (`Task 4.5`).
pub const GRAPH_SCHEMA_VERSION: u32 = 1;

/// `SQLite` page cache budget in KiB (negative value = KiB, `-65536` = 64 MiB).
pub const SQLITE_CACHE_SIZE_KIB: i64 = -65_536;

/// `SQLite` memory-mapped I/O window in bytes (`256 MiB`).
pub const SQLITE_MMAP_SIZE_BYTES: i64 = 268_435_456;

/// `SQLite` WAL autocheckpoint threshold in pages (`4000` pages).
pub const SQLITE_WAL_AUTOCHECKPOINT_PAGES: i64 = 4_000;

/// `SQLite` WAL journal size cap after checkpoint in bytes (`64 MiB`).
pub const SQLITE_JOURNAL_SIZE_LIMIT_BYTES: i64 = 67_108_864;

/// Minimum allowed batch chunk size for multi-row `INSERT` statements.
const MIN_BATCH_CHUNK_SIZE: usize = 1;

/// Minimum allowed page size for keyset cursor pagination.
const MIN_CONFIG_PAGE_SIZE: usize = 1;

/// Maximum byte value used for BLOB prefix upper-bound carry arithmetic.
const MAX_BYTE: u8 = u8::MAX;

/// Typed, TOML-deserializable configuration for `SQLite` WAL/memory PRAGMAs,
/// keyset pagination bounds, and batched write chunking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SqliteStorageConfig {
    /// Page cache budget in KiB (negative = KiB, default `-65536` = 64 MiB).
    pub cache_size_kib: i64,
    /// Memory-mapped I/O window in bytes (default `256 MiB`).
    pub mmap_size_bytes: i64,
    /// WAL autocheckpoint threshold in pages (default `4000`).
    pub wal_autocheckpoint_pages: i64,
    /// WAL journal size cap after checkpoint in bytes (default `64 MiB`).
    pub journal_size_limit_bytes: i64,
    /// Default page size for keyset cursor pagination (default `256`).
    pub default_page_size: usize,
    /// Hard maximum page size for keyset cursor pagination (default `4096`).
    pub max_page_size: usize,
    /// Number of rows per multi-row `INSERT` batch chunk (default `64`).
    pub batch_chunk_size: usize,
}

impl Default for SqliteStorageConfig {
    fn default() -> Self {
        Self {
            cache_size_kib: SQLITE_CACHE_SIZE_KIB,
            mmap_size_bytes: SQLITE_MMAP_SIZE_BYTES,
            wal_autocheckpoint_pages: SQLITE_WAL_AUTOCHECKPOINT_PAGES,
            journal_size_limit_bytes: SQLITE_JOURNAL_SIZE_LIMIT_BYTES,
            default_page_size: DEFAULT_PAGE_SIZE,
            max_page_size: MAX_PAGE_SIZE,
            batch_chunk_size: BATCH_EDGE_CHUNK_SIZE,
        }
    }
}

impl SqliteStorageConfig {
    /// Deserialize a [`SqliteStorageConfig`] from TOML text with named defaults for omitted keys.
    pub fn from_toml_str(raw: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(raw)
    }

    /// Builder method overriding the `SQLite` page cache budget in KiB.
    #[must_use]
    pub const fn with_cache_size_kib(mut self, cache_size_kib: i64) -> Self {
        self.cache_size_kib = cache_size_kib;
        self
    }

    /// Builder method overriding the `SQLite` memory-mapped I/O window in bytes.
    #[must_use]
    pub const fn with_mmap_size_bytes(mut self, mmap_size_bytes: i64) -> Self {
        self.mmap_size_bytes = mmap_size_bytes;
        self
    }

    /// Builder method overriding the multi-row `INSERT` batch chunk size (clamped `>= 1`).
    #[must_use]
    pub fn with_batch_chunk_size(mut self, chunk_size: usize) -> Self {
        self.batch_chunk_size = chunk_size.max(MIN_BATCH_CHUNK_SIZE);
        self
    }

    /// Builder method overriding keyset pagination `(default_page_size, max_page_size)`.
    #[must_use]
    pub fn with_page_bounds(mut self, default_page_size: usize, max_page_size: usize) -> Self {
        let clamped_max = max_page_size.max(MIN_CONFIG_PAGE_SIZE);
        self.max_page_size = clamped_max;
        self.default_page_size = default_page_size.clamp(MIN_CONFIG_PAGE_SIZE, clamped_max);
        self
    }
}

/// Compute exact half-open `[lo, hi)` BLOB bounds for a B-tree prefix range seek.
///
/// For any non-empty `prefix` containing at least one byte `< 0xFF`, returns `Some((lo, hi))`
/// such that `key >= lo && key < hi` is mathematically equivalent to `key.starts_with(prefix)`.
/// Returns `None` when `prefix` is empty or consists solely of `0xFF` bytes.
#[must_use]
pub fn blob_prefix_bounds(prefix: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let carry_pos = prefix.iter().rposition(|&b| b < MAX_BYTE)?;
    let lo = prefix.to_vec();
    let mut hi = prefix[..=carry_pos].to_vec();
    hi[carry_pos] += 1;
    Some((lo, hi))
}

/// Drop redundant legacy `incidence_by_node` index (subsumed by `incidence_by_node_pos`).
pub const SQL_DROP_LEGACY_INCIDENCE_INDEX: &str = "DROP INDEX IF EXISTS incidence_by_node;";

/// Covering index for Type-2 clone keyset pagination without `TEMP B-TREE`.
pub const SQL_CREATE_IDX_NV_KIND_T2: &str =
    "CREATE INDEX IF NOT EXISTS idx_nv_kind_t2 ON node_vectors(vec_kind, body_t2_hash, node_id);";

/// Covering partial index for Type-2 clone aggregation (`v_clones`, `v_opt_candidates`).
pub const SQL_CREATE_IDX_NV_T2_NODE: &str = "CREATE INDEX IF NOT EXISTS idx_nv_t2_node ON node_vectors(body_t2_hash, node_id) WHERE body_t2_hash != '';";

/// Covering index for per-node vector hash lookup (`v_opt_candidates`) without reading `qvec` BLOBs.
pub const SQL_CREATE_IDX_NV_NODE_T2: &str =
    "CREATE INDEX IF NOT EXISTS idx_nv_node_t2 ON node_vectors(node_id, body_t2_hash);";

/// Validate core 3-table hypergraph columns before mutating indexes or views.
///
/// Fails closed without modifying the database file if an existing database has
/// an incompatible or altered schema (e.g., renamed or missing columns).
pub(super) fn validate_core_schema(conn: &Connection) -> rusqlite::Result<()> {
    const CHECKS: [&str; 3] = [
        "SELECT id, key FROM nodes LIMIT 0",
        "SELECT id, samples, total_ns FROM edges LIMIT 0",
        "SELECT edge_id, node_id, position FROM incidence LIMIT 0",
    ];
    for sql in CHECKS {
        conn.prepare_cached(sql)?;
    }
    Ok(())
}

/// Ensure hot-path covering indexes exist and legacy redundant indexes are dropped.
pub(super) fn ensure_hot_indexes(conn: &Connection) -> rusqlite::Result<()> {
    let has_vectors: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'node_vectors'",
        [],
        |r| r.get(0),
    )?;
    if has_vectors == 0 {
        return Ok(());
    }
    let needs_legacy_drop: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'incidence_by_node'",
        [],
        |r| r.get(0),
    )?;
    let present_hot: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' \
         AND name IN ('idx_nv_kind_t2', 'idx_nv_t2_node', 'idx_nv_node_t2')",
        [],
        |r| r.get(0),
    )?;
    if needs_legacy_drop == 0 && present_hot == 3 {
        return Ok(());
    }
    conn.execute_batch(&format!(
        "{SQL_DROP_LEGACY_INCIDENCE_INDEX}\n\
         {SQL_CREATE_IDX_NV_KIND_T2}\n\
         {SQL_CREATE_IDX_NV_T2_NODE}\n\
         {SQL_CREATE_IDX_NV_NODE_T2}"
    ))
}

impl super::SqliteHyperGraph {
    /// Ensure hot-path covering indexes (`idx_nv_kind_t2`) exist and legacy `incidence_by_node` is dropped.
    pub fn ensure_hot_indexes(&self) -> rusqlite::Result<()> {
        ensure_hot_indexes(&self.conn)
    }
}

/// Configure WAL, memory, and checkpoint PRAGMAs on an open `SQLite` connection from `config`.
pub(super) fn apply_optimal_pragmas(
    conn: &Connection,
    config: &SqliteStorageConfig,
) -> rusqlite::Result<()> {
    let sql = format!(
        "PRAGMA journal_mode = WAL;\n\
         PRAGMA synchronous = NORMAL;\n\
         PRAGMA temp_store = MEMORY;\n\
         PRAGMA cache_size = {};\n\
         PRAGMA mmap_size = {};\n\
         PRAGMA wal_autocheckpoint = {};\n\
         PRAGMA journal_size_limit = {};",
        config.cache_size_kib,
        config.mmap_size_bytes,
        config.wal_autocheckpoint_pages,
        config.journal_size_limit_bytes,
    );
    conn.execute_batch(&sql)?;
    ensure_hot_indexes(conn)
}
