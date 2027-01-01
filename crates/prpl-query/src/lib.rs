//! Pure-Rust 3-table `UUIDv7` hypergraph and red-green incremental query engine for PRPL.
//!
//! Reuses `prpl_stdlib::iso::uuid_v7` and works identically on native targets and `wasm32-unknown-unknown`.

#[cfg(not(target_arch = "wasm32"))]
pub mod assurance_schema;
#[cfg(not(target_arch = "wasm32"))]
pub mod bidir_search;
#[cfg(not(target_arch = "wasm32"))]
pub mod crate_test_cache;
#[cfg(not(target_arch = "wasm32"))]
pub mod debt;
pub mod evidence;
pub mod fastrange;
#[cfg(not(target_arch = "wasm32"))]
pub mod gates;
#[cfg(not(target_arch = "wasm32"))]
pub mod gbdt_eval;
pub mod graph;
#[cfg(not(target_arch = "wasm32"))]
pub mod hypervec_analysis;
#[cfg(not(target_arch = "wasm32"))]
pub mod loop_leak;
#[cfg(not(target_arch = "wasm32"))]
pub mod mutate_engine;
#[cfg(not(target_arch = "wasm32"))]
#[path = "unified_analyzer/ota_safety.rs"]
pub mod ota_safety;
#[cfg(not(target_arch = "wasm32"))]
pub mod packed_csr;
pub mod pipeline;
#[cfg(not(target_arch = "wasm32"))]
pub mod policy;
#[cfg(not(target_arch = "wasm32"))]
pub mod quality_metrics;
#[cfg(not(target_arch = "wasm32"))]
pub mod query_cli;
pub mod red_green;
#[cfg(not(target_arch = "wasm32"))]
pub mod release_plan;
#[cfg(not(target_arch = "wasm32"))]
pub mod repo_index;
#[cfg(not(target_arch = "wasm32"))]
pub mod shard_federation;
#[cfg(not(target_arch = "wasm32"))]
pub mod sqlite_store;
#[cfg(not(target_arch = "wasm32"))]
pub mod unified_analyzer;
pub mod vector_embed;
#[cfg(not(target_arch = "wasm32"))]
pub mod vector_geometry;

pub use graph::{HyperEdge, HyperGraph, QueryStore};
pub use pipeline::{PrplFileReport, index_prpl_source, strip_trivia};
pub use prpl_stdlib::iso::uuid_v7;
pub use red_green::{QueryDb, QueryStatus};
#[cfg(not(target_arch = "wasm32"))]
pub use sqlite_store::{
    BatchWriteStats, CalleeSummary, CloneCluster, DEFAULT_PAGE_SIZE, GraphStats,
    HypergraphBatchWriter, KeysetCursor, KeysetPage, MAX_PAGE_SIZE, MutSitePageRow, QueryFactory,
    SqliteHyperGraph, SqliteStorageConfig, SupplyChainReport, TriageEntry, Type3CloneReport,
    VectorPageRow, blob_prefix_bounds,
};

#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

/// Compute and memoize `sha256(std::env::current_exe())` on native targets.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn current_exe_sha256() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        // A package upgrade can replace the pathname while the old process runs.
        #[cfg(target_os = "linux")]
        let file = std::fs::File::open("/proc/self/exe");
        #[cfg(not(target_os = "linux"))]
        let file = std::env::current_exe().and_then(std::fs::File::open);
        let mut h = Sha256::new();
        if file
            .and_then(|mut f| std::io::copy(&mut f, &mut h))
            .is_err()
        {
            // Never share entries between unreadable compilers of the same version.
            return uuid_v7();
        }
        format!("{:x}", h.finalize())
    })
}

/// Compute and memoize `sha256(rustc -vV)` for Rust-crate test and mutation cache keys.
///
/// Rust crate unit tests and `cargo-mutastic` runs depend on `crate_closure_digest` and the
/// `rustc` toolchain, not on the `prpl` binary digest. Failing closed to a fresh `UUIDv7`
/// prevents cache reuse if `rustc` cannot be queried.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn rustc_version_digest() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        let Ok(out) = std::process::Command::new("rustc").arg("-vV").output() else {
            return uuid_v7();
        };
        if !out.status.success() || out.stdout.is_empty() {
            return uuid_v7();
        }
        let mut h = Sha256::new();
        h.update(&out.stdout);
        format!("{:x}", h.finalize())
    })
}

