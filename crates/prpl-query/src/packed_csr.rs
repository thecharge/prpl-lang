//! Disposable, revision-bound dual-orientation Packed CSR hypergraph projection (Tasks 6.1–6.10).
//!
//! `SQLite` remains the single durable source of truth. `PackedCsrGraph` projects
//! `(nodes, edges, incidence)` into cache-friendly dense `u32` CSR arrays with typed
//! edge-kind/observation side arrays and sorted add/delete delta overlays, failing closed
//! on any database revision mismatch.

use crate::sqlite_store::SqliteHyperGraph;
use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DEP, EDGE_IDX_FILE, EDGE_IDX_FN, EDGE_IDX_MUT_SITE,
    EDGE_IDX_SECURITY, EDGE_RUN_FUZZ_TRACE, EDGE_RUN_GATE, EDGE_RUN_MUTANT,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io;

/// Edge-kind discriminant constants stored in `PackedCsrGraph::edge_kinds` (`Task 6.8`).
pub mod edge_kind {
    /// Unclassified edge kind.
    pub const UNKNOWN: u8 = 0;
    /// `idx:file`
    pub const IDX_FILE: u8 = 1;
    /// `idx:dep`
    pub const IDX_DEP: u8 = 2;
    /// `idx:fn`
    pub const IDX_FN: u8 = 3;
    /// `idx:c11_sink`
    pub const IDX_C11_SINK: u8 = 4;
    /// `idx:security`
    pub const IDX_SECURITY: u8 = 5;
    /// `idx:loop_leak`
    pub const IDX_LOOP_LEAK: u8 = 6;
    /// `idx:call`
    pub const IDX_CALL: u8 = 7;
    /// `idx:covers`
    pub const IDX_COVERS: u8 = 8;
    /// `idx:mut_site`
    pub const IDX_MUT_SITE: u8 = 9;
    /// `run:fuzz_trace`
    pub const RUN_FUZZ_TRACE: u8 = 10;
    /// `run:gate`
    pub const RUN_GATE: u8 = 11;
    /// `run:mutant`
    pub const RUN_MUTANT: u8 = 12;
    /// `obs:*` dynamic observation
    pub const OBS: u8 = 13;
    /// `idx:sec_entry`
    pub const IDX_SEC_ENTRY: u8 = 14;
    /// `idx:sec_validator`
    pub const IDX_SEC_VALIDATOR: u8 = 15;
    /// `idx:sec_sink`
    pub const IDX_SEC_SINK: u8 = 16;
}

const EDGE_KIND_TABLE: &[(&str, u8)] = &[
    (EDGE_IDX_FILE, edge_kind::IDX_FILE),
    (EDGE_IDX_DEP, edge_kind::IDX_DEP),
    (EDGE_IDX_FN, edge_kind::IDX_FN),
    (EDGE_IDX_C11_SINK, edge_kind::IDX_C11_SINK),
    (EDGE_IDX_SECURITY, edge_kind::IDX_SECURITY),
    ("idx:loop_leak", edge_kind::IDX_LOOP_LEAK),
    ("idx:call", edge_kind::IDX_CALL),
    ("idx:covers", edge_kind::IDX_COVERS),
    (EDGE_IDX_MUT_SITE, edge_kind::IDX_MUT_SITE),
    (EDGE_RUN_FUZZ_TRACE, edge_kind::RUN_FUZZ_TRACE),
    (EDGE_RUN_GATE, edge_kind::RUN_GATE),
    (EDGE_RUN_MUTANT, edge_kind::RUN_MUTANT),
    ("idx:sec_entry", edge_kind::IDX_SEC_ENTRY),
    ("idx:sec_validator", edge_kind::IDX_SEC_VALIDATOR),
    ("idx:sec_sink", edge_kind::IDX_SEC_SINK),
];

/// Map a slot-0 hyperedge kind key string to its compact `u8` discriminant (`Task 6.8`).
#[must_use]
pub fn classify_edge_kind(kind_key: &str) -> u8 {
    if let Some(&(_, code)) = EDGE_KIND_TABLE.iter().find(|&&(k, _)| k == kind_key) {
        return code;
    }
    if kind_key.starts_with("obs:") {
        edge_kind::OBS
    } else {
        edge_kind::UNKNOWN
    }
}

