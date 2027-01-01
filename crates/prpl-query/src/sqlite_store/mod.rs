//! Embedded read-write `SQLite` 3-table `UUIDv7` hypergraph store.
//!
//! Replaces subprocess `sqlite3`/`python3` piping with native `rusqlite` (`WAL` + `busy_timeout`),
//! recursive CTE dirty-set queries, closure digests, gate/mutant caching, and stale-edge unloading.

mod batch_writer;
pub mod blob_vectors;
mod cache;
pub mod migrations;
mod pagination;
mod queries;
mod query_factory;
mod schema;
pub mod schema_v2;
pub mod snapshot;
mod vectors;
pub mod views;
pub mod wal_sync;

pub use batch_writer::{
    BATCH_EDGE_CHUNK_SIZE, BATCH_INCIDENCE_CHUNK_SIZE, BATCH_NODE_CHUNK_SIZE, BatchWriteStats,
    FxHashMap, HypergraphBatchWriter, V2BatchWriter,
};
pub use blob_vectors::{Sq8Slab, load_fn_vector_slab, load_v1_vector_slab, write_vectors_blob};
pub use cache::MutantRunRecord;
pub(crate) use cache::no_cache_env_enabled;
pub use pagination::{
    DEFAULT_PAGE_SIZE, KeysetCursor, KeysetPage, MAX_PAGE_SIZE, MutSitePageRow, VectorPageRow,
};
pub use queries::CalleeSummary;
pub use query_factory::QueryFactory;
pub use schema::{
    GRAPH_SCHEMA_VERSION, SQLITE_CACHE_SIZE_KIB, SQLITE_JOURNAL_SIZE_LIMIT_BYTES,
    SQLITE_MMAP_SIZE_BYTES, SQLITE_WAL_AUTOCHECKPOINT_PAGES, SqliteStorageConfig,
    blob_prefix_bounds,
};
pub use schema_v2::{
    V2MigrationStats, V2ParityReport, blob16_to_uuid_str, ensure_schema_v2, migrate_v1_to_v2,
    read_rev_seq, uuid_str_to_blob16, verify_v1_v2_parity,
};
pub use vectors::{CloneCluster, SupplyChainReport, TriageEntry, Type3CloneReport};
pub use views::{
    DEFAULT_HQL_MAX_ROWS, DEFAULT_HQL_MAX_STEPS, SQL_CREATE_POLICY_VIEWS, validate_readonly_hql,
};
pub use wal_sync::{WalCsrSync, WalSyncStats};

use crate::graph::HyperGraph;
use prpl_constants::graph::SQLITE_BUSY_TIMEOUT_MS;
use prpl_stdlib::iso::uuid_v7;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

/// Per-language parser coverage and failure receipt (`Task 4.7`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LangParserCoverage {
    /// Indexed files for this language.
    pub files: u64,
    /// Extracted functions for this language.
    pub functions: u64,
    /// Files with syntax/parse failures for this language.
    pub parse_failures: u64,
    /// Parser strategy (`native_ast`, `lexical_scan`, or `text_metrics`).
    pub parser_kind: String,
}

/// Summary of one recorded gate execution (`run:gate`) for quality readouts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GateReadoutRow {
    /// Gate or task name.
    pub gate: String,
    /// Status (`ok` or `error`).
    pub status: String,
    /// Sample/item count.
    pub samples: u64,
    /// Elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
}

/// Summary counts and metrics from the embedded `SQLite` hypergraph.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct GraphStats {
    /// Total unique `UUIDv7` nodes.
    pub nodes: u64,
    /// Total `UUIDv7` hyperedges.
    pub edges: u64,
    /// Total incidence rows.
    pub incidence: u64,
    /// Indexed source files (`idx:file`).
    pub indexed_files: u64,
    /// Indexed STRIDE controls (`idx:stride`).
    pub stride_controls: u64,
    /// Indexed formal proof artifacts (`idx:formal`).
    pub formal_artifacts: u64,
    /// Indexed mutable sites (`idx:mut_site`).
    pub mutable_sites: u64,
    /// Recorded mutant runs (`run:mutant`).
    pub mutant_runs: u64,
    /// Killed mutant runs.
    pub mutants_killed: u64,
    /// Survived mutant runs.
    pub mutants_survived: u64,
    /// Recorded gate runs (`run:gate`).
    pub gate_runs: u64,
    /// Latest gate execution rows for quality readout.
    pub gates: Vec<GateReadoutRow>,
    /// Per-language parser coverage and failure summary (`Task 4.7`).
    pub parser_coverage: BTreeMap<String, LangParserCoverage>,
}

