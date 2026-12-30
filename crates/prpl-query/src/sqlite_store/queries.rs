//! Recursive CTE dependency queries, Packed CSR affected traversal, closure digests, and stats.

use super::{GateReadoutRow, GraphStats, LangParserCoverage, SqliteHyperGraph};
use crate::packed_csr::{PackedCsrGraph, edge_kind};
use crate::red_green::QueryDb;
use prpl_constants::graph::{
    EDGE_IDX_FILE, EDGE_IDX_FORMAL, EDGE_IDX_MUT_SITE, EDGE_IDX_STRIDE, EDGE_RUN_GATE,
    EDGE_RUN_MUTANT,
};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;
use std::path::Path;

impl SqliteHyperGraph {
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

    /// Compute transitive dirty set of crates/units affected by `changed_keys` via `PackedCsrGraph` (`Task 6.4`).
    pub fn query_affected(&self, changed_keys: &[String]) -> rusqlite::Result<Vec<String>> {
        let csr = PackedCsrGraph::from_sqlite(self)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        csr.verify_revision(self)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        Ok(Self::query_affected_with_csr(&csr, changed_keys))
    }

    /// Execute transitive reverse `idx:dep` affected-unit traversal directly on a [`PackedCsrGraph`] (`Task 6.4`).
    #[must_use]
    pub fn query_affected_with_csr(csr: &PackedCsrGraph, changed_keys: &[String]) -> Vec<String> {
        let seed_units = collect_seed_units_csr(csr, changed_keys);
        let mut affected = BTreeSet::new();
        let mut queue = VecDeque::new();
        for seed in seed_units {
            if affected.insert(seed.clone()) {
                queue.push_back(seed);
            }
        }
        while let Some(cur) = queue.pop_front() {
            let Some(&dst_ord) = csr.key_to_node_ord.get(&cur) else {
                continue;
            };
            enqueue_reverse_dep_sources(csr, dst_ord, &mut affected, &mut queue);
        }
        affected.into_iter().collect()
    }

