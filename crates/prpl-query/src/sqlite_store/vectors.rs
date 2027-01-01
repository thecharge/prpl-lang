//! SQ8 vector sidecar persistence, Type-1/2/3 clone search, supply-chain summary,
//! and fail-closed triage queries (`HyperVec`, Alpha 8.7 Section 18).

use super::{KeysetCursor, QueryFactory, SqliteHyperGraph, sqlite_to_io};
use crate::vector_embed::{NodeVectorRecord, sq8_to_bytes};
use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DECL_RAW, EDGE_IDX_EXT_DEP, EDGE_IDX_FN, HYPERVEC_DIM,
    VEC_KIND_FN_STRUCT,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};
use std::io;

/// Minimum function size (in lines) required before emitting heuristic clone triage entries.
const MIN_TRIAGE_CLONE_LINES: usize = 8;

/// Minimum cyclomatic complexity required before emitting heuristic clone triage entries.
/// Filters out single-expression straight-line wrappers (such as formatted diagnostic builders).
const MIN_TRIAGE_CLONE_CC: usize = 2;

/// Clone cluster returned by `prpl graph clones`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CloneCluster {
    /// Clone kind (`type1`, `type2`, or `type3`).
    pub kind: String,
    /// Similarity score (`1.0` for exact Type-1/Type-2, SQ8 cosine for Type-3).
    pub similarity: f32,
    /// Shared hash or anchor identifier.
    pub signature: String,
    /// Member function/declaration keys in the cluster.
    pub members: Vec<String>,
    /// Number of function vectors scanned to produce this result.
    pub scanned_functions: usize,
    /// Total indexed function vectors available in the store.
    pub total_functions: usize,
    /// Whether the scan was truncated before inspecting all function vectors.
    pub truncated: bool,
}

/// Exhaustive Type-3 clone search output with scan coverage metadata.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Type3CloneReport {
    /// Number of function vectors scanned during pairwise comparison.
    pub scanned_functions: usize,
    /// Total indexed function vectors in the store.
    pub total_functions: usize,
    /// Number of distinct 64-byte SQ8 vectors after dictionary interning.
    pub unique_vectors: usize,
    /// Whether the scan was truncated before inspecting all function vectors.
    pub truncated: bool,
    /// Top-k Type-3 near-duplicate clone clusters ordered by similarity descending.
    pub clusters: Vec<CloneCluster>,
}

/// Supply-chain summary returned by `prpl graph supply-chain`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SupplyChainReport {
    /// External packages parsed from `Cargo.lock`.
    pub external_crates: usize,
    /// Distinct C11 native boundary files containing memory/FFI/process sinks.
    pub c11_sink_files: usize,
    /// Total C11 sink edges indexed across `runtime/c11` and `c_src`.
    pub c11_sink_edges: usize,
    /// Top C11 sink files ordered by sink count descending.
    pub top_c11_files: Vec<(String, usize)>,
}

/// Fail-closed triage entry returned by `prpl graph triage`.
///
/// Confirmed exact violations always receive priority in `[2.5, 3.5]`; heuristic vector
/// candidates receive priority in `[1.0, 2.0]` (strictly dominated per Proof 03).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TriageEntry {
    /// Priority score (`[2.5, 3.5]` exact violation, `[1.0, 2.0]` vector heuristic).
    pub priority: f32,
    /// Source category (`exact_gate` or `vector_triage`).
    pub source: String,
    /// Rule or signal name.
    pub rule: String,
    /// Subject node key or file path.
    pub subject: String,
    /// Human-readable diagnostic or similarity detail.
    pub detail: String,
}

