//! High-throughput safe batched `SQLite` writer (`BEGIN IMMEDIATE` + node-key cache + multi-row inserts).
//!
//! Eliminates per-edge autocommit storms and correlated `(SELECT id FROM nodes WHERE key = ?)`
//! subqueries while keeping `#![forbid(unsafe_code)]` 100% intact.

use super::schema_v2::{bump_rev_seq, ensure_schema_v2, uuid_str_to_blob16};
use super::{QueryFactory, SqliteHyperGraph};
use crate::graph::HyperGraph;
use prpl_constants::graph::UUIDV7_BLOB_LEN;
use prpl_stdlib::iso::uuid_v7;
use rusqlite::{Connection, Transaction, TransactionBehavior, params_from_iter};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Fast non-cryptographic `FxHasher` (`#![forbid(unsafe_code)]`) for internal node-OID interning.
#[derive(Default)]
pub struct FxHasher {
    hash: u64,
}

impl FxHasher {
    const K: u64 = 0x517c_c1b7_2722_0a95;

    #[inline]
    fn add_to_hash(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(Self::K);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let mut chunk = [0u8; 8];
            chunk.copy_from_slice(&bytes[..8]);
            self.add_to_hash(u64::from_ne_bytes(chunk));
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            let mut chunk = [0u8; 4];
            chunk.copy_from_slice(&bytes[..4]);
            self.add_to_hash(u64::from(u32::from_ne_bytes(chunk)));
            bytes = &bytes[4..];
        }
        for &b in bytes {
            self.add_to_hash(u64::from(b));
        }
    }
}

/// Fast `FxHashMap` type alias backed by pure-Rust [`FxHasher`].
pub type FxHashMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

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

/// Safe, `BEGIN IMMEDIATE` batched writer with an in-memory `FxHashMap` `node_key -> id` cache.
pub struct HypergraphBatchWriter<'a> {
    conn: &'a mut Connection,
    chunk_size: usize,
    node_cache: FxHashMap<Vec<u8>, String>,
    pending_nodes: Vec<(String, Vec<u8>)>,
    pending_edges: Vec<(String, i64, i64)>,
    pending_incidences: Vec<(String, String, i64)>,
}