    /// Reference recursive-CTE implementation of `query_affected` for cold-vs-CSR parity checks.
    pub fn query_affected_sqlite_ref(
        &self,
        changed_keys: &[String],
    ) -> rusqlite::Result<Vec<String>> {
        let seed_units = self.collect_seed_units(changed_keys)?;
        let mut affected = BTreeSet::new();
        for seed in seed_units {
            let mut stmt = self.conn.prepare(
                "WITH RECURSIVE rdeps(k) AS MATERIALIZED (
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

    fn collect_seed_units(&self, changed_keys: &[String]) -> rusqlite::Result<BTreeSet<String>> {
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
        Ok(seed_units)
    }

    /// Compute deterministic SHA-256 closure digest of `crate_name` and all transitive workspace deps.
    ///
    /// Fails closed with `io::ErrorKind::NotFound` if `crate:<crate_name>` is not indexed.
    pub fn crate_closure_digest(&self, crate_name: &str) -> io::Result<String> {
        let seed = if crate_name.starts_with("crate:") {
            crate_name.to_string()
        } else {
            format!("crate:{crate_name}")
        };
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM nodes WHERE key = ?1 LIMIT 1",
                params![seed.as_bytes()],
                |r| r.get(0),
            )
            .optional()
            .map_err(super::sqlite_to_io)?;
        if exists.is_none() {
            let msg = format!("crate '{seed}' is not indexed in the hypergraph");
            return Err(io::Error::new(io::ErrorKind::NotFound, msg));
        }
        let mut stmt = self
            .conn
            .prepare(
                "WITH RECURSIVE deps(k) AS MATERIALIZED (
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
            )
            .map_err(super::sqlite_to_io)?;
        let mut hasher = Sha256::new();
        hasher.update(seed.as_bytes());
        let rows = stmt
            .query_map(params![seed], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(super::sqlite_to_io)?;
        for row in rows {
            let (file, sha) = row.map_err(super::sqlite_to_io)?;
            hasher.update(b"\n");
            hasher.update(file.as_bytes());
            hasher.update(b"=");
            hasher.update(sha.as_bytes());
        }
        Ok(format!("{:x}", hasher.finalize()))
    }

    /// Compute deterministic SHA-256 digest over a list of repo-relative files or directories.
    ///
    /// Fails closed with `io::ErrorKind::NotFound` if any declared path does not exist on disk.
    pub fn paths_closure_digest(root: &Path, paths: &[String]) -> io::Result<String> {
        let mut files = BTreeSet::new();
        for rel in paths {
            let full = root.join(rel);
            if full.is_file() {
                files.insert(full);
            } else if full.is_dir() {
                collect_files_sorted(&full, &mut files)?;
            } else {
                let msg = format!("closure path does not exist: {rel}");
                return Err(io::Error::new(io::ErrorKind::NotFound, msg));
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
        let parser_coverage = self.parser_coverage()?;
        Ok(GraphStats {
            nodes: count_tbl("SELECT COUNT(*) FROM nodes")?,
            edges: count_tbl("SELECT COUNT(*) FROM edges")?,
            incidence: count_tbl("SELECT COUNT(*) FROM incidence")?,
            indexed_files: count_kind(EDGE_IDX_FILE)?,
            stride_controls: count_kind(EDGE_IDX_STRIDE)?,
            formal_artifacts: count_kind(EDGE_IDX_FORMAL)?,
            mutable_sites: count_kind(EDGE_IDX_MUT_SITE)?,
            mutant_runs: count_kind(EDGE_RUN_MUTANT)?,
            mutants_killed: count_mutant_status("status:killed")?,
            mutants_survived: count_mutant_status("status:survived")?,
            gate_runs: count_kind(EDGE_RUN_GATE)?,
            gates,
            parser_coverage,
        })
    }

    /// Compute per-language parser coverage (`files`, `functions`, `parse_failures`, `parser_kind`) (`Task 4.7`).
    pub fn parser_coverage(&self) -> rusqlite::Result<BTreeMap<String, LangParserCoverage>> {
        let mut cov = BTreeMap::<String, LangParserCoverage>::new();
        self.accumulate_lang_counts(
            "SELECT CAST(n2.key AS TEXT), COUNT(*)
             FROM incidence i0
             JOIN nodes n0 ON n0.id = i0.node_id AND i0.position = 0 AND n0.key = X'6964783a66696c65'
             JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id
             GROUP BY n2.key",
            &mut cov,
            |entry, cnt| entry.files += cnt,
        )?;
        self.accumulate_lang_counts(
            "WITH file_langs(file_nid, lang_nid) AS MATERIALIZED (
                 SELECT i1.node_id, i2.node_id
                 FROM nodes n0
                 CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
                 CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
                 CROSS JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
                 WHERE n0.key = X'6964783a66696c65'
             ),
             fn_counts(file_nid, cnt) AS MATERIALIZED (
                 SELECT i1.node_id, COUNT(*)
                 FROM nodes n0
                 CROSS JOIN incidence i0 ON i0.node_id = n0.id AND i0.position = 0
                 CROSS JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1
                 WHERE n0.key = X'6964783a666e'
                 GROUP BY i1.node_id
             )
             SELECT CAST(n_lang.key AS TEXT), SUM(fc.cnt)
             FROM fn_counts fc
             JOIN file_langs fl ON fl.file_nid = fc.file_nid
             JOIN nodes n_lang ON n_lang.id = fl.lang_nid
             GROUP BY n_lang.key",
            &mut cov,
            |entry, cnt| entry.functions += cnt,
        )?;
        self.accumulate_lang_counts(
            "SELECT 'lang:prpl', COUNT(*)
             FROM incidence i0
             JOIN nodes n0 ON n0.id = i0.node_id AND i0.position = 0
               AND n0.key = X'6964783a6465636c5f726177'",
            &mut cov,
            |entry, cnt| entry.functions += cnt,
        )?;
        self.accumulate_lang_counts(
            "SELECT CAST(n2.key AS TEXT), COUNT(*)
             FROM incidence i0
             JOIN nodes n0 ON n0.id = i0.node_id AND i0.position = 0
               AND n0.key = X'6964783a70617273655f6661696c'
             JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id
             GROUP BY n2.key",
            &mut cov,
            |entry, cnt| entry.parse_failures += cnt,
        )?;
        Ok(cov)
    }

    fn accumulate_lang_counts<F>(
        &self,
        sql: &str,
        cov: &mut BTreeMap<String, LangParserCoverage>,
        mut apply: F,
    ) -> rusqlite::Result<()>
    where
        F: FnMut(&mut LangParserCoverage, u64),
    {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (raw_lang, cnt) = row?;
            let count = u64::try_from(cnt).unwrap_or(0);
            if count == 0 {
                continue;
            }
            let lang = raw_lang.strip_prefix("lang:").unwrap_or(&raw_lang);
            let entry = cov
                .entry(lang.to_string())
                .or_insert_with(|| LangParserCoverage {
                    files: 0,
                    functions: 0,
                    parse_failures: 0,
                    parser_kind: parser_kind_for_lang(lang).to_string(),
                });
            apply(entry, count);
        }
        Ok(())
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

fn collect_seed_units_csr(csr: &PackedCsrGraph, changed_keys: &[String]) -> BTreeSet<String> {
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
        let Some(&f_ord) = csr.key_to_node_ord.get(&file_key) else {
            continue;
        };
        for &(e_ord, _) in csr.edges_for_node(f_ord) {
            if csr.is_edge_deleted(e_ord) {
                continue;
            }
            for &(n_ord, _) in csr.nodes_for_edge(e_ord) {
                let k = &csr.node_keys[n_ord as usize];
                if k.starts_with("crate:") {
                    seed_units.insert(k.clone());
                }
            }
        }
    }
    seed_units
}

fn enqueue_reverse_dep_sources(
    csr: &PackedCsrGraph,
    dst_ord: u32,
    affected: &mut BTreeSet<String>,
    queue: &mut VecDeque<String>,
) {
    for (e_ord, pos) in csr.edges_for_node_of_kind(dst_ord, edge_kind::IDX_DEP) {
        if pos != 2 {
            continue;
        }
        for &(n_ord, n_pos) in csr.effective_nodes_for_edge(e_ord) {
            if n_pos == 1 {
                let src_key = &csr.node_keys[n_ord as usize];
                if affected.insert(src_key.clone()) {
                    queue.push_back(src_key.clone());
                }
            }
        }
    }
}

fn parser_kind_for_lang(lang: &str) -> &'static str {
    match lang {
        "prpl" => "native_ast",
        "rust" | "c11" | "js" | "ts" | "python" => "lexical_scan",
        _ => "text_metrics",
    }
}

/// Cross-module callee purity and read-only parameter summary stored in `prpl-hypergraph.sqlite`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CalleeSummary {
    /// Unqualified symbol name (e.g. `ext_hash`).
    pub symbol: String,
    /// Fully qualified function node key (e.g. `fn:lib/hash.prpl::ext_hash`).
    pub fn_key: String,
    /// True only when all indexed definitions of this symbol are proved pure.
    pub is_pure: bool,
    /// True when the callee is at worst read-only (never mutates external state).
    pub is_readonly: bool,
    /// Per-parameter read-only non-escaping borrow flags.
    pub readonly_params: Vec<bool>,
}

impl SqliteHyperGraph {
    /// Record a cross-module callee summary edge (`idx:fn_summary`) in the hypergraph.
    pub fn record_callee_summary(
        &self,
        fn_key: &str,
        symbol: &str,
        effect: &str,
        readonly_params: &[bool],
    ) -> rusqlite::Result<String> {
        let ro_bits: String = readonly_params
            .iter()
            .map(|&ro| if ro { '1' } else { '0' })
            .collect();
        self.record_edge(
            &[
                "idx:fn_summary",
                fn_key,
                &format!("sym:{symbol}"),
                &format!("effect:{effect}"),
                &format!("readonly:{ro_bits}"),
            ],
            1,
            0,
        )
    }

    /// Query cross-module callee summaries from `idx:fn_summary` edges.
    ///
    /// Multiple definitions with the same unqualified symbol name merge fail-closed:
    /// `is_pure` remains true only if every definition is `effect:pure`, and
    /// `readonly_params` intersects parameter flags conservatively.
    pub fn query_callee_summaries(&self) -> rusqlite::Result<BTreeMap<String, CalleeSummary>> {
        let sql = "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT), \
                          CAST(n3.key AS TEXT), CAST(n4.key AS TEXT) \
                   FROM edges e \
                   JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0 \
                   JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = CAST('idx:fn_summary' AS BLOB) \
                   JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1 \
                   JOIN nodes n1 ON n1.id = i1.node_id \
                   JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2 \
                   JOIN nodes n2 ON n2.id = i2.node_id \
                   JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3 \
                   JOIN nodes n3 ON n3.id = i3.node_id \
                   JOIN incidence i4 ON i4.edge_id = e.id AND i4.position = 4 \
                   JOIN nodes n4 ON n4.id = i4.node_id";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out: BTreeMap<String, CalleeSummary> = BTreeMap::new();
        for row in rows.flatten() {
            let (fn_key, sym_node, eff_node, ro_node) = row;
            let symbol = sym_node
                .strip_prefix("sym:")
                .unwrap_or(&sym_node)
                .to_string();
            let effect = eff_node.strip_prefix("effect:").unwrap_or("impure");
            let is_pure = effect == "pure";
            let is_readonly = is_pure || effect == "readonly";
            let ro_bits = ro_node.strip_prefix("readonly:").unwrap_or("");
            let readonly_params: Vec<bool> = ro_bits.chars().map(|c| c == '1').collect();
            let entry = CalleeSummary {
                symbol: symbol.clone(),
                fn_key: fn_key.clone(),
                is_pure,
                is_readonly,
                readonly_params,
            };
            merge_callee_summary(&mut out, symbol, entry.clone());
            merge_callee_summary(&mut out, fn_key, entry);
        }
        Ok(out)
    }
}

fn merge_callee_summary(
    out: &mut BTreeMap<String, CalleeSummary>,
    key: String,
    incoming: CalleeSummary,
) {
    out.entry(key)
        .and_modify(|existing| {
            existing.is_pure &= incoming.is_pure;
            existing.is_readonly &= incoming.is_readonly;
            let common = existing
                .readonly_params
                .len()
                .min(incoming.readonly_params.len());
            existing.readonly_params.truncate(common);
            for (a, b) in existing
                .readonly_params
                .iter_mut()
                .zip(incoming.readonly_params.iter())
            {
                *a &= *b;
            }
        })
        .or_insert(incoming);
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