impl SqliteHyperGraph {
    /// Upsert a batch of SQ8 `node_vectors` rows inside one `BEGIN IMMEDIATE` transaction.
    pub fn flush_vectors(&mut self, vectors: &[NodeVectorRecord]) -> io::Result<()> {
        if vectors.is_empty() {
            return Ok(());
        }
        self.ensure_hot_indexes().map_err(sqlite_to_io)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sqlite_to_io)?;
        {
            let mut sel_node = tx
                .prepare_cached("SELECT id FROM nodes WHERE key = ?1")
                .map_err(sqlite_to_io)?;
            let mut ins_node = tx
                .prepare_cached("INSERT OR IGNORE INTO nodes(id, key) VALUES(?1, ?2)")
                .map_err(sqlite_to_io)?;
            let mut upsert = tx
                .prepare_cached(
                    "INSERT OR REPLACE INTO node_vectors(node_id, vec_kind, dim, qvec, body_t2_hash) \
                     VALUES(?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(sqlite_to_io)?;
            let mut id_cache: HashMap<&str, String> = HashMap::with_capacity(vectors.len());
            for rec in vectors {
                let node_id = if let Some(cached) = id_cache.get(rec.node_key.as_str()) {
                    cached.clone()
                } else {
                    let existing = sel_node
                        .query_row(params![rec.node_key.as_bytes()], |r| r.get::<_, String>(0))
                        .optional()
                        .map_err(sqlite_to_io)?;
                    let resolved = if let Some(id) = existing {
                        id
                    } else {
                        let id = prpl_stdlib::iso::uuid_v7();
                        ins_node
                            .execute(params![id, rec.node_key.as_bytes()])
                            .map_err(sqlite_to_io)?;
                        id
                    };
                    id_cache.insert(rec.node_key.as_str(), resolved.clone());
                    resolved
                };
                let qbytes = sq8_to_bytes(&rec.qvec);
                upsert
                    .execute(params![
                        node_id,
                        rec.vec_kind,
                        i64::try_from(HYPERVEC_DIM).unwrap_or(64),
                        qbytes.as_slice(),
                        rec.body_t2_hash
                    ])
                    .map_err(sqlite_to_io)?;
            }
        }
        tx.commit().map_err(sqlite_to_io)
    }

    /// Remove `node_vectors` rows belonging to functions in a modified or deleted file.
    pub fn delete_file_vectors(&self, rel_path: &str) -> rusqlite::Result<usize> {
        let (lo, hi) = QueryFactory::prefix_bounds(format!("fn:{rel_path}::").as_bytes());
        self.conn
            .execute(QueryFactory::SQL_DELETE_FILE_VECTORS_RANGE, params![lo, hi])
    }

