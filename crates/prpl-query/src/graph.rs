//! Exact 3-table `UUIDv7` hypergraph (`nodes`, `edges`, `incidence`, `incidence_by_node`).

use prpl_stdlib::iso::uuid_v7;
use std::collections::{BTreeMap, BTreeSet};

/// One timed hyperedge in `edges(id, samples, total_ns)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HyperEdge {
    /// Time-ordered RFC 9562 `UUIDv7` edge identifier from `prpl_stdlib::iso::uuid_v7`.
    pub id: String,
    /// Number of samples (or scalar count, e.g. cyclomatic complexity).
    pub samples: u64,
    /// Measured duration in nanoseconds.
    pub total_ns: u64,
    /// Ordered node `UUIDv7` identifiers (`incidence.position = 0..k`).
    pub nodes: Vec<String>,
}

/// Pure-Rust in-memory 3-table `UUIDv7` hypergraph (works identically on native and `wasm32`).
#[derive(Debug, Default, Clone)]
pub struct HyperGraph {
    /// `nodes(id -> key)`.
    nodes: BTreeMap<String, Vec<u8>>,
    /// Reverse unique-key lookup (`key -> id`).
    by_key: BTreeMap<Vec<u8>, String>,
    /// `edges(id -> HyperEdge)`.
    edges: BTreeMap<String, HyperEdge>,
    /// `incidence_by_node(node_id -> set of edge_ids)`.
    by_node: BTreeMap<String, BTreeSet<String>>,
}

impl HyperGraph {
    /// Create an empty 3-table `UUIDv7` hypergraph.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Intern a node key and return its `UUIDv7` identifier.
    pub fn intern(&mut self, key: &str) -> String {
        let bytes = key.as_bytes();
        if let Some(existing) = self.by_key.get(bytes) {
            return existing.clone();
        }
        let id = uuid_v7();
        self.by_key.insert(bytes.to_vec(), id.clone());
        self.nodes.insert(id.clone(), bytes.to_vec());
        id
    }

    /// Insert an ordered hyperedge with `(samples, total_ns)` and a fresh `UUIDv7` id.
    pub fn add_edge(&mut self, keys: &[&str], samples: u64, total_ns: u64) -> String {
        let node_ids: Vec<String> = keys.iter().map(|k| self.intern(k)).collect();
        let eid = uuid_v7();
        for nid in &node_ids {
            self.by_node
                .entry(nid.clone())
                .or_default()
                .insert(eid.clone());
        }
        self.edges.insert(
            eid.clone(),
            HyperEdge {
                id: eid.clone(),
                samples,
                total_ns,
                nodes: node_ids,
            },
        );
        eid
    }

    /// Number of unique `UUIDv7` nodes.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Number of `UUIDv7` hyperedges.
    #[must_use]
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Look up the key bytes for a node `UUIDv7`.
    #[must_use]
    pub fn node_key(&self, id: &str) -> Option<&[u8]> {
        self.nodes.get(id).map(Vec::as_slice)
    }

    /// Return all edges incident to `key` via `incidence_by_node`.
    #[must_use]
    pub fn edges_for_key(&self, key: &str) -> Vec<&HyperEdge> {
        let Some(id) = self.by_key.get(key.as_bytes()) else {
            return Vec::new();
        };
        self.by_node
            .get(id)
            .map(|ids| ids.iter().filter_map(|eid| self.edges.get(eid)).collect())
            .unwrap_or_default()
    }

    /// Iterate all nodes in deterministic UUID order.
    pub fn nodes(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.nodes.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }

    /// Iterate all hyperedges in deterministic UUID order.
    pub fn edges(&self) -> impl Iterator<Item = &HyperEdge> {
        self.edges.values()
    }

    /// Export deterministic SQL statements for the exact 3-table `SQLite` schema.
    #[must_use]
    pub fn to_sqlite_sql(&self) -> String {
        let mut out = String::from(
            "BEGIN IMMEDIATE;\n\
             CREATE TABLE IF NOT EXISTS nodes (id TEXT PRIMARY KEY, key BLOB UNIQUE NOT NULL);\n\
             CREATE TABLE IF NOT EXISTS edges (id TEXT PRIMARY KEY, samples INTEGER NOT NULL, total_ns INTEGER NOT NULL);\n\
             CREATE TABLE IF NOT EXISTS incidence (edge_id TEXT NOT NULL, node_id TEXT NOT NULL, position INTEGER NOT NULL, PRIMARY KEY (edge_id, position));\n\
             CREATE INDEX IF NOT EXISTS incidence_by_node ON incidence(node_id, edge_id);\n",
        );
        for (id, key) in &self.nodes {
            out.push_str("INSERT OR IGNORE INTO nodes(id,key) VALUES('");
            out.push_str(id);
            out.push_str("',X'");
            push_hex(&mut out, key);
            out.push_str("');\n");
        }
        for edge in self.edges.values() {
            out.push_str("INSERT OR REPLACE INTO edges(id,samples,total_ns) VALUES('");
            out.push_str(&edge.id);
            out.push_str("',");
            out.push_str(&edge.samples.to_string());
            out.push(',');
            out.push_str(&edge.total_ns.to_string());
            out.push_str(");\nDELETE FROM incidence WHERE edge_id='");
            out.push_str(&edge.id);
            out.push_str("';\n");
            for (pos, nid) in edge.nodes.iter().enumerate() {
                if let Some(key) = self.nodes.get(nid) {
                    out.push_str("INSERT INTO incidence(edge_id,node_id,position) VALUES('");
                    out.push_str(&edge.id);
                    out.push_str("',(SELECT id FROM nodes WHERE key=X'");
                    push_hex(&mut out, key);
                    out.push_str("'),");
                    out.push_str(&pos.to_string());
                    out.push_str(");\n");
                }
            }
        }
        out.push_str("COMMIT;\n");
        out
    }
}

/// Pure-Rust storage interface for the 3-table `UUIDv7` hypergraph (native + `wasm32`).
pub trait QueryStore {
    /// Intern a node key and return its `UUIDv7` identifier.
    fn intern_key(&mut self, key: &str) -> String;
    /// Insert an ordered hyperedge with `(samples, total_ns)` and return its `UUIDv7`.
    fn record_edge(&mut self, keys: &[&str], samples: u64, total_ns: u64) -> String;
    /// Number of unique `UUIDv7` nodes.
    fn total_nodes(&self) -> usize;
    /// Number of `UUIDv7` hyperedges.
    fn total_edges(&self) -> usize;
}

impl QueryStore for HyperGraph {
    fn intern_key(&mut self, key: &str) -> String {
        self.intern(key)
    }

    fn record_edge(&mut self, keys: &[&str], samples: u64, total_ns: u64) -> String {
        self.add_edge(keys, samples, total_ns)
    }

    fn total_nodes(&self) -> usize {
        self.node_count()
    }

    fn total_edges(&self) -> usize {
        self.edge_count()
    }
}

fn push_hex(out: &mut String, bytes: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
}
