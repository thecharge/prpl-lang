//! Shared memoized [`AnalysisContext`] built once per pipeline execution.
//!
//! Projects `SQLite` into one revision-verified [`PackedCsrGraph`], loads
//! `node_vectors` SQ8 embeddings once, and pre-indexes all lookup maps so
//! every registered [`super::AnalysisStrategy`] executes with zero redundant
//! SQL queries or repeated graph traversals.

use super::{edge_key_at, is_non_production_path};
use crate::packed_csr::{PackedCsrGraph, edge_kind};
use crate::sqlite_store::SqliteHyperGraph;
use crate::vector_embed::bytes_to_sq8;
use prpl_constants::graph::{
    EDGE_IDX_CALL_IN_LOOP, EDGE_IDX_DECL_RAW, EDGE_IDX_FN_ALLOC, EDGE_IDX_FN_CALL, HYPERVEC_DIM,
    VEC_KIND_FN_STRUCT,
};
use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

const MIN_INDEXED_TOKEN_LEN: usize = 4;

/// Pre-loaded SQ8 structural function embedding record for clone strategies.
#[derive(Debug, Clone)]
pub struct FunctionVectorItem {
    /// Function hypergraph node key (e.g. `fn:crates/foo/src/lib.rs::bar`).
    pub key: String,
    /// Quantized 64-dim SQ8 structural vector.
    pub qvec: [i8; HYPERVEC_DIM],
    /// Alpha-normalized Type-2 token SHA-256 hex digest.
    pub t2_hash: String,
}

/// Immutable, revision-verified shared context borrowed by all strategies.
pub struct AnalysisContext {
    /// Workspace root directory on disk.
    pub root: PathBuf,
    /// Revision-verified dual-orientation Packed CSR projection.
    pub csr: PackedCsrGraph,
    /// Wall time spent projecting `SQLite` into Packed CSR (milliseconds).
    pub csr_build_ms: u64,
    /// `file:<rel>` -> owning `crate:<name>` or `dir:<top>`.
    pub file_to_unit: BTreeMap<String, String>,
    /// Directed crate/unit dependency adjacency (`idx:dep`).
    pub dep_adjacency: BTreeMap<String, BTreeSet<String>>,
    /// Function node key -> indexed line count (`idx:fn` and `idx:decl_raw`).
    pub fn_line_counts: BTreeMap<String, u64>,
    /// Caller function -> set of callees (`idx:fn_call`).
    pub fn_calls: BTreeMap<String, BTreeSet<String>>,
    /// Loop node key -> set of direct callees (`idx:call_in_loop`).
    pub loop_calls: BTreeMap<String, BTreeSet<String>>,
    /// Function/loop owner -> set of `alloc_kind:*` (`idx:fn_alloc`).
    pub alloc_owners: BTreeMap<String, BTreeSet<String>>,
    /// Set of unqualified function/declaration names indexed in the hypergraph.
    pub indexed_fn_suffixes: BTreeSet<String>,
    /// Production files covered by an explicit `idx:covers` edge.
    pub covered_files: BTreeSet<String>,
    /// Lowercase tokens extracted from non-test indexed node keys.
    pub impl_tokens: BTreeSet<String>,
    /// Lowercase tokens extracted from test indexed node keys.
    pub test_tokens: BTreeSet<String>,
    /// Production function SQ8 structural embeddings loaded once from `node_vectors`.
    pub fn_vectors: Vec<FunctionVectorItem>,
}

impl AnalysisContext {
    /// Build a revision-verified [`AnalysisContext`] from `store` and `root` in one pass.
    pub fn build(store: &SqliteHyperGraph, root: &Path) -> io::Result<Self> {
        let csr_start = Instant::now();
        let csr = PackedCsrGraph::from_sqlite(store)?;
        csr.verify_revision(store)?;
        let csr_build_ms = u64::try_from(csr_start.elapsed().as_millis()).unwrap_or(u64::MAX);

        let mut file_to_unit = BTreeMap::new();
        let mut dep_adjacency = BTreeMap::new();
        let mut fn_line_counts = BTreeMap::new();
        let mut covered_files = BTreeSet::new();
        scan_primary_csr_edges(
            &csr,
            &mut file_to_unit,
            &mut dep_adjacency,
            &mut fn_line_counts,
            &mut covered_files,
        );
        index_prpl_decl_lines(&csr, &mut fn_line_counts);

        let fn_calls = collect_edge_pairs(&csr, EDGE_IDX_FN_CALL, 2, 3);
        let loop_calls = collect_edge_pairs(&csr, EDGE_IDX_CALL_IN_LOOP, 3, 4);
        let alloc_owners = collect_edge_pairs(&csr, EDGE_IDX_FN_ALLOC, 2, 3);
        let (indexed_fn_suffixes, impl_tokens, test_tokens) = index_node_key_sets(&csr);
        let fn_vectors = load_production_vectors(store)?;

        Ok(Self {
            root: root.to_path_buf(),
            csr,
            csr_build_ms,
            file_to_unit,
            dep_adjacency,
            fn_line_counts,
            fn_calls,
            loop_calls,
            alloc_owners,
            indexed_fn_suffixes,
            covered_files,
            impl_tokens,
            test_tokens,
            fn_vectors,
        })
    }
}