    /// Count total persisted SQ8 vectors in `node_vectors`.
    pub fn vector_count(&self) -> rusqlite::Result<u64> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM node_vectors", [], |r| r.get(0))?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    /// Find Type-2 (exact alpha-normalized token hash) clone clusters via `KeysetCursor` pagination.
    pub fn query_type2_clones(&self, limit: usize) -> io::Result<Vec<CloneCluster>> {
        let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut total_functions = 0usize;
        let mut cursor = KeysetCursor::default();
        loop {
            let page = self
                .query_type2_vectors_page(VEC_KIND_FN_STRUCT, &cursor)
                .map_err(sqlite_to_io)?;
            for (hash, _, key) in page.items {
                total_functions += 1;
                groups.entry(hash).or_default().push(key);
            }
            if !page.has_more {
                break;
            }
            cursor.after_id = page.next_cursor;
        }
        let mut out: Vec<CloneCluster> = groups
            .into_iter()
            .filter(|(_, members)| members.len() >= 2)
            .map(|(sig, mut members)| {
                members.sort();
                CloneCluster {
                    kind: "type2".to_string(),
                    similarity: 1.0,
                    signature: sig[..sig.len().min(16)].to_string(),
                    members,
                    scanned_functions: total_functions,
                    total_functions,
                    truncated: false,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.members
                .len()
                .cmp(&a.members.len())
                .then(a.signature.cmp(&b.signature))
        });
        out.truncate(limit);
        Ok(out)
    }

    /// Find Type-3 near-duplicate pairs exhaustively across all indexed function vectors,
    /// returning top-`limit` pairs alongside scan coverage metadata.
    pub fn query_type3_clones_report(
        &self,
        min_sim: f32,
        limit: usize,
    ) -> io::Result<Type3CloneReport> {
        if !min_sim.is_finite() || !(-1.0..=1.0).contains(&min_sim) {
            let msg = format!("min_sim must be finite and within [-1.0, 1.0], got {min_sim}");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
        }
        let items = self.load_fn_vector_items()?;
        let total_functions = items.len();
        let (unique_vectors, clusters) =
            select_top_type3_pairs(&items, min_sim, limit, total_functions);
        Ok(Type3CloneReport {
            scanned_functions: total_functions,
            total_functions,
            unique_vectors,
            truncated: false,
            clusters,
        })
    }

    /// Find Type-3 near-duplicate pairs using exhaustive 64-dim SQ8 cosine similarity.
    pub fn query_type3_clones(&self, min_sim: f32, limit: usize) -> io::Result<Vec<CloneCluster>> {
        Ok(self.query_type3_clones_report(min_sim, limit)?.clusters)
    }

    /// Incrementally score `changed_node_ids` against all existing unique SQ8 vectors (`Task 8.3`).
    ///
    /// Avoids full O(N^2) rescan by evaluating only pairs incident to changed buckets in the
    /// contiguous 64-byte SQ8 slab, matching full exhaustive scan for every changed function.
    pub fn query_incremental_clones(
        &self,
        changed_node_ids: &[String],
        min_sim: f32,
        limit: usize,
    ) -> io::Result<Type3CloneReport> {
        if !min_sim.is_finite() || !(-1.0..=1.0).contains(&min_sim) {
            let msg = format!("min_sim must be finite and within [-1.0, 1.0], got {min_sim}");
            return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
        }
        let items = self.load_fn_vector_items()?;
        let total_functions = items.len();
        let changed_set: BTreeSet<&str> = changed_node_ids.iter().map(String::as_str).collect();
        let (unique_vectors, clusters) =
            select_incremental_type3_pairs(&items, &changed_set, min_sim, limit, total_functions);
        Ok(Type3CloneReport {
            scanned_functions: changed_set.len().min(total_functions),
            total_functions,
            unique_vectors,
            truncated: false,
            clusters,
        })
    }

    fn load_fn_vector_items(&self) -> io::Result<Vec<(String, [i8; HYPERVEC_DIM], String)>> {
        let mut items = Vec::new();
        let mut cursor = KeysetCursor::default();
        loop {
            let page = self
                .query_vectors_page(VEC_KIND_FN_STRUCT, &cursor)
                .map_err(sqlite_to_io)?;
            for row in page.items {
                items.push((row.node_key, row.qvec, row.body_t2_hash));
            }
            if !page.has_more {
                break;
            }
            cursor.after_id = page.next_cursor;
        }
        items.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(items)
    }

    /// Summarize external `Cargo.lock` dependencies and C11 boundary sinks (`18.3`).
    pub fn query_supply_chain(&self) -> io::Result<SupplyChainReport> {
        let mut ext_stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_COUNT_EDGES_BY_KIND)
            .map_err(sqlite_to_io)?;
        let ext_count: i64 = ext_stmt
            .query_row(params![EDGE_IDX_EXT_DEP.as_bytes()], |r| r.get(0))
            .map_err(sqlite_to_io)?;
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_SUPPLY_CHAIN_C11_SINKS)
            .map_err(sqlite_to_io)?;
        let rows = stmt
            .query_map(params![EDGE_IDX_C11_SINK.as_bytes()], |r| {
                r.get::<_, String>(0)
            })
            .map_err(sqlite_to_io)?;
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut total_sinks = 0usize;
        for row in rows {
            let fkey = row.map_err(sqlite_to_io)?;
            let file = fkey.strip_prefix("file:").unwrap_or(&fkey).to_string();
            *counts.entry(file).or_insert(0) += 1;
            total_sinks += 1;
        }
        let mut by_file: Vec<(String, usize)> = counts.into_iter().collect();
        by_file.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let sink_files = by_file.len();
        by_file.truncate(15);
        Ok(SupplyChainReport {
            external_crates: usize::try_from(ext_count).unwrap_or(0),
            c11_sink_files: sink_files,
            c11_sink_edges: total_sinks,
            top_c11_files: by_file,
        })
    }

    /// Produce fail-closed triage entries (`18.5`, Proof 03):
    /// exact quality-gate violations receive priority `3.0` (`[2.5, 3.5]`), strictly
    /// dominating heuristic vector clone and C11-sink candidates (`[1.0, 2.0]`).
    pub fn query_fail_closed_triage(
        &self,
        root: &std::path::Path,
        compiler_digest: &str,
        limit: usize,
    ) -> io::Result<Vec<TriageEntry>> {
        let gate_report = crate::repo_index::run_quality_gates(self, root, compiler_digest)?;
        let mut entries = Vec::new();
        for v in gate_report.violations {
            entries.push(TriageEntry {
                priority: 3.0,
                source: "exact_gate".to_string(),
                rule: v.rule,
                subject: v.subject,
                detail: v.detail,
            });
        }
        for (target, branch) in self.query_fuzz_crashes()? {
            entries.push(TriageEntry {
                priority: 3.2,
                source: "exact_gate".to_string(),
                rule: "fuzz_crash".to_string(),
                subject: target,
                detail: format!("confirmed crash on {branch}"),
            });
        }
        let cap = limit.max(1);
        if entries.len() >= cap {
            sort_and_truncate_triage(&mut entries, cap);
            return Ok(entries);
        }
        for adv in crate::repo_index::collect_heuristic_fn_advisories(self, root)?
            .into_iter()
            .take(limit.min(10))
        {
            entries.push(TriageEntry {
                priority: 1.5,
                source: "vector_triage".to_string(),
                rule: adv.rule,
                subject: adv.subject,
                detail: adv.detail,
            });
        }
        let fn_stats = self.load_function_triage_stats()?;
        let clones = self.query_triage_type3_clones(
            prpl_constants::graph::DEFAULT_CLONE_MIN_SIM,
            limit.min(15),
            &fn_stats,
        )?;
        for cl in clones {
            let p = 1.0 + cl.similarity.clamp(0.0, 1.0);
            entries.push(TriageEntry {
                priority: (p * 1000.0).round() / 1000.0,
                source: "vector_triage".to_string(),
                rule: "clone_candidate".to_string(),
                subject: cl.members.join(" <-> "),
                detail: format!("type3 cosine={:.4}", cl.similarity),
            });
        }
        let sc = self.query_supply_chain()?;
        for (file, count) in sc.top_c11_files.into_iter().take(limit.min(10)) {
            #[allow(clippy::cast_precision_loss)]
            let norm = ((count as f32) / 50.0).clamp(0.0, 1.0);
            let p = 1.0 + norm;
            entries.push(TriageEntry {
                priority: (p * 1000.0).round() / 1000.0,
                source: "vector_triage".to_string(),
                rule: "c11_sink_density".to_string(),
                subject: file,
                detail: format!("{count} C11 boundary sinks"),
            });
        }
        sort_and_truncate_triage(&mut entries, cap);
        Ok(entries)
    }

    /// Return all confirmed `run:fuzz_trace` crash `(target, branch)` pairs (`18.7`).
    pub fn query_fuzz_crashes(&self) -> io::Result<Vec<(String, String)>> {
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_FUZZ_CRASHES)
            .map_err(sqlite_to_io)?;
        let rows = stmt
            .query_map(
                params![prpl_constants::graph::EDGE_RUN_FUZZ_TRACE.as_bytes()],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .map_err(sqlite_to_io)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sqlite_to_io)
    }

    fn query_triage_type3_clones(
        &self,
        min_sim: f32,
        limit: usize,
        fn_stats: &BTreeMap<String, (usize, usize)>,
    ) -> io::Result<Vec<CloneCluster>> {
        let items: Vec<_> = self
            .load_fn_vector_items()?
            .into_iter()
            .filter(|(key, _, _)| !is_trivial_triage_fn(key, fn_stats))
            .collect();
        let total_functions = items.len();
        let (_, clusters) = select_triage_type3_pairs(&items, min_sim, limit, total_functions);
        Ok(clusters)
    }

    fn load_function_triage_stats(&self) -> io::Result<BTreeMap<String, (usize, usize)>> {
        let mut stmt = QueryFactory::prepare(&self.conn, QueryFactory::SQL_FN_TRIAGE_STATS)
            .map_err(sqlite_to_io)?;
        let rows = stmt
            .query_map(
                params![EDGE_IDX_FN.as_bytes(), EDGE_IDX_DECL_RAW.as_bytes()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                },
            )
            .map_err(sqlite_to_io)?;
        let mut map = BTreeMap::new();
        for row in rows {
            let (kind, raw_key, cc, lines) = row.map_err(sqlite_to_io)?;
            let key = if kind == EDGE_IDX_DECL_RAW
                && let Some(rest) = raw_key.strip_prefix("decl_raw:file_ast:")
            {
                format!("fn:{rest}")
            } else {
                raw_key
            };
            map.insert(
                key,
                (
                    usize::try_from(cc).unwrap_or(0),
                    usize::try_from(lines).unwrap_or(0),
                ),
            );
        }
        Ok(map)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TopKPair {
    sim_q: i32,
    i: usize,
    j: usize,
}

impl Ord for TopKPair {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Worst candidate is Greatest so BinaryHeap::pop evicts the lowest-ranked pair.
        other
            .sim_q
            .cmp(&self.sim_q)
            .then_with(|| self.i.cmp(&other.i))
            .then_with(|| self.j.cmp(&other.j))
    }
}

