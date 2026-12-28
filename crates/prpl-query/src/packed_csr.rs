//! Disposable, revision-bound dual-orientation Packed CSR hypergraph projection (Task 6.1).
//!
//! `SQLite` remains the single durable source of truth. `PackedCsrGraph` projects
//! `(nodes, edges, incidence)` into cache-friendly dense `u32` CSR arrays for fast
//! read-only traversals and fails closed on any database revision mismatch.

use crate::sqlite_store::SqliteHyperGraph;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io;

/// Dual-orientation Compressed Sparse Row (CSR) projection of a [`SqliteHyperGraph`].
#[derive(Debug, Clone)]
pub struct PackedCsrGraph {
    /// Dense `u32` node ordinal -> `UUIDv7` node ID.
    pub node_ids: Vec<String>,
    /// Dense `u32` edge ordinal -> `UUIDv7` edge ID.
    pub edge_ids: Vec<String>,
    /// `UUIDv7` node ID -> dense `u32` node ordinal.
    pub node_to_ord: HashMap<String, u32>,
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
    /// `SQLite` authority revision token bound to `(node_count, edge_count, max_edge_id)`.
    pub db_revision: String,
}

impl PackedCsrGraph {
    /// Compute the deterministic `SQLite` authority revision token from
    /// `(node_count, edge_count, max_edge_id)`.
    pub fn compute_db_revision(store: &SqliteHyperGraph) -> io::Result<String> {
        let node_count: i64 = store
            .conn()
            .query_row("SELECT COUNT(*) FROM nodes", [], |r| r.get(0))
            .map_err(sqlite_to_io)?;
        let (edge_count, max_edge_id): (i64, String) = store
            .conn()
            .query_row(
                "SELECT COUNT(*), COALESCE(MAX(id), '') FROM edges",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(sqlite_to_io)?;
        Ok(format!("{node_count}:{edge_count}:{max_edge_id}"))
    }

    /// Build a fresh, lossless dual-orientation CSR projection from `store`.
    pub fn from_sqlite(store: &SqliteHyperGraph) -> io::Result<Self> {
        let db_revision = Self::compute_db_revision(store)?;
        let (node_ids, node_to_ord) =
            load_ordinal_table(store, "SELECT id FROM nodes ORDER BY id")?;
        let (edge_ids, edge_to_ord) =
            load_ordinal_table(store, "SELECT id FROM edges ORDER BY id")?;

        let mut node_adj: Vec<Vec<(u32, u16)>> = vec![Vec::new(); node_ids.len()];
        let mut edge_adj: Vec<Vec<(u32, u16)>> = vec![Vec::new(); edge_ids.len()];
        load_incidence_buckets(
            store,
            &node_to_ord,
            &edge_to_ord,
            &mut node_adj,
            &mut edge_adj,
        )?;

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
            edge_ids,
            node_to_ord,
            edge_to_ord,
            node_edge_offsets,
            node_edge_entries,
            edge_node_offsets,
            edge_node_entries,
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

    /// Exact byte size of the packed dual-orientation CSR topology buffers.
    #[must_use]
    pub fn payload_bytes(&self) -> usize {
        self.node_edge_offsets.len() * std::mem::size_of::<u32>()
            + self.node_edge_entries.len() * std::mem::size_of::<(u32, u16)>()
            + self.edge_node_offsets.len() * std::mem::size_of::<u32>()
            + self.edge_node_entries.len() * std::mem::size_of::<(u32, u16)>()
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

    /// Compute a deterministic SHA-256 checksum over both packed CSR orientations.
    #[must_use]
    pub fn topology_checksum(&self) -> String {
        let mut h = Sha256::new();
        h.update(self.db_revision.as_bytes());
        hash_u32_slice(&mut h, &self.node_edge_offsets);
        hash_entry_slice(&mut h, &self.node_edge_entries);
        hash_u32_slice(&mut h, &self.edge_node_offsets);
        hash_entry_slice(&mut h, &self.edge_node_entries);
        format!("{:x}", h.finalize())
    }
}

fn load_ordinal_table(
    store: &SqliteHyperGraph,
    sql: &str,
) -> io::Result<(Vec<String>, HashMap<String, u32>)> {
    let mut stmt = store.conn().prepare(sql).map_err(sqlite_to_io)?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sqlite_to_io)?;
    let mut ids = Vec::new();
    let mut map = HashMap::new();
    for row in rows {
        let id = row.map_err(sqlite_to_io)?;
        let ord =
            u32::try_from(ids.len()).map_err(|_| invalid_data("ordinal overflow".to_string()))?;
        map.insert(id.clone(), ord);
        ids.push(id);
    }
    Ok((ids, map))
}

fn load_incidence_buckets(
    store: &SqliteHyperGraph,
    node_to_ord: &HashMap<String, u32>,
    edge_to_ord: &HashMap<String, u32>,
    node_adj: &mut [Vec<(u32, u16)>],
    edge_adj: &mut [Vec<(u32, u16)>],
) -> io::Result<()> {
    let mut stmt = store
        .conn()
        .prepare("SELECT edge_id, node_id, position FROM incidence ORDER BY edge_id, position")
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

    fn temp_store(tag: &str) -> (SqliteHyperGraph, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("prpl_csr_{tag}_{}.sqlite", crate::uuid_v7()));
        let store = SqliteHyperGraph::open(&path).expect("open store");
        (store, path)
    }

    fn sqlite_incidences(store: &SqliteHyperGraph) -> BTreeSet<(String, String, u16)> {
        let mut stmt = store
            .conn()
            .prepare("SELECT edge_id, node_id, position FROM incidence")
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
        let (store, path) = temp_store("bijection");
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

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn stale_revision_fails_closed_after_edge_insert() {
        let (store, path) = temp_store("stale");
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

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn deterministic_checksum_on_repeated_sweeps() {
        let (store, path) = temp_store("det");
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

        let _ = std::fs::remove_file(path);
    }
}