/// Incremental edge addition stored in the delta overlay (`Task 6.5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeltaAddedEdge {
    /// Assigned dense edge ordinal (`>= base_edge_count`).
    pub edge_ord: u32,
    /// `UUIDv7` edge identifier.
    pub edge_id: String,
    /// Typed edge-kind discriminant.
    pub kind: u8,
    /// Sample counter.
    pub samples: u64,
    /// Elapsed nanoseconds counter.
    pub total_ns: u64,
    /// Sorted `(node_ord, position)` incidences.
    pub nodes: Vec<(u32, u16)>,
}

/// Verification report emitted by `prpl graph verify-csr` (`Task 6.10`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CsrVerifyReport {
    /// Whether `PackedCsrGraph` passed lossless bijection and revision checks against `SQLite`.
    pub passed: bool,
    /// Verification status (`"ok"`, `"unpopulated_store"`, or `"mismatch"`).
    pub status: String,
    /// Active `SQLite` authority revision token.
    pub db_revision: String,
    /// Node count verified in both `SQLite` and CSR.
    pub nodes: usize,
    /// Edge count verified in both `SQLite` and CSR.
    pub edges: usize,
    /// Incidence count verified in both `SQLite` and CSR.
    pub incidence: usize,
    /// Raw CSR topology buffer size in bytes.
    pub payload_bytes: usize,
    /// Total heap size in bytes including UUID/key ID maps and side arrays.
    pub total_bytes: usize,
    /// Deterministic SHA-256 topology checksum.
    pub topology_checksum: String,
}

/// Dual-orientation Compressed Sparse Row (CSR) projection of a [`SqliteHyperGraph`].
#[derive(Debug, Clone)]
pub struct PackedCsrGraph {
    /// Dense `u32` node ordinal -> `UUIDv7` node ID.
    pub node_ids: Vec<String>,
    /// Dense `u32` node ordinal -> UTF-8 node key string.
    pub node_keys: Vec<String>,
    /// Dense `u32` edge ordinal -> `UUIDv7` edge ID.
    pub edge_ids: Vec<String>,
    /// `UUIDv7` node ID -> dense `u32` node ordinal.
    pub node_to_ord: HashMap<String, u32>,
    /// UTF-8 node key -> dense `u32` node ordinal.
    pub key_to_node_ord: HashMap<String, u32>,
    /// `UUIDv7` edge ID -> dense `u32` edge ordinal.
    pub edge_to_ord: HashMap<String, u32>,
    /// CSR row offsets for node-to-edge incidence (length `node_ids.len() + 1`).
    pub node_edge_offsets: Vec<u32>,
    /// Packed `(edge_ord, position)` entries for node-to-edge incidence.
    pub node_edge_entries: Vec<(u32, u16)>,
    /// CSR row offsets for edge-to-node incidence (length `edge_ids.len() + 1`).
    pub edge_node_offsets: Vec<u32>,
    /// Packed `(node_ord, position)` entries for edge-to-node incidence.
    pub edge_node_entries: Vec<(u32, u16)>,
    /// Typed edge-kind discriminant side array indexed by `edge_ord` (`Task 6.8`).
    pub edge_kinds: Vec<u8>,
    /// Edge `samples` side array indexed by `edge_ord` (`Task 6.8`).
    pub samples: Vec<u64>,
    /// Edge `total_ns` side array indexed by `edge_ord` (`Task 6.8`).
    pub total_ns: Vec<u64>,
    /// Sorted delta-added edges overlay (`Task 6.5`).
    pub delta_added_edges: Vec<DeltaAddedEdge>,
    /// Sorted `(node_ord, edge_ord, position)` delta-added node incidences (`Task 6.5`).
    pub delta_node_added: Vec<(u32, u32, u16)>,
    /// Sorted deleted `edge_ord`s overlay (`Task 6.5`).
    pub delta_deleted_edges: Vec<u32>,
    /// `SQLite` authority revision token bound to `(node_count, edge_count, max_edge_id)`.
    pub db_revision: String,
}