impl PartialOrd for TopKPair {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

fn push_top_k(heap: &mut BinaryHeap<TopKPair>, limit: usize, cand: TopKPair) {
    if heap.len() < limit {
        heap.push(cand);
    } else if let Some(&worst) = heap.peek()
        && cand < worst
    {
        heap.pop();
        heap.push(cand);
    }
}

fn expand_bucket_pair(
    items: &[(String, [i8; HYPERVEC_DIM], String)],
    postings_a: &[usize],
    postings_b: &[usize],
    sim_q: i32,
    same_bucket: bool,
    limit: usize,
    heap: &mut BinaryHeap<TopKPair>,
) {
    for (pos_a, &idx_a) in postings_a.iter().enumerate() {
        let start_b = if same_bucket { pos_a + 1 } else { 0 };
        for &idx_b in &postings_b[start_b..] {
            if idx_a == idx_b || items[idx_a].2 == items[idx_b].2 {
                continue;
            }
            let (i, j) = if idx_a < idx_b {
                (idx_a, idx_b)
            } else {
                (idx_b, idx_a)
            };
            push_top_k(heap, limit, TopKPair { sim_q, i, j });
        }
    }
}

/// Contiguous 64-byte-strided SQ8 vector slab for cache-resident SIMD dot scans (`Task 8.2`).
struct Sq8Slab {
    data: Vec<i8>,
    inv_norms: Vec<f32>,
    postings: Vec<Vec<usize>>,
}

impl Sq8Slab {
    fn from_items(items: &[(String, [i8; HYPERVEC_DIM], String)]) -> Self {
        let mut dict: BTreeMap<[i8; HYPERVEC_DIM], Vec<usize>> = BTreeMap::new();
        for (idx, (_, qvec, _)) in items.iter().enumerate() {
            dict.entry(*qvec).or_default().push(idx);
        }
        let count = dict.len();
        let mut data = Vec::with_capacity(count * HYPERVEC_DIM);
        let mut inv_norms = Vec::with_capacity(count);
        let mut postings = Vec::with_capacity(count);
        for (qvec, posts) in dict {
            data.extend_from_slice(&qvec);
            let norm_sq = dot_sq8_64(&qvec, &qvec);
            #[allow(clippy::cast_precision_loss)]
            let inv = if norm_sq > 0 {
                1.0 / (norm_sq as f32).sqrt()
            } else {
                0.0
            };
            inv_norms.push(inv);
            postings.push(posts);
        }
        Self {
            data,
            inv_norms,
            postings,
        }
    }