impl<'a> HypergraphBatchWriter<'a> {
    /// Create a batch writer pre-hydrated with existing `(key -> id)` node mappings
    /// using the store's configured `batch_chunk_size`.
    pub fn new(store: &'a mut SqliteHyperGraph) -> rusqlite::Result<Self> {
        let chunk_size = store.config().batch_chunk_size.max(MIN_CHUNK_SIZE);
        let mut node_cache = FxHashMap::default();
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

const V2_NODE_COLS: usize = 3;
const V2_EDGE_COLS: usize = 5;
const V2_INC_COLS: usize = 3;
const V2_MAX_CHUNK_ROWS: usize = 256;

/// Monotonic binary RFC 9562 `UUIDv7` batch generator seeded once per writer.
struct BatchUuidV7 {
    base: [u8; UUIDV7_BLOB_LEN],
    counter: u64,
}

impl BatchUuidV7 {
    fn new() -> Self {
        let base = uuid_str_to_blob16(&uuid_v7());
        let counter = u64::from_be_bytes([
            base[8] & 0x3f,
            base[9],
            base[10],
            base[11],
            base[12],
            base[13],
            base[14],
            base[15],
        ]);
        Self { base, counter }
    }

    #[inline]
    fn next_blob16(&mut self) -> [u8; UUIDV7_BLOB_LEN] {
        let mut out = self.base;
        self.counter = self.counter.wrapping_add(1);
        let tail = self.counter.to_be_bytes();
        out[8] = 0x80 | (tail[0] & 0x3f);
        out[9..16].copy_from_slice(&tail[1..8]);
        out
    }
}

/// High-throughput Schema v2 `BEGIN IMMEDIATE` batch writer using an `FxHashMap` node-OID
/// interner and multi-row `INSERT` chunks (`Task 4.2`).
pub struct V2BatchWriter<'a> {
    conn: &'a mut Connection,
    chunk_size: usize,
    next_node_oid: i64,
    next_edge_oid: i64,
    uuid_gen: BatchUuidV7,
    node_oids: FxHashMap<Vec<u8>, i64>,
    pending_nodes: Vec<(i64, [u8; UUIDV7_BLOB_LEN], Vec<u8>)>,
    pending_edges: Vec<(i64, [u8; UUIDV7_BLOB_LEN], i64, i64, i64)>,
    pending_incidences: Vec<(i64, i64, i64)>,
}

impl<'a> V2BatchWriter<'a> {
    /// Create a Schema v2 batch writer pre-hydrated with existing `(key -> oid)` mappings.
    pub fn new(conn: &'a mut Connection, chunk_size: usize) -> rusqlite::Result<Self> {
        ensure_schema_v2(conn)?;
        let mut node_oids = FxHashMap::default();
        {
            let mut stmt = QueryFactory::prepare(conn, QueryFactory::SQL_V2_PRELOAD_NODES)?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(PRELOAD_KEY_COL)?,
                    r.get::<_, i64>(PRELOAD_ID_COL)?,
                ))
            })?;
            for row in rows {
                let (key, oid) = row?;
                node_oids.insert(key, oid);
            }
        }
        let max_node: i64 = conn.query_row(QueryFactory::SQL_V2_MAX_NODE_OID, [], |r| r.get(0))?;
        let max_edge: i64 = conn.query_row(QueryFactory::SQL_V2_MAX_EDGE_OID, [], |r| r.get(0))?;
        Ok(Self {
            conn,
            chunk_size: chunk_size.max(MIN_CHUNK_SIZE),
            next_node_oid: max_node + 1,
            next_edge_oid: max_edge + 1,
            uuid_gen: BatchUuidV7::new(),
            node_oids,
            pending_nodes: Vec::new(),
            pending_edges: Vec::new(),
            pending_incidences: Vec::new(),
        })
    }

    /// Intern `key` in the `FxHashMap` cache and return its 64-bit `oid`.
    pub fn intern_node(&mut self, key: &str) -> i64 {
        let bytes = key.as_bytes();
        if let Some(&existing) = self.node_oids.get(bytes) {
            return existing;
        }
        let oid = self.next_node_oid;
        self.next_node_oid += 1;
        let uuid = self.uuid_gen.next_blob16();
        let key_vec = bytes.to_vec();
        self.node_oids.insert(key_vec.clone(), oid);
        self.pending_nodes.push((oid, uuid, key_vec));
        oid
    }

    /// Queue a Schema v2 hyperedge with hoisted `kind_id` (slot-0 node `oid`) and return its `oid`.
    pub fn queue_edge(&mut self, keys: &[&str], samples: u64, total_ns: u64) -> i64 {
        let edge_oid = self.next_edge_oid;
        self.next_edge_oid += 1;
        let uuid = self.uuid_gen.next_blob16();
        let mut kind_id = 0i64;
        for (pos, key) in keys.iter().enumerate() {
            let n_oid = self.intern_node(key);
            if pos == 0 {
                kind_id = n_oid;
            }
            self.pending_incidences
                .push((edge_oid, i64::try_from(pos).unwrap_or(0), n_oid));
        }
        self.pending_edges.push((
            edge_oid,
            uuid,
            kind_id,
            i64::try_from(samples).unwrap_or(i64::MAX),
            i64::try_from(total_ns).unwrap_or(i64::MAX),
        ));
        edge_oid
    }

    /// Atomically flush all queued Schema v2 rows in multi-row chunks and bump `graph_meta.rev_seq`.
    pub fn flush(&mut self) -> rusqlite::Result<BatchWriteStats> {
        let stats = BatchWriteStats {
            nodes_written: self.pending_nodes.len(),
            edges_written: self.pending_edges.len(),
            incidences_written: self.pending_incidences.len(),
        };
        if stats.nodes_written + stats.edges_written == 0 {
            return Ok(stats);
        }
        let eff_chunk = self.chunk_size.max(V2_MAX_CHUNK_ROWS);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        flush_v2_nodes_chunked(&tx, &self.pending_nodes, eff_chunk)?;
        flush_v2_edges_chunked(&tx, &self.pending_edges, eff_chunk)?;
        flush_v2_incidences_chunked(&tx, &self.pending_incidences, eff_chunk)?;
        let _ = bump_rev_seq(&tx)?;
        tx.commit()?;

        self.pending_nodes.clear();
        self.pending_edges.clear();
        self.pending_incidences.clear();
        Ok(stats)
    }
}