fn scan_primary_csr_edges(
    csr: &PackedCsrGraph,
    file_to_unit: &mut BTreeMap<String, String>,
    dep_adjacency: &mut BTreeMap<String, BTreeSet<String>>,
    fn_line_counts: &mut BTreeMap<String, u64>,
    covered_files: &mut BTreeSet<String>,
) {
    for (idx, &kind) in csr.edge_kinds.iter().enumerate() {
        let Ok(e_ord) = u32::try_from(idx) else {
            continue;
        };
        match kind {
            edge_kind::IDX_FILE => {
                if let (Some(f), Some(u)) = (edge_key_at(csr, e_ord, 1), edge_key_at(csr, e_ord, 3))
                {
                    file_to_unit.insert(f.to_string(), u.to_string());
                }
            }
            edge_kind::IDX_DEP => {
                if let (Some(s), Some(d)) = (edge_key_at(csr, e_ord, 1), edge_key_at(csr, e_ord, 2))
                {
                    dep_adjacency
                        .entry(s.to_string())
                        .or_default()
                        .insert(d.to_string());
                }
            }
            edge_kind::IDX_FN => {
                if let Some(fn_k) = edge_key_at(csr, e_ord, 2) {
                    fn_line_counts.insert(fn_k.to_string(), csr.total_ns[idx]);
                }
            }
            edge_kind::IDX_COVERS => {
                for &(n_ord, _) in csr.nodes_for_edge(e_ord) {
                    if let Some(key) = csr.node_keys.get(n_ord as usize)
                        && let Some(rel) = key.strip_prefix("file:")
                    {
                        covered_files.insert(rel.to_string());
                    }
                }
            }
            _ => {}
        }
    }
}

fn index_prpl_decl_lines(csr: &PackedCsrGraph, fn_line_counts: &mut BTreeMap<String, u64>) {
    let Some(&decl_ord) = csr.key_to_node_ord.get(EDGE_IDX_DECL_RAW) else {
        return;
    };
    for &(e_ord, pos) in csr.edges_for_node(decl_ord) {
        if pos != 0 {
            continue;
        }
        if let Some(raw_key) = edge_key_at(csr, e_ord, 2)
            && let Some(rest) = raw_key.strip_prefix("decl_raw:file_ast:")
        {
            let lines = csr.total_ns.get(e_ord as usize).copied().unwrap_or(0);
            fn_line_counts.insert(format!("fn:{rest}"), lines);
        }
    }
}

fn collect_edge_pairs(
    csr: &PackedCsrGraph,
    kind_key: &str,
    src_pos: u16,
    dst_pos: u16,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Some(&kind_ord) = csr.key_to_node_ord.get(kind_key) else {
        return map;
    };
    for &(e_ord, pos) in csr.edges_for_node(kind_ord) {
        if pos != 0 {
            continue;
        }
        if let (Some(src), Some(dst)) = (
            edge_key_at(csr, e_ord, src_pos),
            edge_key_at(csr, e_ord, dst_pos),
        ) {
            map.entry(src.to_string())
                .or_default()
                .insert(dst.to_string());
        }
    }
    map
}

fn index_node_key_sets(
    csr: &PackedCsrGraph,
) -> (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) {
    let mut suffixes = BTreeSet::new();
    let mut impl_tokens = BTreeSet::new();
    let mut test_tokens = BTreeSet::new();
    for key in &csr.node_keys {
        if (key.starts_with("fn:") || key.starts_with("decl_raw:"))
            && let Some((_, name)) = key.rsplit_once("::")
        {
            suffixes.insert(name.to_string());
        }
        if !(key.starts_with("file:") || key.starts_with("fn:") || key.starts_with("crate:")) {
            continue;
        }
        let is_test = key.contains("tests/") || key.contains("test_") || key.contains("_test");
        let bucket = if is_test {
            &mut test_tokens
        } else {
            &mut impl_tokens
        };
        for tok in split_ident_tokens(key) {
            if tok.len() >= MIN_INDEXED_TOKEN_LEN {
                bucket.insert(tok);
            }
        }
    }
    (suffixes, impl_tokens, test_tokens)
}