/// Native `SQLite`-backed 3-table `UUIDv7` hypergraph store.
pub struct SqliteHyperGraph {
    pub(super) conn: Connection,
    config: SqliteStorageConfig,
    db_path: Option<std::path::PathBuf>,
}

impl SqliteHyperGraph {
    /// Open or create the 3-table `UUIDv7` hypergraph with default [`SqliteStorageConfig`].
    pub fn open(db_path: &Path) -> io::Result<Self> {
        Self::open_with_config(db_path, SqliteStorageConfig::default())
    }

    /// Open or create the 3-table `UUIDv7` hypergraph with explicit [`SqliteStorageConfig`]
    /// and fail-closed corruption recovery.
    pub fn open_with_config(db_path: &Path, config: SqliteStorageConfig) -> io::Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut store = match Self::open_raw(db_path, config.clone()) {
            Ok(store) => store,
            Err(err) if is_corrupt_err(&err) && is_regular_file(db_path) => {
                let backup = db_path.with_extension(format!("{}.corrupt", uuid_v7()));
                std::fs::rename(db_path, backup)?;
                Self::open_raw(db_path, config).map_err(sqlite_to_io)?
            }
            Err(err) => return Err(sqlite_to_io(err)),
        };
        migrations::run_migrations(
            &mut store.conn,
            &migrations::MigrationRegistry::default_registry(),
        )?;
        schema::validate_core_schema(&store.conn).map_err(sqlite_to_io)?;
        schema::ensure_hot_indexes(&store.conn).map_err(sqlite_to_io)?;
        views::ensure_policy_views(&store.conn).map_err(sqlite_to_io)?;
        Ok(store)
    }

    fn open_raw(db_path: &Path, config: SqliteStorageConfig) -> rusqlite::Result<Self> {
        let conn = Connection::open(db_path)?;
        conn.busy_timeout(std::time::Duration::from_millis(SQLITE_BUSY_TIMEOUT_MS))?;
        schema::apply_optimal_pragmas(&conn, &config)?;
        Ok(Self {
            conn,
            config,
            db_path: Some(db_path.to_path_buf()),
        })
    }

    /// Open an isolated in-memory hypergraph with full schema and read-only policy views.
    pub fn open_in_memory() -> io::Result<Self> {
        let config = SqliteStorageConfig::default();
        let conn = Connection::open_in_memory().map_err(sqlite_to_io)?;
        let mut store = Self {
            conn,
            config,
            db_path: None,
        };
        migrations::run_migrations(
            &mut store.conn,
            &migrations::MigrationRegistry::default_registry(),
        )?;
        schema::validate_core_schema(&store.conn).map_err(sqlite_to_io)?;
        schema::ensure_hot_indexes(&store.conn).map_err(sqlite_to_io)?;
        views::ensure_policy_views(&store.conn).map_err(sqlite_to_io)?;
        Ok(store)
    }

    /// Ensure all 18 read-only hypergraph policy views (`v_*`) exist on this store.
    pub fn ensure_policy_views(&self) -> rusqlite::Result<()> {
        views::ensure_policy_views(&self.conn)
    }

    /// Execute a read-only HQL (`SELECT`/`WITH`) policy query with row cap and step budget.
    pub fn execute_readonly_hql(
        &self,
        sql: &str,
        max_rows: usize,
        max_steps: i32,
    ) -> Result<Vec<BTreeMap<String, serde_json::Value>>, String> {
        if let Some(path) = &self.db_path {
            views::execute_readonly_hql_on_file(path, sql, max_rows, max_steps)
        } else {
            views::execute_readonly_hql_on_conn(&self.conn, sql, max_rows)
        }
    }

    /// Access the active [`SqliteStorageConfig`] for this store.
    #[must_use]
    pub const fn config(&self) -> &SqliteStorageConfig {
        &self.config
    }

    /// Access the underlying `rusqlite::Connection` for custom SQL gate queries.
    #[must_use]
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Return the on-disk `SQLite` database path, or `None` for in-memory stores.
    #[must_use]
    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    /// Access the mutable `rusqlite::Connection` for Schema v2 migrations and `Blob::reopen` writes.
    #[must_use]
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Create a Schema v2 `FxHashMap` + 64-row multi-row `INSERT` batch writer (`Task 4.2`).
    pub fn v2_batch_writer(&mut self) -> rusqlite::Result<V2BatchWriter<'_>> {
        let chunk = self.config.batch_chunk_size;
        V2BatchWriter::new(&mut self.conn, chunk)
    }

    /// Atomically migrate all v1 hypergraph rows into Schema v2 tables (`Task 4.2`).
    pub fn migrate_to_v2(&mut self) -> io::Result<V2MigrationStats> {
        schema_v2::migrate_v1_to_v2(&mut self.conn)
    }

    /// Verify lossless parity between v1 and Schema v2 hypergraph tables (`Task 4.2`).
    pub fn verify_v1_v2_parity(&self) -> io::Result<V2ParityReport> {
        schema_v2::verify_v1_v2_parity(&self.conn)
    }

    /// Stream SQ8 vectors into Schema v2 `node_vectors_v2` via `Blob::reopen` (`Task 4.4`).
    pub fn write_vectors_blob(
        &mut self,
        records: &[crate::vector_embed::NodeVectorRecord],
    ) -> io::Result<Vec<i64>> {
        blob_vectors::write_vectors_blob(&mut self.conn, records)
    }

    /// Stream SQ8 vectors from Schema v2 `node_vectors_v2` into [`Sq8Slab`] via `Blob::reopen` (`Task 4.4`).
    pub fn load_fn_vector_slab(&self, vec_kind: &str) -> io::Result<Sq8Slab> {
        blob_vectors::load_fn_vector_slab(&self.conn, vec_kind)
    }

    /// Create a high-throughput `BEGIN IMMEDIATE` batch writer backed by this store.
    pub fn batch_writer(&mut self) -> rusqlite::Result<HypergraphBatchWriter<'_>> {
        HypergraphBatchWriter::new(self)
    }

    /// Persist an in-memory `HyperGraph` inside a single `BEGIN IMMEDIATE` batched transaction.
    pub fn flush_graph(&mut self, graph: &HyperGraph) -> io::Result<()> {
        let mut writer = self.batch_writer().map_err(sqlite_to_io)?;
        writer.queue_hypergraph(graph);
        writer.flush().map_err(sqlite_to_io)?;
        Ok(())
    }

    /// Intern a node key and return its `UUIDv7` identifier.
    pub fn intern_node(&self, key: &str) -> rusqlite::Result<String> {
        let bytes = key.as_bytes();
        let mut sel = self
            .conn
            .prepare_cached("SELECT id FROM nodes WHERE key = ?1")?;
        if let Some(existing) = sel
            .query_row(params![bytes], |row| row.get::<_, String>(0))
            .optional()?
        {
            return Ok(existing);
        }
        let id = uuid_v7();
        let mut ins = self
            .conn
            .prepare_cached("INSERT OR IGNORE INTO nodes(id, key) VALUES(?1, ?2)")?;
        ins.execute(params![id, bytes])?;
        sel.query_row(params![bytes], |row| row.get(0))
    }

    /// Insert an ordered hyperedge with `(samples, total_ns)` and return its `UUIDv7`.
    pub fn record_edge(
        &self,
        keys: &[&str],
        samples: u64,
        total_ns: u64,
    ) -> rusqlite::Result<String> {
        let eid = uuid_v7();
        let mut ins_edge = self
            .conn
            .prepare_cached("INSERT INTO edges(id, samples, total_ns) VALUES(?1, ?2, ?3)")?;
        ins_edge.execute(params![
            eid,
            i64::try_from(samples).unwrap_or(i64::MAX),
            i64::try_from(total_ns).unwrap_or(i64::MAX)
        ])?;
        let mut ins_inc = self.conn.prepare_cached(
            "INSERT INTO incidence(edge_id, node_id, position) VALUES(?1, ?2, ?3)",
        )?;
        for (pos, key) in keys.iter().enumerate() {
            let nid = self.intern_node(key)?;
            ins_inc.execute(params![eid, nid, i64::try_from(pos).unwrap_or(0)])?;
        }
        Ok(eid)
    }
}

fn is_corrupt_err(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(rusqlite::ErrorCode::NotADatabase | rusqlite::ErrorCode::DatabaseCorrupt)
    )
}

fn is_regular_file(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

#[allow(clippy::needless_pass_by_value)]
fn sqlite_to_io(err: rusqlite::Error) -> io::Error {
    let kind = if is_corrupt_err(&err) {
        io::ErrorKind::InvalidData
    } else {
        io::ErrorKind::Other
    };
    io::Error::new(kind, err.to_string())
}