fn flush_v2_nodes_chunked(
    tx: &Transaction<'_>,
    rows: &[(i64, [u8; UUIDV7_BLOB_LEN], Vec<u8>)],
    chunk_size: usize,
) -> rusqlite::Result<()> {
    let mut bind_vals: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk_size * V2_NODE_COLS);
    let full_chunks = rows.chunks_exact(chunk_size);
    let rem = full_chunks.remainder();
    if rows.len() >= chunk_size {
        let sql = build_multi_insert_sql(
            "INSERT OR IGNORE INTO nodes_v2(oid, uuid, key) VALUES ",
            V2_NODE_COLS,
            chunk_size,
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        for chunk in full_chunks {
            bind_vals.clear();
            for (oid, uuid, key) in chunk {
                bind_vals.push(oid);
                bind_vals.push(uuid);
                bind_vals.push(key);
            }
            stmt.execute(params_from_iter(bind_vals.iter().copied()))?;
        }
    }
    if !rem.is_empty() {
        let sql = build_multi_insert_sql(
            "INSERT OR IGNORE INTO nodes_v2(oid, uuid, key) VALUES ",
            V2_NODE_COLS,
            rem.len(),
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        bind_vals.clear();
        for (oid, uuid, key) in rem {
            bind_vals.push(oid);
            bind_vals.push(uuid);
            bind_vals.push(key);
        }
        stmt.execute(params_from_iter(bind_vals.iter().copied()))?;
    }
    Ok(())
}

fn flush_v2_edges_chunked(
    tx: &Transaction<'_>,
    rows: &[(i64, [u8; UUIDV7_BLOB_LEN], i64, i64, i64)],
    chunk_size: usize,
) -> rusqlite::Result<()> {
    let mut bind_vals: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk_size * V2_EDGE_COLS);
    let full_chunks = rows.chunks_exact(chunk_size);
    let rem = full_chunks.remainder();
    if rows.len() >= chunk_size {
        let sql = build_multi_insert_sql(
            "INSERT OR REPLACE INTO edges_v2(oid, uuid, kind_id, samples, total_ns) VALUES ",
            V2_EDGE_COLS,
            chunk_size,
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        for chunk in full_chunks {
            bind_vals.clear();
            for (oid, uuid, kind_id, samples, total_ns) in chunk {
                bind_vals.push(oid);
                bind_vals.push(uuid);
                bind_vals.push(kind_id);
                bind_vals.push(samples);
                bind_vals.push(total_ns);
            }
            stmt.execute(params_from_iter(bind_vals.iter().copied()))?;
        }
    }
    if !rem.is_empty() {
        let sql = build_multi_insert_sql(
            "INSERT OR REPLACE INTO edges_v2(oid, uuid, kind_id, samples, total_ns) VALUES ",
            V2_EDGE_COLS,
            rem.len(),
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        bind_vals.clear();
        for (oid, uuid, kind_id, samples, total_ns) in rem {
            bind_vals.push(oid);
            bind_vals.push(uuid);
            bind_vals.push(kind_id);
            bind_vals.push(samples);
            bind_vals.push(total_ns);
        }
        stmt.execute(params_from_iter(bind_vals.iter().copied()))?;
    }
    Ok(())
}

fn flush_v2_incidences_chunked(
    tx: &Transaction<'_>,
    rows: &[(i64, i64, i64)],
    chunk_size: usize,
) -> rusqlite::Result<()> {
    let mut bind_vals: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(chunk_size * V2_INC_COLS);
    let full_chunks = rows.chunks_exact(chunk_size);
    let rem = full_chunks.remainder();
    if rows.len() >= chunk_size {
        let sql = build_multi_insert_sql(
            "INSERT OR IGNORE INTO incidence_v2(edge_oid, position, node_oid) VALUES ",
            V2_INC_COLS,
            chunk_size,
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        for chunk in full_chunks {
            bind_vals.clear();
            for (e_oid, pos, n_oid) in chunk {
                bind_vals.push(e_oid);
                bind_vals.push(pos);
                bind_vals.push(n_oid);
            }
            stmt.execute(params_from_iter(bind_vals.iter().copied()))?;
        }
    }
    if !rem.is_empty() {
        let sql = build_multi_insert_sql(
            "INSERT OR IGNORE INTO incidence_v2(edge_oid, position, node_oid) VALUES ",
            V2_INC_COLS,
            rem.len(),
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        bind_vals.clear();
        for (e_oid, pos, n_oid) in rem {
            bind_vals.push(e_oid);
            bind_vals.push(pos);
            bind_vals.push(n_oid);
        }
        stmt.execute(params_from_iter(bind_vals.iter().copied()))?;
    }
    Ok(())
}