impl PackedCsrGraph {
    /// Compute the deterministic `SQLite` authority revision token from
    /// `(node_count, edge_count, max_edge_id)`.
    pub fn compute_db_revision(store: &SqliteHyperGraph) -> io::Result<String> {
        let mut node_stmt = crate::sqlite_store::QueryFactory::prepare(
            store.conn(),
            crate::sqlite_store::QueryFactory::SQL_COUNT_NODES,
        )
        .map_err(sqlite_to_io)?;
        let node_count: i64 = node_stmt
            .query_row([], |r| r.get(0))
            .map_err(sqlite_to_io)?;
        let mut edge_stmt = crate::sqlite_store::QueryFactory::prepare(
            store.conn(),
            crate::sqlite_store::QueryFactory::SQL_EDGE_REVISION_SUMMARY,
        )
        .map_err(sqlite_to_io)?;
        let (edge_count, max_edge_id): (i64, String) = edge_stmt
            .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(sqlite_to_io)?;
        Ok(format!("{node_count}:{edge_count}:{max_edge_id}"))
    }

    /// Build a fresh, lossless dual-orientation CSR projection from `store` inside a
    /// consistent `SQLite` WAL read snapshot so concurrent writers cannot cause dangling
    /// incidence references between table reads.
    pub fn from_sqlite(store: &SqliteHyperGraph) -> io::Result<Self> {
        let snap = ReadSnapshotGuard::begin(store.conn())?;
        let db_revision = Self::compute_db_revision(store)?;
        let (node_ids, node_keys, node_to_ord, key_to_node_ord) = load_node_table(store)?;
        let (edge_ids, edge_to_ord, samples, total_ns) = load_edge_table(store)?;

        let mut node_adj: Vec<Vec<(u32, u16)>> = vec![Vec::new(); node_ids.len()];
        let mut edge_adj: Vec<Vec<(u32, u16)>> = vec![Vec::new(); edge_ids.len()];
        let mut edge_kinds = vec![edge_kind::UNKNOWN; edge_ids.len()];
        load_incidence_buckets(
            store,
            &node_to_ord,
            &edge_to_ord,
            &node_keys,
            &mut node_adj,
            &mut edge_adj,
            &mut edge_kinds,
        )?;
        drop(snap);

        for adj in &mut node_adj {
            adj.sort_unstable();
        }
        for adj in &mut edge_adj {
            adj.sort_unstable_by_key(|&(node_ord, pos)| (pos, node_ord));
        }

        let (node_edge_offsets, node_edge_entries) = pack_csr(&node_adj)?;
        let (edge_node_offsets, edge_node_entries) = pack_csr(&edge_adj)?;

        Ok(Self {
            node_ids,
            node_keys,
            edge_ids,
            node_to_ord,
            key_to_node_ord,
            edge_to_ord,
            node_edge_offsets,
            node_edge_entries,
            edge_node_offsets,
            edge_node_entries,
            edge_kinds,
            samples,
            total_ns,
            delta_added_edges: Vec::new(),
            delta_node_added: Vec::new(),
            delta_deleted_edges: Vec::new(),
            db_revision,
        })
    }

    /// Fail closed with `io::ErrorKind::InvalidData` if `store` has mutated since projection.
    pub fn verify_revision(&self, store: &SqliteHyperGraph) -> io::Result<()> {
        let current = Self::compute_db_revision(store)?;
        if current != self.db_revision {
            let msg = format!(
                "stale PackedCsrGraph revision: projected='{}', current='{}'",
                self.db_revision, current
            );
            return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
        }
        Ok(())
    }

