//! Recursive CTE dependency queries, Packed CSR affected traversal, closure digests, and stats.

use super::{
    GateReadoutRow, GraphStats, KeysetCursor, LangParserCoverage, QueryFactory, SqliteHyperGraph,
};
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
        let (sha_lo, sha_hi) = QueryFactory::prefix_bounds(b"file_sha:");
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_STORED_FILE_SHA)?;
        stmt.query_row(params![file_key.as_bytes(), sha_lo, sha_hi], |row| {
            row.get::<_, String>(0)
        })
        .optional()
    }

    /// Return all currently indexed `file:<rel> -> file_sha:<sha>` pairs in one query.
    pub fn indexed_file_shas(&self) -> rusqlite::Result<BTreeMap<String, String>> {
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_INDEXED_FILE_SHAS)?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = BTreeMap::new();
        for item in rows {
            let (k, v) = item?;
            out.insert(k, v);
        }
        Ok(out)
    }

    /// Return distinct repo-relative file keys referenced by `idx:c11_sink` or `idx:security` edges.
    pub fn query_sink_files(&self) -> rusqlite::Result<Vec<String>> {
        let mut out = BTreeSet::new();
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)?;
        for kind in [
            prpl_constants::graph::EDGE_IDX_C11_SINK,
            prpl_constants::graph::EDGE_IDX_SECURITY,
        ] {
            let rows = stmt.query_map(params![kind.as_bytes()], |r| r.get::<_, String>(0))?;
            for fkey in rows {
                let fkey = fkey?;
                let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
                out.insert(rel.to_string());
            }
        }
        Ok(out.into_iter().collect())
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
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_QUERY_AFFECTED_REF)?;
        for seed in seed_units {
            for row in stmt.query_map(params![seed], |r| r.get::<_, String>(0))? {
                affected.insert(row?);
            }
        }
        Ok(affected.into_iter().collect())
    }

    fn collect_seed_units(&self, changed_keys: &[String]) -> rusqlite::Result<BTreeSet<String>> {
        let (crate_lo, crate_hi) = QueryFactory::prefix_bounds(b"crate:");
        let mut seed_units = BTreeSet::new();
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_COLLECT_SEED_UNITS)?;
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
            for row in stmt.query_map(params![file_key.as_bytes(), &crate_lo, &crate_hi], |r| {
                r.get::<_, String>(0)
            })? {
                seed_units.insert(row?);
            }
        }
        Ok(seed_units)
    }

    /// Compute deterministic SHA-256 closure digest of `crate_name` and all transitive workspace deps.
    ///
    /// Fails closed with `io::ErrorKind::NotFound` if `crate:<crate_name>` is not indexed.
    pub fn crate_closure_digest(&self, crate_name: &str) -> io::Result<String> {
        let (sha_lo, sha_hi) = QueryFactory::prefix_bounds(b"file_sha:");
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
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_CRATE_CLOSURE_DIGEST)
            .map_err(super::sqlite_to_io)?;
        let mut entries = BTreeSet::new();
        let rows = stmt
            .query_map(params![seed, sha_lo, sha_hi], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(super::sqlite_to_io)?;
        for row in rows {
            entries.insert(row.map_err(super::sqlite_to_io)?);
        }
        let mut hasher = Sha256::new();
        hasher.update(seed.as_bytes());
        for (file, sha) in entries {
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
        let gates = self.latest_gate_readout()?;
        let parser_coverage = self.parser_coverage()?;
        Ok(GraphStats {
            nodes: self.count_table_rows("SELECT COUNT(*) FROM nodes")?,
            edges: self.count_table_rows("SELECT COUNT(*) FROM edges")?,
            incidence: self.count_table_rows("SELECT COUNT(*) FROM incidence")?,
            indexed_files: self.count_edges_by_kind(EDGE_IDX_FILE)?,
            stride_controls: self.count_edges_by_kind(EDGE_IDX_STRIDE)?,
            formal_artifacts: self.count_edges_by_kind(EDGE_IDX_FORMAL)?,
            mutable_sites: self.count_edges_by_kind(EDGE_IDX_MUT_SITE)?,
            mutant_runs: self.count_edges_by_kind(EDGE_RUN_MUTANT)?,
            mutants_killed: self.count_mutant_status("status:killed")?,
            mutants_survived: self.count_mutant_status("status:survived")?,
            gate_runs: self.count_edges_by_kind(EDGE_RUN_GATE)?,
            gates,
            parser_coverage,
        })
    }

    fn count_table_rows(&self, sql: &str) -> rusqlite::Result<u64> {
        self.conn
            .query_row(sql, [], |r| r.get::<_, i64>(0))
            .map(|v| u64::try_from(v).unwrap_or(0))
    }

    fn count_edges_by_kind(&self, kind: &str) -> rusqlite::Result<u64> {
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_COUNT_EDGES_BY_KIND)?;
        stmt.query_row(params![kind.as_bytes()], |r| r.get::<_, i64>(0))
            .map(|v| u64::try_from(v).unwrap_or(0))
    }

    fn count_mutant_status(&self, status_key: &str) -> rusqlite::Result<u64> {
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_COUNT_MUTANT_STATUS)?;
        stmt.query_row(params![status_key.as_bytes()], |r| r.get::<_, i64>(0))
            .map(|v| u64::try_from(v).unwrap_or(0))
    }

    /// Compute per-language parser coverage (`files`, `functions`, `parse_failures`, `parser_kind`) (`Task 4.7`).
    pub fn parser_coverage(&self) -> rusqlite::Result<BTreeMap<String, LangParserCoverage>> {
        let mut cov = BTreeMap::<String, LangParserCoverage>::new();
        self.accumulate_lang_counts(QueryFactory::SQL_PARSER_COV_FILES, &mut cov, |e, cnt| {
            e.files += cnt;
        })?;
        self.accumulate_lang_counts(QueryFactory::SQL_PARSER_COV_FNS, &mut cov, |e, cnt| {
            e.functions += cnt;
        })?;
        self.accumulate_lang_counts(QueryFactory::SQL_PARSER_COV_PRPL, &mut cov, |e, cnt| {
            e.functions += cnt;
        })?;
        self.accumulate_lang_counts(QueryFactory::SQL_PARSER_COV_FAILS, &mut cov, |e, cnt| {
            e.parse_failures += cnt;
        })?;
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
        let mut stmt = QueryFactory::prepare(&self.conn, sql)?;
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
        let mut latest = BTreeMap::new();
        let mut cursor = KeysetCursor::default();
        loop {
            let page = self.query_gate_runs_page(&cursor)?;
            for (_, row) in page.items {
                latest.insert(row.gate.clone(), row);
            }
            if !page.has_more {
                break;
            }
            cursor.after_id = page.next_cursor;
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
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_CALLEE_SUMMARIES)?;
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
