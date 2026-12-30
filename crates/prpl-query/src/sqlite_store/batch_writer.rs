//! High-throughput safe batched `SQLite` writer (`BEGIN IMMEDIATE` + node-key cache + multi-row inserts).
//!
//! Eliminates per-edge autocommit storms and correlated `(SELECT id FROM nodes WHERE key = ?)`
//! subqueries while keeping `#![forbid(unsafe_code)]` 100% intact.

use super::SqliteHyperGraph;
use crate::graph::HyperGraph;
use prpl_stdlib::iso::uuid_v7;
use rusqlite::{Connection, Transaction, TransactionBehavior, params_from_iter};
use std::collections::HashMap;

/// Number of node rows inserted per multi-row `INSERT OR IGNORE` statement.
pub const BATCH_NODE_CHUNK_SIZE: usize = 64;

/// Number of edge rows inserted per multi-row `INSERT OR REPLACE` statement.
pub const BATCH_EDGE_CHUNK_SIZE: usize = 64;

/// Number of incidence rows inserted per multi-row `INSERT OR IGNORE` statement.
pub const BATCH_INCIDENCE_CHUNK_SIZE: usize = 64;

/// Bind column arity for `nodes(id, key)`.
const NODE_INSERT_COLS: usize = 2;

/// Bind column arity for `edges(id, samples, total_ns)`.
const EDGE_INSERT_COLS: usize = 3;

/// Bind column arity for `incidence(edge_id, node_id, position)`.
const INCIDENCE_INSERT_COLS: usize = 3;

/// Minimum allowed chunk size for multi-row batch inserts.
const MIN_CHUNK_SIZE: usize = 1;

/// Column indices for pre-hydrating `SELECT key, id FROM nodes`.
const PRELOAD_KEY_COL: usize = 0;
const PRELOAD_ID_COL: usize = 1;

/// Approximate SQL placeholder characters per column (`?,`) plus tuple wrapper.
const PLACEHOLDER_CHARS_PER_COL: usize = 2;
const TUPLE_WRAPPER_CHARS: usize = 3;

/// Summary counters returned by [`HypergraphBatchWriter::flush`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchWriteStats {
    /// New unique nodes flushed in this batch.
    pub nodes_written: usize,
    /// Hyperedges flushed in this batch.
    pub edges_written: usize,
    /// Incidence rows flushed in this batch.
    pub incidences_written: usize,
}

/// Safe, `BEGIN IMMEDIATE` batched writer with an in-memory `node_key -> id` cache.
pub struct HypergraphBatchWriter<'a> {
    conn: &'a mut Connection,
    chunk_size: usize,
    node_cache: HashMap<Vec<u8>, String>,
    pending_nodes: Vec<(String, Vec<u8>)>,
    pending_edges: Vec<(String, i64, i64)>,
    pending_incidences: Vec<(String, String, i64)>,
}

impl<'a> HypergraphBatchWriter<'a> {
    /// Create a batch writer pre-hydrated with existing `(key -> id)` node mappings
    /// using the store's configured `batch_chunk_size`.
    pub fn new(store: &'a mut SqliteHyperGraph) -> rusqlite::Result<Self> {
        let chunk_size = store.config().batch_chunk_size.max(MIN_CHUNK_SIZE);
        let mut node_cache = HashMap::new();
        {
            let mut stmt = store.conn.prepare("SELECT key, id FROM nodes")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(PRELOAD_KEY_COL)?,
                    r.get::<_, String>(PRELOAD_ID_COL)?,
                ))
            })?;
            for row in rows {
                let (key, id) = row?;
                node_cache.insert(key, id);
            }
        }
        Ok(Self {
            conn: &mut store.conn,
            chunk_size,
            node_cache,
            pending_nodes: Vec::new(),
            pending_edges: Vec::new(),
            pending_incidences: Vec::new(),
        })
    }

    /// Intern `key` in the in-memory cache and queue a node insert if new.
    pub fn intern_node(&mut self, key: &str) -> String {
        self.intern_node_bytes(key.as_bytes(), None)
    }

    /// Queue an ordered hyperedge with `(samples, total_ns)` and return its `UUIDv7`.
    pub fn queue_edge(&mut self, keys: &[&str], samples: u64, total_ns: u64) -> String {
        let eid = uuid_v7();
        self.pending_edges.push((
            eid.clone(),
            i64::try_from(samples).unwrap_or(i64::MAX),
            i64::try_from(total_ns).unwrap_or(i64::MAX),
        ));
        for (pos, key) in keys.iter().enumerate() {
            let nid = self.intern_node(key);
            self.pending_incidences
                .push((eid.clone(), nid, i64::try_from(pos).unwrap_or(0)));
        }
        eid
    }

    /// Queue all nodes and edges from an in-memory [`HyperGraph`] into this batch.
    pub fn queue_hypergraph(&mut self, graph: &HyperGraph) {
        let mut local_id_map: HashMap<&str, String> = HashMap::with_capacity(graph.node_count());
        for (id, key) in graph.nodes() {
            let canonical_id = self.intern_node_bytes(key, Some(id));
            local_id_map.insert(id, canonical_id);
        }
        for edge in graph.edges() {
            self.pending_edges.push((
                edge.id.clone(),
                i64::try_from(edge.samples).unwrap_or(i64::MAX),
                i64::try_from(edge.total_ns).unwrap_or(i64::MAX),
            ));
            for (pos, nid) in edge.nodes.iter().enumerate() {
                if let Some(canonical_nid) = local_id_map.get(nid.as_str()) {
                    self.pending_incidences.push((
                        edge.id.clone(),
                        canonical_nid.clone(),
                        i64::try_from(pos).unwrap_or(0),
                    ));
                }
            }
        }
    }

    /// Number of queued edges awaiting [`Self::flush`].
    #[must_use]
    pub fn pending_edge_count(&self) -> usize {
        self.pending_edges.len()
    }

    /// Number of queued new nodes awaiting [`Self::flush`].
    #[must_use]
    pub fn pending_node_count(&self) -> usize {
        self.pending_nodes.len()
    }

    /// Atomically flush all queued nodes, edges, and incidences in one `BEGIN IMMEDIATE` transaction.
    pub fn flush(&mut self) -> rusqlite::Result<BatchWriteStats> {
        let stats = BatchWriteStats {
            nodes_written: self.pending_nodes.len(),
            edges_written: self.pending_edges.len(),
            incidences_written: self.pending_incidences.len(),
        };
        if stats.nodes_written + stats.edges_written == 0 {
            return Ok(stats);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        flush_nodes_chunked(&tx, &self.pending_nodes, self.chunk_size)?;
        flush_edges_chunked(&tx, &self.pending_edges, self.chunk_size)?;
        flush_incidences_chunked(&tx, &self.pending_incidences, self.chunk_size)?;
        tx.commit()?;

        self.pending_nodes.clear();
        self.pending_edges.clear();
        self.pending_incidences.clear();
        Ok(stats)
    }

    fn intern_node_bytes(&mut self, bytes: &[u8], preferred_id: Option<&str>) -> String {
        if let Some(existing) = self.node_cache.get(bytes) {
            return existing.clone();
        }
        let id = preferred_id.map_or_else(uuid_v7, ToOwned::to_owned);
        let key_vec = bytes.to_vec();
        self.node_cache.insert(key_vec.clone(), id.clone());
        self.pending_nodes.push((id.clone(), key_vec));
        id
    }
}