    /// Exact byte size of the packed dual-orientation CSR topology buffers and side arrays.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        self.node_edge_offsets.len() * std::mem::size_of::<u32>()
            + self.node_edge_entries.len() * std::mem::size_of::<(u32, u16)>()
            + self.edge_node_offsets.len() * std::mem::size_of::<u32>()
            + self.edge_node_entries.len() * std::mem::size_of::<(u32, u16)>()
            + self.edge_kinds.len() * std::mem::size_of::<u8>()
            + self.samples.len() * std::mem::size_of::<u64>()
            + self.total_ns.len() * std::mem::size_of::<u64>()
    }

    /// Total in-memory footprint including CSR buffers, side arrays, UUID/key tables, and hash maps.
    #[must_use]
    pub fn total_memory_bytes(&self) -> usize {
        let vec_str_bytes = |v: &[String]| -> usize {
            std::mem::size_of_val(v) + v.iter().map(String::len).sum::<usize>()
        };
        let map_bytes = |m: &HashMap<String, u32>| -> usize {
            m.capacity() * (std::mem::size_of::<String>() + std::mem::size_of::<u32>() + 8)
                + m.keys().map(String::len).sum::<usize>()
        };
        self.payload_bytes()
            + vec_str_bytes(&self.node_ids)
            + vec_str_bytes(&self.node_keys)
            + vec_str_bytes(&self.edge_ids)
            + map_bytes(&self.node_to_ord)
            + map_bytes(&self.key_to_node_ord)
            + map_bytes(&self.edge_to_ord)
    }

    /// Return all `(edge_ord, position)` incidences attached to `node_ord`.
    #[must_use]
    pub fn edges_for_node(&self, node_ord: u32) -> &[(u32, u16)] {
        slice_csr(&self.node_edge_offsets, &self.node_edge_entries, node_ord)
    }

    /// Return all `(node_ord, position)` incidences attached to `edge_ord`, ordered by `position`.
    #[must_use]
    pub fn nodes_for_edge(&self, edge_ord: u32) -> &[(u32, u16)] {
        slice_csr(&self.edge_node_offsets, &self.edge_node_entries, edge_ord)
    }

    /// O(deg) kind-filtered traversal over edges attached to `node_ord` (`Task 6.8`).
    pub fn edges_for_node_of_kind(&self, node_ord: u32, kind: u8) -> Vec<(u32, u16)> {
        let mut out = Vec::new();
        for &(e_ord, pos) in self.edges_for_node(node_ord) {
            if !self.is_edge_deleted(e_ord)
                && self.edge_kinds.get(e_ord as usize).copied() == Some(kind)
            {
                out.push((e_ord, pos));
            }
        }
        let start = self
            .delta_node_added
            .partition_point(|&(n, _, _)| n < node_ord);
        for &(n, e_ord, pos) in &self.delta_node_added[start..] {
            if n != node_ord {
                break;
            }
            if !self.is_edge_deleted(e_ord) && self.edge_kind_of(e_ord) == kind {
                out.push((e_ord, pos));
            }
        }
        out
    }

    /// Return the edge-kind discriminant for any base or delta-added `edge_ord`.
    #[must_use]
    pub fn edge_kind_of(&self, edge_ord: u32) -> u8 {
        if let Some(&k) = self.edge_kinds.get(edge_ord as usize) {
            return k;
        }
        let base_len = self.edge_ids.len();
        let delta_idx = (edge_ord as usize).saturating_sub(base_len);
        self.delta_added_edges
            .get(delta_idx)
            .map_or(edge_kind::UNKNOWN, |d| d.kind)
    }

    /// Return `true` if `edge_ord` was marked deleted in the sorted delta overlay (`Task 6.5`).
    #[must_use]
    pub fn is_edge_deleted(&self, edge_ord: u32) -> bool {
        self.delta_deleted_edges.binary_search(&edge_ord).is_ok()
    }

    /// Apply an incremental edge addition to the sorted delta overlay (`Task 6.5`).
    pub fn apply_add_edge(
        &mut self,
        edge_id: String,
        kind: u8,
        samples: u64,
        total_ns: u64,
        nodes: &[(u32, u16)],
    ) -> u32 {
        let edge_ord =
            u32::try_from(self.edge_ids.len() + self.delta_added_edges.len()).unwrap_or(u32::MAX);
        let mut sorted_nodes = nodes.to_vec();
        sorted_nodes.sort_unstable_by_key(|&(n, pos)| (pos, n));
        for &(n_ord, pos) in &sorted_nodes {
            let entry = (n_ord, edge_ord, pos);
            let idx = self.delta_node_added.partition_point(|&x| x < entry);
            self.delta_node_added.insert(idx, entry);
        }
        self.delta_added_edges.push(DeltaAddedEdge {
            edge_ord,
            edge_id,
            kind,
            samples,
            total_ns,
            nodes: sorted_nodes,
        });
        edge_ord
    }

    /// Mark `edge_ord` deleted in the sorted delta overlay (`Task 6.5`).
    pub fn apply_delete_edge(&mut self, edge_ord: u32) -> bool {
        match self.delta_deleted_edges.binary_search(&edge_ord) {
            Ok(_) => false,
            Err(idx) => {
                self.delta_deleted_edges.insert(idx, edge_ord);
                true
            }
        }
    }

    /// Return `true` when delta overlay mutations exceed `threshold` fraction of base edges (`Task 6.5`).
    #[must_use]
    pub fn needs_rebuild(&self, threshold: f64) -> bool {
        let base = self.edge_ids.len().max(1);
        let delta = self.delta_added_edges.len() + self.delta_deleted_edges.len();
        #[allow(clippy::cast_precision_loss)]
        let ratio = (delta as f64) / (base as f64);
        ratio >= threshold
    }

    /// Effective `(edge_ord, position)` incidences for `node_ord` merging base CSR + delta overlays.
    #[must_use]
    pub fn effective_edges_for_node(&self, node_ord: u32) -> Vec<(u32, u16)> {
        let mut out: Vec<(u32, u16)> = self
            .edges_for_node(node_ord)
            .iter()
            .copied()
            .filter(|&(e_ord, _)| !self.is_edge_deleted(e_ord))
            .collect();
        let start = self
            .delta_node_added
            .partition_point(|&(n, _, _)| n < node_ord);
        for &(n, e_ord, pos) in &self.delta_node_added[start..] {
            if n != node_ord {
                break;
            }
            if !self.is_edge_deleted(e_ord) {
                out.push((e_ord, pos));
            }
        }
        out.sort_unstable();
        out
    }

    /// Effective `(node_ord, position)` incidences for `edge_ord` merging base CSR + delta overlays.
    #[must_use]
    pub fn effective_nodes_for_edge(&self, edge_ord: u32) -> &[(u32, u16)] {
        if self.is_edge_deleted(edge_ord) {
            return &[];
        }
        if (edge_ord as usize) < self.edge_ids.len() {
            return self.nodes_for_edge(edge_ord);
        }
        let delta_idx = (edge_ord as usize) - self.edge_ids.len();
        self.delta_added_edges
            .get(delta_idx)
            .map_or(&[], |d| d.nodes.as_slice())
    }

    /// Compute a deterministic SHA-256 checksum over both packed CSR orientations.
    #[must_use]
    pub fn topology_checksum(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.db_revision.as_bytes());
        hash_u32_slice(&mut h, &self.node_edge_offsets);
        hash_entry_slice(&mut h, &self.node_edge_entries);
        hash_u32_slice(&mut h, &self.edge_node_offsets);
        hash_entry_slice(&mut h, &self.edge_node_entries);
        h.update(&self.edge_kinds);
        format!("{:x}", h.finalize())
    }
}

