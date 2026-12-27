//! Embedded read-write `SQLite` 3-table `UUIDv7` hypergraph store.
//!
//! Replaces subprocess `sqlite3`/`python3` piping with native `rusqlite` (`WAL` + `busy_timeout`),
//! recursive CTE dirty-set queries, closure digests, gate/mutant caching, and stale-edge unloading.

use crate::graph::HyperGraph;
use crate::red_green::QueryDb;
use prpl_stdlib::iso::uuid_v7;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

const SCHEMA_SQL: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA busy_timeout = 15000;
PRAGMA temp_store = MEMORY;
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
";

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
}

/// Native `SQLite`-backed 3-table `UUIDv7` hypergraph store.
pub struct SqliteHyperGraph {
    conn: Connection,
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
        conn.execute_batch(SCHEMA_SQL)?;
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

    /// Delete all static `idx:*` hyperedges incident to `file_key` for incremental re-indexing.
    pub fn delete_static_file_edges(&mut self, file_key: &str) -> rusqlite::Result<usize> {
        let tx = self.conn.transaction()?;
        let edge_ids: Vec<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT DISTINCT i_file.edge_id
                 FROM incidence i_file
                 JOIN nodes n_file ON n_file.id = i_file.node_id AND n_file.key = ?1
                 JOIN incidence i_kind ON i_kind.edge_id = i_file.edge_id AND i_kind.position = 0
                 JOIN nodes n_kind ON n_kind.id = i_kind.node_id
                 WHERE CAST(n_kind.key AS TEXT) LIKE 'idx:%'",
            )?;
            let rows = stmt.query_map(params![file_key.as_bytes()], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut del_inc = tx.prepare_cached("DELETE FROM incidence WHERE edge_id = ?1")?;
        let mut del_edge = tx.prepare_cached("DELETE FROM edges WHERE id = ?1")?;
        for eid in &edge_ids {
            del_inc.execute(params![eid])?;
            del_edge.execute(params![eid])?;
        }
        drop(del_inc);
        drop(del_edge);
        tx.commit()?;
        Ok(edge_ids.len())
    }

    /// Delete all edges whose slot-0 kind equals `kind_key` (e.g. `idx:dep` before re-indexing deps).
    pub fn delete_edges_by_kind(&mut self, kind_key: &str) -> rusqlite::Result<usize> {
        let tx = self.conn.transaction()?;
        let edge_ids: Vec<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT i.edge_id FROM incidence i
                 JOIN nodes n ON n.id = i.node_id
                 WHERE i.position = 0 AND n.key = ?1",
            )?;
            let rows = stmt.query_map(params![kind_key.as_bytes()], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut del_inc = tx.prepare_cached("DELETE FROM incidence WHERE edge_id = ?1")?;
        let mut del_edge = tx.prepare_cached("DELETE FROM edges WHERE id = ?1")?;
        for eid in &edge_ids {
            del_inc.execute(params![eid])?;
            del_edge.execute(params![eid])?;
        }
        drop(del_inc);
        drop(del_edge);
        tx.commit()?;
        Ok(edge_ids.len())
    }