fn flush_nodes_chunked(
    tx: &Transaction<'_>,
    rows: &[(String, Vec<u8>)],
    chunk_size: usize,
) -> rusqlite::Result<()> {
    for chunk in rows.chunks(chunk_size) {
        let sql = build_multi_insert_sql(
            "INSERT OR IGNORE INTO nodes(id, key) VALUES ",
            NODE_INSERT_COLS,
            chunk.len(),
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut bind_vals: Vec<&dyn rusqlite::ToSql> =
            Vec::with_capacity(chunk.len() * NODE_INSERT_COLS);
        for (id, key) in chunk {
            bind_vals.push(id);
            bind_vals.push(key);
        }
        stmt.execute(params_from_iter(bind_vals))?;
    }
    Ok(())
}

fn flush_edges_chunked(
    tx: &Transaction<'_>,
    rows: &[(String, i64, i64)],
    chunk_size: usize,
) -> rusqlite::Result<()> {
    for chunk in rows.chunks(chunk_size) {
        let sql = build_multi_insert_sql(
            "INSERT OR REPLACE INTO edges(id, samples, total_ns) VALUES ",
            EDGE_INSERT_COLS,
            chunk.len(),
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut bind_vals: Vec<&dyn rusqlite::ToSql> =
            Vec::with_capacity(chunk.len() * EDGE_INSERT_COLS);
        for (id, samples, total_ns) in chunk {
            bind_vals.push(id);
            bind_vals.push(samples);
            bind_vals.push(total_ns);
        }
        stmt.execute(params_from_iter(bind_vals))?;
    }
    Ok(())
}

fn flush_incidences_chunked(
    tx: &Transaction<'_>,
    rows: &[(String, String, i64)],
    chunk_size: usize,
) -> rusqlite::Result<()> {
    for chunk in rows.chunks(chunk_size) {
        let sql = build_multi_insert_sql(
            "INSERT OR IGNORE INTO incidence(edge_id, node_id, position) VALUES ",
            INCIDENCE_INSERT_COLS,
            chunk.len(),
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let mut bind_vals: Vec<&dyn rusqlite::ToSql> =
            Vec::with_capacity(chunk.len() * INCIDENCE_INSERT_COLS);
        for (eid, nid, pos) in chunk {
            bind_vals.push(eid);
            bind_vals.push(nid);
            bind_vals.push(pos);
        }
        stmt.execute(params_from_iter(bind_vals))?;
    }
    Ok(())
}

fn build_multi_insert_sql(prefix: &str, cols: usize, rows: usize) -> String {
    let mut sql = String::with_capacity(
        prefix.len() + rows * (cols * PLACEHOLDER_CHARS_PER_COL + TUPLE_WRAPPER_CHARS),
    );
    sql.push_str(prefix);
    for r in 0..rows {
        if r > 0 {
            sql.push(',');
        }
        sql.push('(');
        for c in 0..cols {
            if c > 0 {
                sql.push(',');
            }
            sql.push('?');
        }
        sql.push(')');
    }
    sql
}