/// Verify cold `SQLite` authority vs fresh `PackedCsrGraph` bijection and revision (`Task 6.10`).
pub fn verify_csr_parity(store: &SqliteHyperGraph) -> io::Result<CsrVerifyReport> {
    let csr = PackedCsrGraph::from_sqlite(store)?;
    csr.verify_revision(store)?;
    let mut inc_stmt = crate::sqlite_store::QueryFactory::prepare(
        store.conn(),
        crate::sqlite_store::QueryFactory::SQL_COUNT_INCIDENCE,
    )
    .map_err(sqlite_to_io)?;
    let sql_inc_count: i64 = inc_stmt.query_row([], |r| r.get(0)).map_err(sqlite_to_io)?;
    let expected_inc = usize::try_from(sql_inc_count).unwrap_or(0);
    let unpopulated = csr.node_ids.is_empty();
    let passed = !unpopulated
        && csr.node_edge_entries.len() == expected_inc
        && csr.edge_node_entries.len() == expected_inc
        && csr.edge_kinds.len() == csr.edge_ids.len();
    let status = if unpopulated {
        "unpopulated_store"
    } else if passed {
        "ok"
    } else {
        "mismatch"
    }
    .to_string();
    Ok(CsrVerifyReport {
        passed,
        status,
        db_revision: csr.db_revision.clone(),
        nodes: csr.node_ids.len(),
        edges: csr.edge_ids.len(),
        incidence: csr.node_edge_entries.len(),
        payload_bytes: csr.payload_bytes(),
        total_bytes: csr.total_memory_bytes(),
        topology_checksum: csr.topology_checksum(),
    })
}

