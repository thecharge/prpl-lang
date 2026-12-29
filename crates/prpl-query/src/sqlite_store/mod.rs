//! Embedded read-write `SQLite` 3-table `UUIDv7` hypergraph store.
//!
//! Replaces subprocess `sqlite3`/`python3` piping with native `rusqlite` (`WAL` + `busy_timeout`),
//! recursive CTE dirty-set queries, closure digests, gate/mutant caching, and stale-edge unloading.

mod cache;
mod queries;
mod vectors;

pub use cache::MutantRunRecord;
pub use queries::CalleeSummary;
pub use vectors::{CloneCluster, SupplyChainReport, TriageEntry, Type3CloneReport};

use crate::graph::HyperGraph;
use prpl_constants::graph::SQLITE_BUSY_TIMEOUT_MS;
use prpl_stdlib::iso::uuid_v7;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

/// Current `graph_snapshots` schema version (`Task 4.5`).
pub const GRAPH_SCHEMA_VERSION: u32 = 1;

const SCHEMA_SQL: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA temp_store = MEMORY;
PRAGMA cache_size = -65536;
PRAGMA mmap_size = 268435456;
CREATE TABLE IF NOT EXISTS nodes (
    id  TEXT PRIMARY KEY,
    key BLOB UNIQUE NOT NULL
);
CREATE TABLE IF NOT EXISTS edges (
    id       TEXT PRIMARY KEY,
    samples  INTEGER NOT NULL,
    total_ns INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS incidence (
    edge_id  TEXT NOT NULL,
    node_id  TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (edge_id, position)
);
CREATE INDEX IF NOT EXISTS incidence_by_node
    ON incidence(node_id, edge_id);
CREATE INDEX IF NOT EXISTS incidence_by_node_pos
    ON incidence(node_id, position, edge_id);
CREATE TABLE IF NOT EXISTS node_vectors (
    node_id      TEXT NOT NULL,
    vec_kind     TEXT NOT NULL,
    dim          INTEGER NOT NULL,
    qvec         BLOB NOT NULL,
    body_t2_hash TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (node_id, vec_kind)
);
CREATE INDEX IF NOT EXISTS idx_node_vectors_t2
    ON node_vectors(body_t2_hash);
CREATE TABLE IF NOT EXISTS graph_snapshots (
    snap_id         TEXT PRIMARY KEY,
    created_at      TEXT NOT NULL,
    edges_json      TEXT NOT NULL,
    vectors_json    TEXT NOT NULL,
    git_commit      TEXT NOT NULL DEFAULT '',
    compiler_digest TEXT NOT NULL DEFAULT '',
    schema_version  INTEGER NOT NULL DEFAULT 1,
    index_digest    TEXT NOT NULL DEFAULT '',
    merkle_root     TEXT NOT NULL DEFAULT ''
);
";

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
}

