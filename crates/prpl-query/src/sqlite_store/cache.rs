//! Gate/mutant result caching, memo hydration, and stale-edge unloading/GC.

use super::SqliteHyperGraph;
use prpl_constants::graph::{EDGE_RUN_GATE, EDGE_RUN_MUTANT};
use rusqlite::{OptionalExtension, params};
use std::collections::BTreeMap;

/// Parameters for recording a single mutant run (`run:mutant`) in the hypergraph.
pub struct MutantRunRecord<'a> {
    /// Stable mutant identifier (`crate:file:id`).
    pub mut_id: &'a str,
    /// Owning crate or unit name.
    pub unit: &'a str,
    /// Transitive closure digest of the owning unit.
    pub closure_digest: &'a str,
    /// Active compiler executable SHA-256 digest.
    pub compiler_digest: &'a str,
    /// Normalized outcome (`killed`, `survived`, `timeout`).
    pub status: &'a str,
    /// Detecting test name or `"none"`.
    pub killer: &'a str,
    /// Elapsed wall time in nanoseconds.
    pub total_ns: u64,
}

impl SqliteHyperGraph {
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
        delete_edge_batch(&tx, &edge_ids)?;
        if let Some(rel) = file_key.strip_prefix("file:") {
            let fn_lo = format!("fn:{rel}::");
            let fn_hi = format!("fn:{rel}:;");
            let mut_lo = format!("mut:{rel}::");
            let mut_hi = format!("mut:{rel}:;");
            tx.execute(
                "DELETE FROM node_vectors WHERE node_id IN \
                 (SELECT id FROM nodes WHERE (key >= ?1 AND key < ?2) OR (key >= ?3 AND key < ?4))",
                params![
                    fn_lo.as_bytes(),
                    fn_hi.as_bytes(),
                    mut_lo.as_bytes(),
                    mut_hi.as_bytes()
                ],
            )?;
        }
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
        delete_edge_batch(&tx, &edge_ids)?;
        tx.commit()?;
        Ok(edge_ids.len())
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