type NodeTable = (
    Vec<String>,
    Vec<String>,
    HashMap<String, u32>,
    HashMap<String, u32>,
);

fn load_node_table(store: &SqliteHyperGraph) -> io::Result<NodeTable> {
    let mut stmt = crate::sqlite_store::QueryFactory::prepare(
        store.conn(),
        crate::sqlite_store::QueryFactory::SQL_CSR_NODE_TABLE,
    )
    .map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(sqlite_to_io)?;
    let mut ids = Vec::new();
    let mut keys = Vec::new();
    let mut id_map = HashMap::new();
    let mut key_map = HashMap::new();
    for row in rows {
        let (id, key) = row.map_err(sqlite_to_io)?;
        let ord =
            u32::try_from(ids.len()).map_err(|_| invalid_data("ordinal overflow".to_string()))?;
        id_map.insert(id.clone(), ord);
        key_map.insert(key.clone(), ord);
        ids.push(id);
        keys.push(key);
    }
    Ok((ids, keys, id_map, key_map))
}

struct ReadSnapshotGuard<'a> {
    conn: &'a rusqlite::Connection,
    started: bool,
}

impl<'a> ReadSnapshotGuard<'a> {
    fn begin(conn: &'a rusqlite::Connection) -> io::Result<Self> {
        if conn.is_autocommit() {
            conn.execute_batch("BEGIN DEFERRED").map_err(sqlite_to_io)?;
            Ok(Self {
                conn,
                started: true,
            })
        } else {
            Ok(Self {
                conn,
                started: false,
            })
        }
    }
}

impl Drop for ReadSnapshotGuard<'_> {
    fn drop(&mut self) {
        if self.started {
            let _ = self.conn.execute_batch("COMMIT");
        }
    }
}

type EdgeTable = (Vec<String>, HashMap<String, u32>, Vec<u64>, Vec<u64>);

fn load_edge_table(store: &SqliteHyperGraph) -> io::Result<EdgeTable> {
    let mut stmt = crate::sqlite_store::QueryFactory::prepare(
        store.conn(),
        crate::sqlite_store::QueryFactory::SQL_CSR_EDGE_TABLE,
    )
    .map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(sqlite_to_io)?;
    let mut ids = Vec::new();
    let mut id_map = HashMap::new();
    let mut samples = Vec::new();
    let mut total_ns = Vec::new();
    for row in rows {
        let (id, s, ns) = row.map_err(sqlite_to_io)?;
        let ord =
            u32::try_from(ids.len()).map_err(|_| invalid_data("ordinal overflow".to_string()))?;
        id_map.insert(id.clone(), ord);
        ids.push(id);
        samples.push(u64::try_from(s).unwrap_or(0));
        total_ns.push(u64::try_from(ns).unwrap_or(0));
    }
    Ok((ids, id_map, samples, total_ns))
}

fn load_incidence_buckets(
    store: &SqliteHyperGraph,
    node_to_ord: &HashMap<String, u32>,
    edge_to_ord: &HashMap<String, u32>,
    node_keys: &[String],
    node_adj: &mut [Vec<(u32, u16)>],
    edge_adj: &mut [Vec<(u32, u16)>],
    edge_kinds: &mut [u8],
) -> io::Result<()> {
    let mut stmt = crate::sqlite_store::QueryFactory::prepare(
        store.conn(),
        crate::sqlite_store::QueryFactory::SQL_CSR_INCIDENCE_TABLE,
    )
    .map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(sqlite_to_io)?;

    for row in rows {
        let (edge_id, node_id, pos_raw) = row.map_err(sqlite_to_io)?;
        let Some(&edge_ord) = edge_to_ord.get(&edge_id) else {
            return Err(invalid_data(format!(
                "dangling incidence edge_id '{edge_id}'"
            )));
        };
        let Some(&node_ord) = node_to_ord.get(&node_id) else {
            return Err(invalid_data(format!(
                "dangling incidence node_id '{node_id}'"
            )));
        };
        let pos = u16::try_from(pos_raw)
            .map_err(|_| invalid_data(format!("invalid incidence position {pos_raw}")))?;
        if pos == 0 {
            edge_kinds[edge_ord as usize] = classify_edge_kind(&node_keys[node_ord as usize]);
        }
        node_adj[node_ord as usize].push((edge_ord, pos));
        edge_adj[edge_ord as usize].push((node_ord, pos));
    }
    Ok(())
}