/// Resolve `$XDG_CACHE_HOME/prpl/hypergraph.sqlite` (respecting `PRPL_NO_CACHE=1` and `PRPL_CACHE_DIR`).
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn default_hypergraph_path() -> Option<PathBuf> {
    if std::env::var(prpl_constants::env::NO_CACHE).ok().as_deref() == Some("1") {
        return None;
    }
    if let Ok(custom) = std::env::var(prpl_constants::CACHE_DIR_ENV)
        && !custom.is_empty()
    {
        return Some(PathBuf::from(custom).join("hypergraph.sqlite"));
    }
    if let Ok(xdg) = std::env::var(prpl_constants::env::XDG_CACHE_HOME)
        && !xdg.is_empty()
    {
        return Some(PathBuf::from(xdg).join("prpl").join("hypergraph.sqlite"));
    }
    std::env::var(prpl_constants::env::HOME)
        .ok()
        .filter(|h| !h.is_empty())
        .map(|h| {
            PathBuf::from(h)
                .join(".cache")
                .join("prpl")
                .join("hypergraph.sqlite")
        })
}

/// Default repository-scoped qualification hypergraph path.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn default_repo_hypergraph_path(root: &Path) -> PathBuf {
    root.join(prpl_constants::graph::DEFAULT_REPO_GRAPH_REL)
}

/// Persist `graph` into a real `SQLite` 3-table `UUIDv7` database with fail-closed corruption recovery.
#[cfg(not(target_arch = "wasm32"))]
pub fn flush_to_sqlite(graph: &HyperGraph, db_path: &Path) -> std::io::Result<()> {
    let mut store = SqliteHyperGraph::open(db_path)?;
    store.flush_graph(graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intern_uses_stdlib_uuid_v7_and_reuses_id_per_key() {
        let mut g = HyperGraph::new();
        let a = g.intern("file:examples/hello.prpl");
        let b = g.intern("file:examples/hello.prpl");
        assert_eq!(a, b);
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "7");
        let e = g.add_edge(&["pass:parse", "file:examples/hello.prpl"], 1, 42);
        assert_eq!(&e[14..15], "7");
    }

    #[test]
    fn red_green_early_cutoff_keeps_unchanged_outputs_green() {
        let mut db = QueryDb::new("compiler-sha-1");
        let (v1, s1) = db.eval("check", "fn:calc", "body-v1", 1_000, || {
            b"sig:int->int".to_vec()
        });
        assert_eq!(s1, QueryStatus::RedChanged);
        assert_eq!(v1, b"sig:int->int");

        // Identical input -> GreenHit (zero recomputation).
        let (_, s2) = db.eval("check", "fn:calc", "body-v1", 500, || unreachable!());
        assert_eq!(s2, QueryStatus::GreenHit);

        // Body edited, but signature output identical -> GreenCutoff (callers stay green!).
        let (_, s3) = db.eval("check", "fn:calc", "body-v2", 800, || {
            b"sig:int->int".to_vec()
        });
        assert_eq!(s3, QueryStatus::GreenCutoff);

        // Signature changed -> RedChanged.
        let (_, s4) = db.eval("check", "fn:calc", "body-v3", 900, || {
            b"sig:int->float".to_vec()
        });
        assert_eq!(s4, QueryStatus::RedChanged);

        assert!(db.graph().edge_count() >= 2);
        assert!(db.graph().to_sqlite_sql().contains("incidence_by_node"));
    }

    #[test]
    fn compiler_digest_change_invalidates_cached_memos() {
        let mut db1 = QueryDb::new("compiler-a");
        let (_, s1) = db1.eval("pir", "fn:f", "in1", 10, || b"pir-1".to_vec());
        assert_eq!(s1, QueryStatus::RedChanged);
        let mut db2 = QueryDb::new("compiler-b");
        let (_, s2) = db2.eval("pir", "fn:f", "in1", 10, || b"pir-1".to_vec());
        assert_eq!(s2, QueryStatus::RedChanged);
    }
}