    /// Record a gate execution receipt edge (`run:gate`) in the hypergraph (`Task 6.9`).
    ///
    /// Aggregates `(samples, total_ns)` on an existing matching `(gate, input, compiler, status)`
    /// edge so repeated gate runs never bloat static or dynamic incidence rows.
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
        if let Some(existing_id) = self
            .conn
            .query_row(
                "SELECT e.id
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
                 JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = ?4
                 ORDER BY e.id DESC
                 LIMIT 1",
                params![g.as_bytes(), d.as_bytes(), c.as_bytes(), s.as_bytes()],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            self.conn.execute(
                "UPDATE edges SET samples = samples + ?1, total_ns = total_ns + ?2 WHERE id = ?3",
                params![
                    i64::try_from(samples).unwrap_or(i64::MAX),
                    i64::try_from(total_ns).unwrap_or(i64::MAX),
                    existing_id
                ],
            )?;
            return Ok(existing_id);
        }
        self.record_edge(&[EDGE_RUN_GATE, &g, &d, &c, &s], samples, total_ns)
    }

    /// Record or aggregate a dynamic observation edge (`obs:*`) without bloating static edges (`Task 6.9`).
    pub fn record_observation(
        &self,
        obs_kind: &str,
        subject: &str,
        provenance: &str,
        samples: u64,
        total_ns: u64,
    ) -> rusqlite::Result<String> {
        let kind_key = if obs_kind.starts_with("obs:") {
            obs_kind.to_string()
        } else {
            format!("obs:{obs_kind}")
        };
        let prov_key = format!("prov:{provenance}");
        if let Some(existing_id) = self
            .conn
            .query_row(
                "SELECT e.id
                 FROM edges e
                 JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
                 JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = ?1
                 JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
                 JOIN nodes n1 ON n1.id = i1.node_id AND n1.key = ?2
                 JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
                 JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?3
                 ORDER BY e.id DESC
                 LIMIT 1",
                params![kind_key.as_bytes(), subject.as_bytes(), prov_key.as_bytes()],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            self.conn.execute(
                "UPDATE edges SET samples = samples + ?1, total_ns = total_ns + ?2 WHERE id = ?3",
                params![
                    i64::try_from(samples).unwrap_or(i64::MAX),
                    i64::try_from(total_ns).unwrap_or(i64::MAX),
                    existing_id
                ],
            )?;
            return Ok(existing_id);
        }
        self.record_edge(&[&kind_key, subject, &prov_key], samples, total_ns)
    }

    /// Record a test-to-function coverage edge (`idx:covers`) for targeted mutation testing (`Task 12.2`).
    pub fn record_coverage_edge(&self, test_key: &str, fn_key: &str) -> rusqlite::Result<String> {
        let t_key = if test_key.starts_with("test:") {
            test_key.to_string()
        } else {
            format!("test:{test_key}")
        };
        self.record_edge(&["idx:covers", &t_key, fn_key], 1, 0)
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

    /// Record or aggregate a mutant execution result edge (`run:mutant`) in the hypergraph (`Task 6.9`).
    pub fn record_mutant_run(&self, rec: &MutantRunRecord<'_>) -> rusqlite::Result<String> {
        let mut_key = format!("mut_id:{}", rec.mut_id);
        let closure_key = format!("closure:{}", rec.closure_digest);
        let comp_key = format!("compiler:{}", rec.compiler_digest);
        let status_key = format!("status:{}", rec.status);
        let killer_key = format!("killer:{}", rec.killer);
        let unit_key = format!("unit:{}", rec.unit);
        if let Some(existing_id) = self
            .conn
            .query_row(
                "SELECT e.id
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
                 JOIN nodes n4 ON n4.id = i4.node_id AND n4.key = ?4
                 ORDER BY e.id DESC
                 LIMIT 1",
                params![
                    mut_key.as_bytes(),
                    closure_key.as_bytes(),
                    comp_key.as_bytes(),
                    status_key.as_bytes()
                ],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            self.conn.execute(
                "UPDATE edges SET samples = samples + 1, total_ns = total_ns + ?1 WHERE id = ?2",
                params![i64::try_from(rec.total_ns).unwrap_or(i64::MAX), existing_id],
            )?;
            return Ok(existing_id);
        }
        self.record_edge(
            &[
                EDGE_RUN_MUTANT,
                &mut_key,
                &closure_key,
                &comp_key,
                &status_key,
                &killer_key,
                &unit_key,
            ],
            1,
            rec.total_ns,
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
        delete_edge_batch(&tx, &edge_ids)?;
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
            "SELECT CAST(n0.key AS TEXT), CAST(n1.key AS TEXT), CAST(n3.key AS TEXT),
                    COALESCE(CAST(n5.key AS TEXT), '')
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id AND n2.key = ?1
             JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
             JOIN nodes n3 ON n3.id = i3.node_id
             LEFT JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5
             LEFT JOIN nodes n5 ON n5.id = i5.node_id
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
                r.get::<_, String>(3)?,
            ))
        })? {
            let (pass, subj, out_k, in_k) = row?;
            let p = pass.strip_prefix("pass:").unwrap_or(&pass);
            let s = subj.strip_prefix("subject:").unwrap_or(&subj);
            let o = out_k.strip_prefix("out:").unwrap_or(&out_k);
            let i = in_k.strip_prefix("in:").unwrap_or(&in_k);
            out.insert(format!("{p}:{s}"), (i.to_string(), o.to_string()));
        }
        Ok(out)
    }
}

fn delete_edge_batch(tx: &rusqlite::Transaction<'_>, edge_ids: &[String]) -> rusqlite::Result<()> {
    let mut del_inc = tx.prepare_cached("DELETE FROM incidence WHERE edge_id = ?1")?;
    let mut del_edge = tx.prepare_cached("DELETE FROM edges WHERE id = ?1")?;
    for eid in edge_ids {
        del_inc.execute(params![eid])?;
        del_edge.execute(params![eid])?;
    }
    Ok(())
}