type CsrBuffers = (Vec<u32>, Vec<(u32, u16)>);

fn pack_csr(buckets: &[Vec<(u32, u16)>]) -> io::Result<CsrBuffers> {
    let total: usize = buckets.iter().map(Vec::len).sum();
    let mut offsets = Vec::with_capacity(buckets.len() + 1);
    let mut entries = Vec::with_capacity(total);
    offsets.push(0);
    for bucket in buckets {
        entries.extend_from_slice(bucket);
        let off = u32::try_from(entries.len())
            .map_err(|_| invalid_data("CSR offset overflow".to_string()))?;
        offsets.push(off);
    }
    Ok((offsets, entries))
}

fn slice_csr<'a>(offsets: &[u32], entries: &'a [(u32, u16)], ord: u32) -> &'a [(u32, u16)] {
    let idx = ord as usize;
    if idx + 1 >= offsets.len() {
        return &[];
    }
    let start = offsets[idx] as usize;
    let end = offsets[idx + 1] as usize;
    &entries[start..end]
}

fn hash_u32_slice(h: &mut Sha256, data: &[u32]) {
    for &v in data {
        h.update(v.to_le_bytes());
    }
}

fn hash_entry_slice(h: &mut Sha256, data: &[(u32, u16)]) {
    for &(ord, pos) in data {
        h.update(ord.to_le_bytes());
        h.update(pos.to_le_bytes());
    }
}

