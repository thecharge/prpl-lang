//! Gate/mutant result caching, memo hydration, and stale-edge unloading/GC.

use super::{QueryFactory, SqliteHyperGraph};
use prpl_constants::graph::{EDGE_RUN_GATE, EDGE_RUN_MUTANT};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use std::collections::{BTreeMap, BTreeSet};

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
    /// Batch multiple hyperedge writes inside one `BEGIN IMMEDIATE` transaction.
    pub fn record_edges_batch(
        &mut self,
        edges: &[(&[&str], u64, u64)],
    ) -> rusqlite::Result<Vec<String>> {
        if edges.is_empty() {
            return Ok(Vec::new());
        }
        let mut writer = self.batch_writer()?;
        let mut ids = Vec::with_capacity(edges.len());
        for &(keys, samples, total_ns) in edges {
            ids.push(writer.queue_edge(keys, samples, total_ns));
        }
        writer.flush()?;
        Ok(ids)
    }

    /// Delete all static `idx:*` hyperedges incident to `file_key` for incremental re-indexing.
    pub fn delete_static_file_edges(&mut self, file_key: &str) -> rusqlite::Result<usize> {
        let (idx_lo, idx_hi) = QueryFactory::prefix_bounds(b"idx:");
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let edge_ids: Vec<String> = {
            let mut stmt = QueryFactory::prepare(&tx, QueryFactory::SQL_STATIC_FILE_EDGES)?;
            let rows = stmt.query_map(params![file_key.as_bytes(), idx_lo, idx_hi], |r| {
                r.get::<_, String>(0)
            })?;
            rows.collect::<rusqlite::Result<BTreeSet<_>>>()?
                .into_iter()
                .collect()
        };
        delete_edge_batch(&tx, &edge_ids)?;
        if let Some(rel) = file_key.strip_prefix("file:") {
            let (fn_lo, fn_hi) = QueryFactory::prefix_bounds(format!("fn:{rel}::").as_bytes());
            let (mut_lo, mut_hi) = QueryFactory::prefix_bounds(format!("mut:{rel}::").as_bytes());
            tx.execute(
                QueryFactory::SQL_DELETE_FILE_VECTORS_DUAL_RANGE,
                params![fn_lo, fn_hi, mut_lo, mut_hi],
            )?;
        }
        tx.commit()?;
        Ok(edge_ids.len())
    }

    /// Delete all edges whose slot-0 kind equals `kind_key` (e.g. `idx:dep` before re-indexing deps).
    pub fn delete_edges_by_kind(&mut self, kind_key: &str) -> rusqlite::Result<usize> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let edge_ids: Vec<String> = {
            let mut stmt = QueryFactory::prepare(&tx, QueryFactory::SQL_EDGES_BY_KIND)?;
            let rows = stmt.query_map(params![kind_key.as_bytes()], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        delete_edge_batch(&tx, &edge_ids)?;
        tx.commit()?;
        Ok(edge_ids.len())
    }

    /// Check if `gate` already passed for `(input_digest, compiler_digest)` in `SQLite`.
    ///
    /// Returns `Ok(None)` when `PRPL_NO_CACHE=1` (or `true`) is set so callers force fresh runs.
    pub fn check_gate_cached(
        &self,
        gate: &str,
        input_digest: &str,
        compiler_digest: &str,
    ) -> rusqlite::Result<Option<u64>> {
        if no_cache_env_enabled() {
            return Ok(None);
        }
        let g = format!("gate:{gate}");
        let d = format!("input:{input_digest}");
        let c = format!("compiler:{compiler_digest}");
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_CHECK_GATE_CACHED)?;
        stmt.query_row(params![g.as_bytes(), d.as_bytes(), c.as_bytes()], |row| {
            row.get::<_, i64>(0).map(|v| u64::try_from(v).unwrap_or(0))
        })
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
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_FIND_GATE_RUN)?;
        if let Some(existing_id) = stmt
            .query_row(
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
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_FIND_OBSERVATION)?;
        if let Some(existing_id) = stmt
            .query_row(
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
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_CHECK_MUTANT_KILLED)?;
        stmt.query_row(params![m.as_bytes(), cl.as_bytes(), c.as_bytes()], |row| {
            row.get::<_, String>(0)
        })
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
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_FIND_MUTANT_RUN)?;
        if let Some(existing_id) = stmt
            .query_row(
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
        let (comp_lo, comp_hi) = QueryFactory::prefix_bounds(b"compiler:");
        let active_key = format!("compiler:{active_compiler}");
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let edge_ids: Vec<String> = {
            let mut stmt = QueryFactory::prepare(&tx, QueryFactory::SQL_GC_STALE_EDGES)?;
            let rows = stmt.query_map(params![comp_lo, comp_hi, active_key.as_bytes()], |r| {
                r.get::<_, String>(0)
            })?;
            rows.collect::<rusqlite::Result<BTreeSet<_>>>()?
                .into_iter()
                .collect()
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
        let (pass_lo, pass_hi) = QueryFactory::prefix_bounds(b"pass:");
        let (subj_lo, subj_hi) = QueryFactory::prefix_bounds(b"subject:");
        let (out_lo, out_hi) = QueryFactory::prefix_bounds(b"out:");
        let comp = format!("compiler:{compiler_digest}");
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_HYDRATE_QUERY_MEMOS)?;
        let mut out = BTreeMap::new();
        for row in stmt.query_map(
            params![
                comp.as_bytes(),
                pass_lo,
                pass_hi,
                subj_lo,
                subj_hi,
                out_lo,
                out_hi
            ],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )? {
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

/// Return `true` when `PRPL_NO_CACHE=1` (or `true`) is set in the environment.
pub(crate) fn no_cache_env_enabled() -> bool {
    std::env::var(prpl_constants::env::NO_CACHE)
        .is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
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