impl SqliteHyperGraph {
    /// Open or create the 3-table `UUIDv7` hypergraph with fail-closed corruption recovery.
    pub fn open(db_path: &Path) -> io::Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match Self::open_raw(db_path) {
            Ok(store) => Ok(store),
            Err(err) if is_corrupt_err(&err) && is_regular_file(db_path) => {
                let backup = db_path.with_extension(format!("{}.corrupt", uuid_v7()));
                std::fs::rename(db_path, backup)?;
                Self::open_raw(db_path).map_err(sqlite_to_io)
            }
            Err(err) => Err(sqlite_to_io(err)),
        }
    }

    fn open_raw(db_path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(db_path)?;
        conn.busy_timeout(std::time::Duration::from_millis(SQLITE_BUSY_TIMEOUT_MS))?;
        conn.execute_batch(SCHEMA_SQL)?;
        migrate_snapshot_columns(&conn)?;
        Ok(Self { conn })
    }

    /// Access the underlying `rusqlite::Connection` for custom SQL gate queries.
    #[must_use]
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Persist an in-memory `HyperGraph` inside a single `SQLite` transaction.
    pub fn flush_graph(&mut self, graph: &HyperGraph) -> io::Result<()> {
        let tx = self.conn.transaction().map_err(sqlite_to_io)?;
        {
            let mut ins_node = tx
                .prepare_cached("INSERT OR IGNORE INTO nodes(id, key) VALUES(?1, ?2)")
                .map_err(sqlite_to_io)?;
            for (id, key) in graph.nodes() {
                ins_node.execute(params![id, key]).map_err(sqlite_to_io)?;
            }
            let mut ins_edge = tx
                .prepare_cached(
                    "INSERT OR REPLACE INTO edges(id, samples, total_ns) VALUES(?1, ?2, ?3)",
                )
                .map_err(sqlite_to_io)?;
            let mut del_inc = tx
                .prepare_cached("DELETE FROM incidence WHERE edge_id = ?1")
                .map_err(sqlite_to_io)?;
            let mut ins_inc = tx
                .prepare_cached(
                    "INSERT INTO incidence(edge_id, node_id, position) \
                     VALUES(?1, (SELECT id FROM nodes WHERE key = ?2), ?3)",
                )
                .map_err(sqlite_to_io)?;
            for edge in graph.edges() {
                ins_edge
                    .execute(params![
                        edge.id,
                        i64::try_from(edge.samples).unwrap_or(i64::MAX),
                        i64::try_from(edge.total_ns).unwrap_or(i64::MAX)
                    ])
                    .map_err(sqlite_to_io)?;
                del_inc.execute(params![edge.id]).map_err(sqlite_to_io)?;
                for (pos, nid) in edge.nodes.iter().enumerate() {
                    if let Some(key) = graph.node_key(nid) {
                        ins_inc
                            .execute(params![edge.id, key, i64::try_from(pos).unwrap_or(0)])
                            .map_err(sqlite_to_io)?;
                    }
                }
            }
        }
        tx.commit().map_err(sqlite_to_io)
    }

    /// Intern a node key and return its `UUIDv7` identifier.
    pub fn intern_node(&self, key: &str) -> rusqlite::Result<String> {
        let bytes = key.as_bytes();
        if let Some(existing) = self
            .conn
            .query_row(
                "SELECT id FROM nodes WHERE key = ?1",
                params![bytes],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            return Ok(existing);
        }
        let id = uuid_v7();
        self.conn.execute(
            "INSERT OR IGNORE INTO nodes(id, key) VALUES(?1, ?2)",
            params![id, bytes],
        )?;
        self.conn.query_row(
            "SELECT id FROM nodes WHERE key = ?1",
            params![bytes],
            |row| row.get(0),
        )
    }

    /// Insert an ordered hyperedge with `(samples, total_ns)` and return its `UUIDv7`.
    pub fn record_edge(
        &self,
        keys: &[&str],
        samples: u64,
        total_ns: u64,
    ) -> rusqlite::Result<String> {
        let eid = uuid_v7();
        self.conn.execute(
            "INSERT INTO edges(id, samples, total_ns) VALUES(?1, ?2, ?3)",
            params![
                eid,
                i64::try_from(samples).unwrap_or(i64::MAX),
                i64::try_from(total_ns).unwrap_or(i64::MAX)
            ],
        )?;
        for (pos, key) in keys.iter().enumerate() {
            let nid = self.intern_node(key)?;
            self.conn.execute(
                "INSERT INTO incidence(edge_id, node_id, position) VALUES(?1, ?2, ?3)",
                params![eid, nid, i64::try_from(pos).unwrap_or(0)],
            )?;
        }
        Ok(eid)
    }
}

fn migrate_snapshot_columns(conn: &Connection) -> rusqlite::Result<()> {
    const MIGRATIONS: &[(&str, &str)] = &[
        (
            "git_commit",
            "ALTER TABLE graph_snapshots ADD COLUMN git_commit TEXT NOT NULL DEFAULT ''",
        ),
        (
            "compiler_digest",
            "ALTER TABLE graph_snapshots ADD COLUMN compiler_digest TEXT NOT NULL DEFAULT ''",
        ),
        (
            "schema_version",
            "ALTER TABLE graph_snapshots ADD COLUMN schema_version INTEGER NOT NULL DEFAULT 1",
        ),
        (
            "index_digest",
            "ALTER TABLE graph_snapshots ADD COLUMN index_digest TEXT NOT NULL DEFAULT ''",
        ),
        (
            "merkle_root",
            "ALTER TABLE graph_snapshots ADD COLUMN merkle_root TEXT NOT NULL DEFAULT ''",
        ),
    ];
    let mut existing = std::collections::BTreeSet::new();
    let mut stmt = conn.prepare("PRAGMA table_info(graph_snapshots)")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
    for col in rows {
        existing.insert(col?);
    }
    for &(col, sql) in MIGRATIONS {
        if !existing.contains(col) {
            conn.execute(sql, [])?;
        }
    }
    Ok(())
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