    #[inline]
    fn len(&self) -> usize {
        self.postings.len()
    }

    #[inline]
    fn row(&self, u: usize) -> &[i8] {
        let off = u * HYPERVEC_DIM;
        &self.data[off..off + HYPERVEC_DIM]
    }

    #[inline]
    fn cosine(&self, u: usize, v: usize) -> f32 {
        let na = self.inv_norms[u];
        let nb = self.inv_norms[v];
        if na == 0.0 || nb == 0.0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)]
        {
            (dot_sq8_64(self.row(u), self.row(v)) as f32) * na * nb
        }
    }
}

/// Auto-vectorizable 8-way unrolled 64-byte SQ8 integer dot product (`Task 8.2`).
#[inline]
fn dot_sq8_64(a: &[i8], b: &[i8]) -> i32 {
    let mut acc = [0i32; 8];
    for (ca, cb) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
        for lane in 0..8 {
            acc[lane] += i32::from(ca[lane]) * i32::from(cb[lane]);
        }
    }
    acc.into_iter().sum()
}

fn sort_and_truncate_triage(entries: &mut Vec<TriageEntry>, cap: usize) {
    entries.sort_by(|a, b| {
        b.priority
            .total_cmp(&a.priority)
            .then_with(|| a.source.cmp(&b.source))
            .then_with(|| a.subject.cmp(&b.subject))
    });
    entries.truncate(cap);
}

const TRIAGE_EXACT_PAIR_LIMIT: usize = 512;
const TRIAGE_LSH_BANDS: usize = 4;
const TRIAGE_LSH_BUCKET_CAP: usize = 64;