    /// Look up the stored `file_sha:<sha>` digest for `file_key` if indexed.
    pub fn stored_file_sha(&self, file_key: &str) -> rusqlite::Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT CAST(n_sha.key AS TEXT)
                 FROM incidence i0
                 JOIN nodes n0 ON n0.id = i0.node_id AND i0.position = 0 AND n0.key = X'6964783a66696c65'
                 JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
                 JOIN nodes n1 ON n1.id = i1.node_id AND n1.key = ?1
                 JOIN incidence i_sha ON i_sha.edge_id = i0.edge_id
                 JOIN nodes n_sha ON n_sha.id = i_sha.node_id
                 WHERE CAST(n_sha.key AS TEXT) LIKE 'file_sha:%'
                 LIMIT 1",
                params![file_key.as_bytes()],
                |row| row.get::<_, String>(0),
            )
            .optional()
    }

    /// Return all currently indexed `file:<rel> -> file_sha:<sha>` pairs in one query.
    pub fn indexed_file_shas(&self) -> rusqlite::Result<BTreeMap<String, String>> {
        let mut stmt = self.conn.prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n4.key AS TEXT)
             FROM incidence i0
             JOIN nodes n0 ON n0.id = i0.node_id AND i0.position = 0 AND n0.key = X'6964783a66696c65'
             JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4
             JOIN nodes n4 ON n4.id = i4.node_id",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = BTreeMap::new();
        for item in rows {
            let (k, v) = item?;
            out.insert(k, v);
        }
        Ok(out)
    }

    /// Compute transitive dirty set of crates/units affected by `changed_keys` via recursive CTE.
    pub fn query_affected(&self, changed_keys: &[String]) -> rusqlite::Result<Vec<String>> {
        let mut seed_units = BTreeSet::new();
        for key in changed_keys {
            if key.starts_with("crate:") {
                seed_units.insert(key.clone());
                continue;
            }
            let file_key = if key.starts_with("file:") {
                key.clone()
            } else {
                format!("file:{key}")
            };
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT CAST(n_u.key AS TEXT)
                 FROM incidence i_f
                 JOIN nodes n_f ON n_f.id = i_f.node_id AND n_f.key = ?1
                 JOIN incidence i_u ON i_u.edge_id = i_f.edge_id
                 JOIN nodes n_u ON n_u.id = i_u.node_id
                 WHERE CAST(n_u.key AS TEXT) LIKE 'crate:%'",
            )?;
            for row in stmt.query_map(params![file_key.as_bytes()], |r| r.get::<_, String>(0))? {
                seed_units.insert(row?);
            }
        }
        let mut affected = BTreeSet::new();
        for seed in seed_units {
            let mut stmt = self.conn.prepare(
                "WITH RECURSIVE rdeps(k) AS (
                    SELECT ?1
                    UNION
                    SELECT CAST(n_src.key AS TEXT)
                    FROM rdeps
                    JOIN nodes n_dst ON n_dst.key = CAST(rdeps.k AS BLOB)
                    JOIN incidence i_dst ON i_dst.node_id = n_dst.id AND i_dst.position = 2
                    JOIN incidence i_kind ON i_kind.edge_id = i_dst.edge_id AND i_kind.position = 0
                    JOIN nodes n_kind ON n_kind.id = i_kind.node_id AND n_kind.key = X'6964783a646570'
                    JOIN incidence i_src ON i_src.edge_id = i_dst.edge_id AND i_src.position = 1
                    JOIN nodes n_src ON n_src.id = i_src.node_id
                )
                SELECT k FROM rdeps ORDER BY k",
            )?;
            for row in stmt.query_map(params![seed], |r| r.get::<_, String>(0))? {
                affected.insert(row?);
            }
        }
        Ok(affected.into_iter().collect())
    }

    /// Compute deterministic SHA-256 closure digest of `crate_name` and all transitive workspace deps.
    pub fn crate_closure_digest(&self, crate_name: &str) -> rusqlite::Result<String> {
        let seed = if crate_name.starts_with("crate:") {
            crate_name.to_string()
        } else {
            format!("crate:{crate_name}")
        };
        let mut stmt = self.conn.prepare(
            "WITH RECURSIVE deps(k) AS (
                SELECT ?1
                UNION
                SELECT CAST(n_dst.key AS TEXT)
                FROM deps
                JOIN nodes n_src ON n_src.key = CAST(deps.k AS BLOB)
                JOIN incidence i_src ON i_src.node_id = n_src.id AND i_src.position = 1
                JOIN incidence i_kind ON i_kind.edge_id = i_src.edge_id AND i_kind.position = 0
                JOIN nodes n_kind ON n_kind.id = i_kind.node_id AND n_kind.key = X'6964783a646570'
                JOIN incidence i_dst ON i_dst.edge_id = i_src.edge_id AND i_dst.position = 2
                JOIN nodes n_dst ON n_dst.id = i_dst.node_id
            )
            SELECT CAST(n_f.key AS TEXT), CAST(n_sha.key AS TEXT)
            FROM deps
            JOIN nodes n_u ON n_u.key = CAST(deps.k AS BLOB)
            JOIN incidence i_u ON i_u.node_id = n_u.id
            JOIN incidence i_k ON i_k.edge_id = i_u.edge_id AND i_k.position = 0
            JOIN nodes n_k ON n_k.id = i_k.node_id AND n_k.key = X'6964783a66696c65'
            JOIN incidence i_f ON i_f.edge_id = i_u.edge_id AND i_f.position = 1
            JOIN nodes n_f ON n_f.id = i_f.node_id
            JOIN incidence i_sha ON i_sha.edge_id = i_u.edge_id
            JOIN nodes n_sha ON n_sha.id = i_sha.node_id
            WHERE CAST(n_sha.key AS TEXT) LIKE 'file_sha:%'
            ORDER BY 1, 2",
        )?;
        let mut hasher = Sha256::new();
        hasher.update(seed.as_bytes());
        for row in stmt.query_map(params![seed], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })? {
            let (file, sha) = row?;
            hasher.update(b"\n");
            hasher.update(file.as_bytes());
            hasher.update(b"=");
            hasher.update(sha.as_bytes());
        }
        Ok(format!("{:x}", hasher.finalize()))
    }

    /// Compute deterministic SHA-256 digest over a list of repo-relative files or directories.
    pub fn paths_closure_digest(root: &Path, paths: &[String]) -> io::Result<String> {
        let mut files = BTreeSet::new();
        for rel in paths {
            let full = root.join(rel);
            if full.is_file() {
                files.insert(full);
            } else if full.is_dir() {
                collect_files_sorted(&full, &mut files)?;
            }
        }
        let mut hasher = Sha256::new();
        for path in files {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let bytes = std::fs::read(&path)?;
            let file_sha = QueryDb::digest_bytes(&bytes);
            hasher.update(rel.to_string_lossy().as_bytes());
            hasher.update(b":");
            hasher.update(file_sha.as_bytes());
            hasher.update(b"\n");
        }
        Ok(format!("{:x}", hasher.finalize()))
    }

    /// Check if `gate` already passed for `(input_digest, compiler_digest)` in `SQLite`.
    pub fn check_gate_cached(
        &self,
        gate: &str,
        input_digest: &str,
        compiler_digest: &str,
    ) -> rusqlite::Result<Option<u64>> {
        let g = format!("gate:{gate}");
        let d = format!("input:{input_digest}");
        let c = format!("compiler:{compiler_digest}");
        self.conn
            .query_row(
                "SELECT e.total_ns
                 FROM edges e
                 JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
                 JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a67617465'
                 JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
                 JOIN nodes n1 ON n1.id = i1.node_id AND n1.key = ?1
                 JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
                 JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?2
                 JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
                 JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = ?3
                 JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4
                 JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = X'7374617475733a6f6b'
                 ORDER BY e.id DESC
                 LIMIT 1",
                params![g.as_bytes(), d.as_bytes(), c.as_bytes()],
                |row| row.get::<_, i64>(0).map(|v| u64::try_from(v).unwrap_or(0)),
            )
            .optional()
    }

    /// Record a gate execution receipt edge (`run:gate`) directly in the hypergraph.
    pub fn record_gate_run(
        &self,
        gate: &str,
        input_digest: &str,
        compiler_digest: &str,
        status: &str,
        samples: u64,
        total_ns: u64,
    ) -> rusqlite::Result<String> {
        let g = format!("gate:{gate}");
        let d = format!("input:{input_digest}");
        let c = format!("compiler:{compiler_digest}");
        let s = format!("status:{status}");
        self.record_edge(&["run:gate", &g, &d, &c, &s], samples, total_ns)
    }

    /// Check if `mut_id` was already killed for `(closure_digest, compiler_digest)`.
    pub fn check_mutant_killed(
        &self,
        mut_id: &str,
        closure_digest: &str,
        compiler_digest: &str,
    ) -> rusqlite::Result<Option<String>> {
        let m = format!("mut_id:{mut_id}");
        let cl = format!("closure:{closure_digest}");
        let c = format!("compiler:{compiler_digest}");
        self.conn
            .query_row(
                "SELECT CAST(n5.key AS TEXT)
                 FROM edges e
                 JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
                 JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a6d7574616e74'
                 JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
                 JOIN nodes n1 ON n1.id = i1.node_id AND n1.key = ?1
                 JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
                 JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?2
                 JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
                 JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = ?3
                 JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4
                 JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = X'7374617475733a6b696c6c6564'
                 JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5
                 JOIN nodes n5 ON n5.id = i5.node_id
                 ORDER BY e.id DESC
                 LIMIT 1",
                params![m.as_bytes(), cl.as_bytes(), c.as_bytes()],
                |row| row.get::<_, String>(0),
            )
            .optional()
    }

    /// Record a mutant execution result edge (`run:mutant`) directly in the hypergraph.
    #[allow(clippy::too_many_arguments)]
    pub fn record_mutant_run(
        &self,
        mut_id: &str,
        unit: &str,
        closure_digest: &str,
        compiler_digest: &str,
        status: &str,
        killer: &str,
        total_ns: u64,
    ) -> rusqlite::Result<String> {
        let mut_key = format!("mut_id:{mut_id}");
        let closure_key = format!("closure:{closure_digest}");
        let comp_key = format!("compiler:{compiler_digest}");
        let status_key = format!("status:{status}");
        let killer_key = format!("killer:{killer}");
        let unit_key = format!("unit:{unit}");
        self.record_edge(
            &[
                "run:mutant",
                &mut_key,
                &closure_key,
                &comp_key,
                &status_key,
                &killer_key,
                &unit_key,
            ],
            1,
            total_ns,
        )
    }

    /// Unload/GC stale `run:*` and `pass:*` edges from old compilers and prune orphan nodes.
    pub fn gc_stale_edges(&mut self, active_compiler: &str) -> rusqlite::Result<(usize, usize)> {
        let active_key = format!("compiler:{active_compiler}");
        let tx = self.conn.transaction()?;
        let edge_ids: Vec<String> = {
            let mut stmt = tx.prepare_cached(
                "SELECT DISTINCT i.edge_id
                 FROM incidence i
                 JOIN nodes n ON n.id = i.node_id
                 WHERE CAST(n.key AS TEXT) LIKE 'compiler:%'
                   AND n.key != ?1",
            )?;
            let rows = stmt.query_map(params![active_key.as_bytes()], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut del_inc = tx.prepare_cached("DELETE FROM incidence WHERE edge_id = ?1")?;
        let mut del_edge = tx.prepare_cached("DELETE FROM edges WHERE id = ?1")?;
        for eid in &edge_ids {
            del_inc.execute(params![eid])?;
            del_edge.execute(params![eid])?;
        }
        drop(del_inc);
        drop(del_edge);
        let nodes_removed = tx.execute(
            "DELETE FROM nodes WHERE NOT EXISTS (SELECT 1 FROM incidence i WHERE i.node_id = nodes.id)",
            [],
        )?;
        tx.commit()?;
        Ok((edge_ids.len(), nodes_removed))
    }

    /// Hydrate red-green query memos (`pass:subject -> (input_digest, output_digest)`) for `compiler_digest`.
    pub fn hydrate_query_memos(
        &self,
        compiler_digest: &str,
    ) -> rusqlite::Result<BTreeMap<String, (String, String)>> {
        let comp = format!("compiler:{compiler_digest}");
        let mut stmt = self.conn.prepare(
            "SELECT CAST(n0.key AS TEXT), CAST(n1.key AS TEXT), CAST(n3.key AS TEXT)
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?1
             JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
             JOIN nodes n3 ON n3.id = i3.node_id
             WHERE CAST(n0.key AS TEXT) LIKE 'pass:%'
               AND CAST(n1.key AS TEXT) LIKE 'subject:%'
               AND CAST(n3.key AS TEXT) LIKE 'out:%'
             ORDER BY e.id ASC",
        )?;
        let mut out = BTreeMap::new();
        for row in stmt.query_map(params![comp.as_bytes()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (pass, subj, out_k) = row?;
            let p = pass.strip_prefix("pass:").unwrap_or(&pass);
            let s = subj.strip_prefix("subject:").unwrap_or(&subj);
            let o = out_k.strip_prefix("out:").unwrap_or(&out_k);
            out.insert(format!("{p}:{s}"), (String::new(), o.to_string()));
        }
        Ok(out)
    }

    /// Compute summary hypergraph statistics.
    pub fn stats(&self) -> rusqlite::Result<GraphStats> {
        let count_tbl = |sql: &str| -> rusqlite::Result<u64> {
            self.conn
                .query_row(sql, [], |r| r.get::<_, i64>(0))
                .map(|v| u64::try_from(v).unwrap_or(0))
        };
        let count_kind = |kind: &str| -> rusqlite::Result<u64> {
            self.conn
                .query_row(
                    "SELECT COUNT(*) FROM incidence i \
                     JOIN nodes n ON n.id = i.node_id \
                     WHERE i.position = 0 AND n.key = ?1",
                    params![kind.as_bytes()],
                    |r| r.get::<_, i64>(0),
                )
                .map(|v| u64::try_from(v).unwrap_or(0))
        };
        let count_mutant_status = |status_key: &str| -> rusqlite::Result<u64> {
            self.conn
                .query_row(
                    "SELECT COUNT(*) FROM incidence i0 \
                     JOIN nodes n0 ON n0.id = i0.node_id AND i0.position = 0 AND n0.key = X'72756e3a6d7574616e74' \
                     JOIN incidence i4 ON i4.edge_id = i0.edge_id AND i4.position = 4 \
                     JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = ?1",
                    params![status_key.as_bytes()],
                    |r| r.get::<_, i64>(0),
                )
                .map(|v| u64::try_from(v).unwrap_or(0))
        };
        let gates = self.latest_gate_readout()?;
        Ok(GraphStats {
            nodes: count_tbl("SELECT COUNT(*) FROM nodes")?,
            edges: count_tbl("SELECT COUNT(*) FROM edges")?,
            incidence: count_tbl("SELECT COUNT(*) FROM incidence")?,
            indexed_files: count_kind("idx:file")?,
            stride_controls: count_kind("idx:stride")?,
            formal_artifacts: count_kind("idx:formal")?,
            mutable_sites: count_kind("idx:mut_site")?,
            mutant_runs: count_kind("run:mutant")?,
            mutants_killed: count_mutant_status("status:killed")?,
            mutants_survived: count_mutant_status("status:survived")?,
            gate_runs: count_kind("run:gate")?,
            gates,
        })
    }

    fn latest_gate_readout(&self) -> rusqlite::Result<Vec<GateReadoutRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n4.key AS TEXT), e.samples, e.total_ns
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'72756e3a67617465'
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4
             JOIN nodes n4 ON n4.id = i4.node_id
             ORDER BY e.id ASC",
        )?;
        let mut latest = BTreeMap::new();
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })? {
            let (gkey, skey, samples, ns) = row?;
            let gate = gkey.strip_prefix("gate:").unwrap_or(&gkey).to_string();
            let status = skey.strip_prefix("status:").unwrap_or(&skey).to_string();
            latest.insert(
                gate.clone(),
                GateReadoutRow {
                    gate,
                    status,
                    samples: u64::try_from(samples).unwrap_or(0),
                    elapsed_ms: u64::try_from(ns).unwrap_or(0) / 1_000_000,
                },
            );
        }
        Ok(latest.into_values().collect())
    }
}

fn collect_files_sorted(dir: &Path, out: &mut BTreeSet<std::path::PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            ".git" | "target" | "node_modules" | "__pycache__" | ".task"
        ) {
            continue;
        }
        if path.is_dir() {
            collect_files_sorted(&path, out)?;
        } else if path.is_file() {
            out.insert(path);
        }
    }
    Ok(())
}

fn is_corrupt_err(err: &rusqlite::Error) -> bool {
    let msg = err.to_string().to_lowercase();
    msg.contains("not a database") || msg.contains("malformed") || msg.contains("corrupt")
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