fn load_production_vectors(store: &SqliteHyperGraph) -> io::Result<Vec<FunctionVectorItem>> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n.key AS TEXT), v.qvec, v.body_t2_hash \
             FROM node_vectors v \
             JOIN nodes n ON n.id = v.node_id \
             WHERE v.vec_kind = ?1 \
             ORDER BY n.key",
        )
        .map_err(|e| io::Error::other(e.to_string()))?;
    let rows = stmt
        .query_map(params![VEC_KIND_FN_STRUCT], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| io::Error::other(e.to_string()))?;

    let mut out = Vec::new();
    for row in rows {
        let (key, blob, t2_hash) = row.map_err(|e| io::Error::other(e.to_string()))?;
        let rel = key
            .strip_prefix("fn:")
            .and_then(|rest| rest.split_once("::"))
            .map_or("", |(f, _)| f);
        if is_non_production_path(rel) {
            continue;
        }
        if let Some(qvec) = bytes_to_sq8(&blob) {
            out.push(FunctionVectorItem { key, qvec, t2_hash });
        }
    }
    Ok(out)
}

pub(crate) fn split_ident_tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite_store::SqliteHyperGraph;
    use prpl_test_support::TempWorkspace;

    fn assert_set_membership(set: &BTreeSet<String>, present: &[&str], absent: &[&str]) {
        for k in present {
            assert!(set.contains(*k), "expected {k} in {set:?}");
        }
        for k in absent {
            assert!(!set.contains(*k), "did not expect {k} in {set:?}");
        }
    }

    #[test]
    fn index_node_key_sets_classifies_suffixes_buckets_and_token_lengths() {
        let ws = TempWorkspace::new("ctx_unit");
        let store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();
        for k in [
            "fn:src/alpha.rs::my_fn",
            "decl_raw:src/beta.prpl::my_decl",
            "file:src/gamma.rs",
            "crate:delta",
            "fn:tests/t1.rs::t_one_four",
            "fn:src/test_two_five.rs::run",
            "fn:src/three_test.rs::run",
            "fn:src/ab.rs::xy",
            "other:ignored_tok",
            "other:pkg::bad_suffix",
            "foo_fn:ignored_suffix",
            "foo_file:ignored_file",
            "foo_crate:ignored_crate",
        ] {
            let _ = store.intern_node(k).unwrap();
        }
        let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
        let (suffixes, impl_toks, test_toks) = index_node_key_sets(&csr);

        assert_set_membership(
            &suffixes,
            &["my_fn", "my_decl"],
            &["ignored_suffix", "bad_suffix"],
        );
        assert_set_membership(
            &impl_toks,
            &["alpha", "gamma", "delta"],
            &[
                "beta",
                "ab",
                "ignored_tok",
                "ignored_file",
                "ignored_crate",
                "three",
            ],
        );
        assert_set_membership(&test_toks, &["four", "five", "three"], &["one"]);
        assert_eq!(split_ident_tokens("a::b__c"), vec!["a", "b", "c"]);
    }

    #[test]
    fn load_production_vectors_skips_non_production_paths() {
        let ws = TempWorkspace::new("ctx_vecs");
        let mut store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();
        let mut q = [0i8; prpl_constants::graph::HYPERVEC_DIM];
        q[0] = 100;
        store
            .flush_vectors(&[
                crate::vector_embed::NodeVectorRecord {
                    node_key: "fn:src/prod.rs::keep".to_owned(),
                    vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
                    qvec: q,
                    body_t2_hash: "h1".to_owned(),
                },
                crate::vector_embed::NodeVectorRecord {
                    node_key: "fn:tests/skip.rs::drop".to_owned(),
                    vec_kind: VEC_KIND_FN_STRUCT.to_owned(),
                    qvec: q,
                    body_t2_hash: "h2".to_owned(),
                },
            ])
            .unwrap();
        let vecs = load_production_vectors(&store).unwrap();
        assert_eq!(vecs.len(), 1);
        assert_eq!(vecs[0].key, "fn:src/prod.rs::keep");
    }

    #[test]
    fn index_prpl_decl_lines_extracts_file_ast_line_counts() {
        let ws = TempWorkspace::new("ctx_decl");
        let store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();
        store
            .record_edge(
                &[
                    EDGE_IDX_DECL_RAW,
                    "file_ast:a.prpl",
                    "decl_raw:file_ast:a.prpl::foo",
                ],
                1,
                42,
            )
            .unwrap();
        let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
        let mut counts = BTreeMap::new();
        index_prpl_decl_lines(&csr, &mut counts);
        assert_eq!(counts.get("fn:a.prpl::foo"), Some(&42));
    }
}