fn simhash_band_key(row: &[i8], band: usize) -> usize {
    let base = band * 16;
    let mut key = 0usize;
    for bit in 0..12 {
        if row[base + bit] >= 0 {
            key |= 1usize << bit;
        }
    }
    key
}

fn select_triage_type3_pairs(
    items: &[(String, [i8; HYPERVEC_DIM], String)],
    min_sim: f32,
    limit: usize,
    total_functions: usize,
) -> (usize, Vec<CloneCluster>) {
    let slab = Sq8Slab::from_items(items);
    let unique_vectors = slab.len();
    if limit == 0 || unique_vectors <= TRIAGE_EXACT_PAIR_LIMIT {
        return select_top_type3_pairs(items, min_sim, limit, total_functions);
    }
    let mut heap: BinaryHeap<TopKPair> = BinaryHeap::with_capacity(limit.saturating_add(1));
    for u in 0..unique_vectors {
        if slab.postings[u].len() >= 2 {
            let self_sim = slab.cosine(u, u);
            if self_sim >= min_sim {
                #[allow(clippy::cast_possible_truncation)]
                let sim_q = (self_sim * 10_000.0).round() as i32;
                expand_bucket_pair(
                    items,
                    &slab.postings[u],
                    &slab.postings[u],
                    sim_q,
                    true,
                    limit,
                    &mut heap,
                );
            }
        }
    }
    let mut seen: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for band in 0..TRIAGE_LSH_BANDS {
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); 1usize << 12];
        for u in 0..unique_vectors {
            let k = simhash_band_key(slab.row(u), band);
            if buckets[k].len() < TRIAGE_LSH_BUCKET_CAP {
                buckets[k].push(u);
            }
        }
        for bucket in buckets.into_iter().filter(|b| b.len() >= 2) {
            score_lsh_bucket(items, &slab, &bucket, min_sim, limit, &mut seen, &mut heap);
        }
    }
    (
        unique_vectors,
        finalize_type3_clusters(heap, items, total_functions, total_functions),
    )
}

fn score_lsh_bucket(
    items: &[(String, [i8; HYPERVEC_DIM], String)],
    slab: &Sq8Slab,
    bucket: &[usize],
    min_sim: f32,
    limit: usize,
    seen: &mut std::collections::HashSet<(usize, usize)>,
    heap: &mut BinaryHeap<TopKPair>,
) {
    for (pos_a, &u) in bucket.iter().enumerate() {
        for &v in &bucket[pos_a + 1..] {
            let pair = if u < v { (u, v) } else { (v, u) };
            if !seen.insert(pair) {
                continue;
            }
            let sim = slab.cosine(pair.0, pair.1);
            if sim < min_sim {
                continue;
            }
            #[allow(clippy::cast_possible_truncation)]
            let sim_q = (sim * 10_000.0).round() as i32;
            expand_bucket_pair(
                items,
                &slab.postings[pair.0],
                &slab.postings[pair.1],
                sim_q,
                false,
                limit,
                heap,
            );
        }
    }
}

fn select_top_type3_pairs(
    items: &[(String, [i8; HYPERVEC_DIM], String)],
    min_sim: f32,
    limit: usize,
    total_functions: usize,
) -> (usize, Vec<CloneCluster>) {
    let slab = Sq8Slab::from_items(items);
    let unique_vectors = slab.len();
    if limit == 0 {
        return (unique_vectors, Vec::new());
    }
    let mut heap: BinaryHeap<TopKPair> = BinaryHeap::with_capacity(limit.saturating_add(1));

    for u in 0..unique_vectors {
        if slab.postings[u].len() >= 2 {
            let self_sim = slab.cosine(u, u);
            if self_sim >= min_sim {
                #[allow(clippy::cast_possible_truncation)]
                let sim_q = (self_sim * 10_000.0).round() as i32;
                expand_bucket_pair(
                    items,
                    &slab.postings[u],
                    &slab.postings[u],
                    sim_q,
                    true,
                    limit,
                    &mut heap,
                );
            }
        }
        for v in (u + 1)..unique_vectors {
            let sim = slab.cosine(u, v);
            if sim < min_sim {
                continue;
            }
            #[allow(clippy::cast_possible_truncation)]
            let sim_q = (sim * 10_000.0).round() as i32;
            expand_bucket_pair(
                items,
                &slab.postings[u],
                &slab.postings[v],
                sim_q,
                false,
                limit,
                &mut heap,
            );
        }
    }

    (
        unique_vectors,
        finalize_type3_clusters(heap, items, total_functions, total_functions),
    )
}