fn invalid_data(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

#[allow(clippy::needless_pass_by_value)]
fn sqlite_to_io(err: rusqlite::Error) -> io::Error {
    io::Error::other(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn temp_store(tag: &str) -> (SqliteHyperGraph, prpl_test_support::TempWorkspace) {
        let ws = prpl_test_support::TempWorkspace::new(&format!("csr_{tag}"));
        let path = ws.path().join("store.sqlite");
        let store = SqliteHyperGraph::open(&path).expect("open store");
        (store, ws)
    }

    fn sqlite_incidences(store: &SqliteHyperGraph) -> BTreeSet<(String, String, u16)> {
        let mut stmt = crate::sqlite_store::QueryFactory::prepare(
            store.conn(),
            crate::sqlite_store::QueryFactory::SQL_CSR_INCIDENCE_TABLE,
        )
        .unwrap();
        stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                u16::try_from(r.get::<_, i64>(2)?).unwrap(),
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    #[test]
    fn lossless_bijection_in_both_orientations() {
        let (store, _ws) = temp_store("bijection");
        store
            .record_edge(&["idx:dep", "file:a.prpl", "file:b.prpl"], 1, 10)
            .unwrap();
        store
            .record_edge(
                &["idx:fn", "file:a.prpl", "fn:a.prpl::main", "sig:main"],
                1,
                25,
            )
            .unwrap();
        store
            .record_edge(&["idx:dep", "file:b.prpl", "file:c.prpl"], 1, 5)
            .unwrap();

        let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
        csr.verify_revision(&store).unwrap();
        assert!(csr.payload_bytes() > 0);

        let expected = sqlite_incidences(&store);

        let mut from_edge_to_node = BTreeSet::new();
        for (e_ord, eid) in csr.edge_ids.iter().enumerate() {
            let e_ord_u32 = u32::try_from(e_ord).unwrap();
            for &(n_ord, pos) in csr.nodes_for_edge(e_ord_u32) {
                from_edge_to_node.insert((eid.clone(), csr.node_ids[n_ord as usize].clone(), pos));
            }
        }
        assert_eq!(from_edge_to_node, expected);

        let mut from_node_to_edge = BTreeSet::new();
        for (n_ord, nid) in csr.node_ids.iter().enumerate() {
            let n_ord_u32 = u32::try_from(n_ord).unwrap();
            for &(e_ord, pos) in csr.edges_for_node(n_ord_u32) {
                from_node_to_edge.insert((csr.edge_ids[e_ord as usize].clone(), nid.clone(), pos));
            }
        }
        assert_eq!(from_node_to_edge, expected);
    }

    #[test]
    fn stale_revision_fails_closed_after_edge_insert() {
        let (store, _ws) = temp_store("stale");
        store
            .record_edge(&["idx:dep", "file:x.prpl", "file:y.prpl"], 1, 1)
            .unwrap();
        let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
        csr.verify_revision(&store).unwrap();

        store
            .record_edge(&["idx:dep", "file:y.prpl", "file:z.prpl"], 1, 1)
            .unwrap();
        let err = csr.verify_revision(&store).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn deterministic_checksum_on_repeated_sweeps() {
        let (store, _ws) = temp_store("det");
        for i in 0..8 {
            let a = format!("file:f{i}.prpl");
            let b = format!("file:f{}.prpl", i + 1);
            store.record_edge(&["idx:dep", &a, &b], 1, 0).unwrap();
        }
        let csr1 = PackedCsrGraph::from_sqlite(&store).unwrap();
        let csr2 = PackedCsrGraph::from_sqlite(&store).unwrap();
        assert_eq!(csr1.topology_checksum(), csr2.topology_checksum());
        assert_eq!(csr1.payload_bytes(), csr2.payload_bytes());
        assert_eq!(csr1.node_edge_offsets, csr2.node_edge_offsets);
        assert_eq!(csr1.node_edge_entries, csr2.node_edge_entries);
        assert_eq!(csr1.edge_node_offsets, csr2.edge_node_offsets);
        assert_eq!(csr1.edge_node_entries, csr2.edge_node_entries);
    }

    #[test]
    fn delta_overlay_add_delete_matches_fresh_csr_and_side_arrays() {
        let (store, _ws) = temp_store("delta");
        let e1 = store
            .record_edge(&["idx:dep", "crate:a", "crate:b"], 3, 120)
            .unwrap();
        let _e2 = store
            .record_edge(&["idx:fn", "file:a.rs", "fn:a.rs::f"], 1, 15)
            .unwrap();
        let mut csr = PackedCsrGraph::from_sqlite(&store).unwrap();
        assert_eq!(csr.edge_kinds.len(), 2);
        assert_eq!(csr.samples[csr.edge_to_ord[&e1] as usize], 3);
        assert_eq!(csr.total_ns[csr.edge_to_ord[&e1] as usize], 120);

        let n_kind = csr.key_to_node_ord["idx:dep"];
        let n_a = csr.key_to_node_ord["crate:a"];
        let n_b = csr.key_to_node_ord["crate:b"];
        let e1_ord = csr.edge_to_ord[&e1];

        // Delete e1 and add a new reverse dep edge in delta overlay.
        assert!(csr.apply_delete_edge(e1_ord));
        assert!(!csr.apply_delete_edge(e1_ord));
        let new_ord = csr.apply_add_edge(
            "delta-edge-1".to_string(),
            edge_kind::IDX_DEP,
            5,
            50,
            &[(n_kind, 0), (n_b, 1), (n_a, 2)],
        );
        assert!(csr.needs_rebuild(0.5));
        assert!(csr.effective_nodes_for_edge(e1_ord).is_empty());
        assert_eq!(
            csr.effective_nodes_for_edge(new_ord),
            &[(n_kind, 0), (n_b, 1), (n_a, 2)]
        );
        assert_eq!(
            csr.edges_for_node_of_kind(n_b, edge_kind::IDX_DEP),
            vec![(new_ord, 1)]
        );
        assert_eq!(csr.effective_edges_for_node(n_a), vec![(new_ord, 2)]);

        let rep = verify_csr_parity(&store).unwrap();
        assert!(rep.passed);
        assert!(rep.total_bytes >= rep.payload_bytes);
    }
}