fn select_incremental_type3_pairs(
    items: &[(String, [i8; HYPERVEC_DIM], String)],
    changed_keys: &BTreeSet<&str>,
    min_sim: f32,
    limit: usize,
    total_functions: usize,
) -> (usize, Vec<CloneCluster>) {
    let slab = Sq8Slab::from_items(items);
    let unique_vectors = slab.len();
    if limit == 0 || changed_keys.is_empty() {
        return (unique_vectors, Vec::new());
    }
    let mut changed_buckets: Vec<(usize, Vec<usize>)> = Vec::new();
    for u in 0..unique_vectors {
        let changed_in_u: Vec<usize> = slab.postings[u]
            .iter()
            .copied()
            .filter(|&idx| changed_keys.contains(items[idx].0.as_str()))
            .collect();
        if !changed_in_u.is_empty() {
            changed_buckets.push((u, changed_in_u));
        }
    }
    let mut heap: BinaryHeap<TopKPair> = BinaryHeap::with_capacity(limit.saturating_add(1));
    let mut seen_pairs: BTreeSet<(usize, usize)> = BTreeSet::new();

    for (u, changed_u) in &changed_buckets {
        for v in 0..unique_vectors {
            let sim = slab.cosine(*u, v);
            if sim < min_sim {
                continue;
            }
            #[allow(clippy::cast_possible_truncation)]
            let sim_q = (sim * 10_000.0).round() as i32;
            for &idx_a in changed_u {
                for &idx_b in &slab.postings[v] {
                    if idx_a == idx_b || items[idx_a].2 == items[idx_b].2 {
                        continue;
                    }
                    let pair = if idx_a < idx_b {
                        (idx_a, idx_b)
                    } else {
                        (idx_b, idx_a)
                    };
                    if seen_pairs.insert(pair) {
                        push_top_k(
                            &mut heap,
                            limit,
                            TopKPair {
                                sim_q,
                                i: pair.0,
                                j: pair.1,
                            },
                        );
                    }
                }
            }
        }
    }
    (
        unique_vectors,
        finalize_type3_clusters(
            heap,
            items,
            changed_keys.len().min(total_functions),
            total_functions,
        ),
    )
}

fn finalize_type3_clusters(
    heap: BinaryHeap<TopKPair>,
    items: &[(String, [i8; HYPERVEC_DIM], String)],
    scanned_functions: usize,
    total_functions: usize,
) -> Vec<CloneCluster> {
    let mut clusters: Vec<CloneCluster> = heap
        .into_iter()
        .map(|p| {
            #[allow(clippy::cast_precision_loss)]
            let similarity = (p.sim_q as f32) / 10_000.0;
            CloneCluster {
                kind: "type3".to_string(),
                similarity,
                signature: format!("cos:{similarity:.4}"),
                members: vec![items[p.i].0.clone(), items[p.j].0.clone()],
                scanned_functions,
                total_functions,
                truncated: false,
            }
        })
        .collect();
    clusters.sort_by(|a, b| {
        b.similarity
            .total_cmp(&a.similarity)
            .then_with(|| a.members.cmp(&b.members))
    });
    clusters
}

fn is_trivial_triage_fn(key: &str, fn_stats: &BTreeMap<String, (usize, usize)>) -> bool {
    fn_stats
        .get(key)
        .is_some_and(|&(cc, lines)| lines < MIN_TRIAGE_CLONE_LINES || cc < MIN_TRIAGE_CLONE_CC)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_embed::cosine_sq8;

    fn reference_all_pairs(
        items: &[(String, [i8; HYPERVEC_DIM], String)],
        min_sim: f32,
        limit: usize,
    ) -> Vec<CloneCluster> {
        let mut heap: BinaryHeap<TopKPair> = BinaryHeap::with_capacity(limit.saturating_add(1));
        for i in 0..items.len() {
            for j in (i + 1)..items.len() {
                if items[i].2 == items[j].2 {
                    continue;
                }
                let sim = cosine_sq8(&items[i].1, &items[j].1);
                if sim < min_sim {
                    continue;
                }
                #[allow(clippy::cast_possible_truncation)]
                let sim_q = (sim * 10_000.0).round() as i32;
                push_top_k(&mut heap, limit, TopKPair { sim_q, i, j });
            }
        }
        let mut clusters: Vec<CloneCluster> = heap
            .into_iter()
            .map(|p| {
                #[allow(clippy::cast_precision_loss)]
                let similarity = (p.sim_q as f32) / 10_000.0;
                CloneCluster {
                    kind: "type3".to_string(),
                    similarity,
                    signature: format!("cos:{similarity:.4}"),
                    members: vec![items[p.i].0.clone(), items[p.j].0.clone()],
                    scanned_functions: items.len(),
                    total_functions: items.len(),
                    truncated: false,
                }
            })
            .collect();
        clusters.sort_by(|a, b| {
            b.similarity
                .total_cmp(&a.similarity)
                .then_with(|| a.members.cmp(&b.members))
        });
        clusters
    }

    fn make_vec(seed: i8, bump_idx: usize, bump_val: i8) -> [i8; HYPERVEC_DIM] {
        let mut v = [seed; HYPERVEC_DIM];
        v[bump_idx % HYPERVEC_DIM] = bump_val;
        v
    }

    #[test]
    fn duplicate_vector_corpus_matches_exhaustive_reference_and_preserves_identities() {
        let v_dup_a = make_vec(40, 0, 120);
        let v_dup_b = make_vec(40, 1, 110);
        let items = vec![
            ("fn:a.prpl::f1".to_string(), v_dup_a, "t2_1".to_string()),
            ("fn:a.prpl::f2".to_string(), v_dup_a, "t2_2".to_string()),
            ("fn:a.prpl::f3".to_string(), v_dup_a, "t2_2".to_string()),
            ("fn:b.prpl::g1".to_string(), v_dup_b, "t2_3".to_string()),
            ("fn:b.prpl::g2".to_string(), v_dup_b, "t2_4".to_string()),
        ];
        let (unique, got) = select_top_type3_pairs(&items, 0.5, 20, items.len());
        let expected = reference_all_pairs(&items, 0.5, 20);
        assert_eq!(unique, 2);
        assert_eq!(got, expected);
        // Verify distinct identities sharing v_dup_a (f1 vs f2, f1 vs f3) were both preserved.
        assert!(
            got.iter()
                .any(|c| c.members == vec!["fn:a.prpl::f1", "fn:a.prpl::f2"])
        );
        assert!(
            got.iter()
                .any(|c| c.members == vec!["fn:a.prpl::f1", "fn:a.prpl::f3"])
        );
        // Same body_t2_hash (f2 vs f3) must still be filtered out.
        assert!(
            !got.iter()
                .any(|c| c.members == vec!["fn:a.prpl::f2", "fn:a.prpl::f3"])
        );
    }

    #[test]
    fn unique_vector_corpus_matches_exhaustive_reference() {
        let items: Vec<(String, [i8; HYPERVEC_DIM], String)> = (0..10)
            .map(|k| {
                let mut v = [20i8; HYPERVEC_DIM];
                v[k] = 120;
                v[(k + 1) % HYPERVEC_DIM] = 90;
                (format!("fn:u.prpl::f{k:02}"), v, format!("t2_{k}"))
            })
            .collect();
        let (unique, got) = select_top_type3_pairs(&items, 0.4, 12, items.len());
        let expected = reference_all_pairs(&items, 0.4, 12);
        assert_eq!(unique, 10);
        assert_eq!(got, expected);
    }

    #[test]
    fn incremental_clones_match_exhaustive_scan_for_changed_nodes() {
        let items: Vec<(String, [i8; HYPERVEC_DIM], String)> = (0..12)
            .map(|k| {
                let mut v = [20i8; HYPERVEC_DIM];
                v[k % 4] = 120;
                v[(k + 1) % 8] = 95;
                (format!("fn:inc.rs::f{k:02}"), v, format!("t2_{k}"))
            })
            .collect();
        let changed: BTreeSet<&str> = ["fn:inc.rs::f00", "fn:inc.rs::f07"].into_iter().collect();
        let (_, inc) = select_incremental_type3_pairs(&items, &changed, 0.5, 50, items.len());
        let full = reference_all_pairs(&items, 0.5, 200);
        let expected_filtered: Vec<Vec<String>> = full
            .into_iter()
            .filter(|c| c.members.iter().any(|m| changed.contains(m.as_str())))
            .map(|c| c.members)
            .collect();
        let got_members: Vec<Vec<String>> = inc.into_iter().map(|c| c.members).collect();
        assert_eq!(got_members, expected_filtered);
    }
}
