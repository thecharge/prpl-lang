//! Incremental whole-repo multi-language indexer and SQL quality gate engine.
//!
//! Replaces external Python indexers and CSV ledgers (`hypergraph_db.py`, `complexity.py`,
//! `readers.csv`) with native Rust delta indexing directly into the 3-table `UUIDv7` hypergraph.

pub mod adapters;
mod c11_pp;
mod ci_workflow;
mod gates;
mod metrics;
mod parity_matrix;
mod perf_telemetry;
mod req_closure;
mod rust_ast;
mod sec_boundary;
mod walker;

pub use adapters::{
    AdapterEdge, AdapterManifest, AdapterMode, LoadedAdapters, discover_adapters,
    parse_adapter_ndjson, prepare_adapters, validate_adapter_command,
};

pub use c11_pp::{gate_embedded_parity_and_safety, record_embedded_chip_run};
pub use gates::{
    collect_heuristic_fn_advisories, gate_c11_lock_blocking_io, gate_ci_workflow_contracts,
    gate_ir_wildcard_exhaustiveness, gate_test_spawn_raii, run_quality_gates,
};
pub use parity_matrix::{CANONICAL_BACKENDS, gate_backend_parity_matrix, record_parity_run};
pub use perf_telemetry::{gate_perf_telemetry_budget, record_perf_run};
pub use req_closure::{
    ReqContract, emit_contract_edges, gate_requirement_closure, index_test_annotations,
    parse_req_contracts, record_req_closure_run,
};
pub use sec_boundary::gate_security_boundary_dominance;

use crate::graph::HyperGraph;
use crate::red_green::QueryDb;
use crate::sqlite_store::{LangParserCoverage, SqliteHyperGraph};
use crate::vector_embed::NodeVectorRecord;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Custom directory include/exclude and external adapter options for `prpl graph index`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexOptions {
    /// Optional explicit repo-relative roots to index (replaces default allowlist when non-empty).
    pub include_dirs: Vec<String>,
    /// Optional repo-relative directories or directory names to exclude from indexing.
    pub exclude_dirs: Vec<String>,
    /// Opt-in flag enabling external language indexer adapters (`adapters/*.toml`).
    pub allow_adapters: bool,
    /// Optional explicit directory containing external adapter manifests (`--adapter-dir`).
    pub adapter_dir: Option<PathBuf>,
}

/// Summary of an incremental repository index pass.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndexSummary {
    /// Files scanned on disk.
    pub scanned: usize,
    /// Files re-indexed because their content digest changed.
    pub updated: usize,
    /// Unchanged files skipped via hypergraph digest match.
    pub skipped: usize,
    /// Deleted files unloaded from the hypergraph.
    pub unloaded: usize,
    /// Elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
    /// Per-language parser coverage and failure counts (`Task 4.7`).
    pub parser_coverage: BTreeMap<String, LangParserCoverage>,
    /// External adapter manifests skipped because `--allow-adapters` was not passed.
    #[serde(default)]
    pub adapters_skipped: usize,
    /// Total hyperedges ingested from external language indexer adapters.
    #[serde(default)]
    pub adapter_edges: usize,
}

/// One quality gate finding reported by `run_quality_gates`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateViolation {
    /// Gate rule identifier (e.g. `max_file_lines`, `max_cc`, `unsafe_forbid`, `secret`).
    pub rule: String,
    /// Affected file or symbol.
    pub subject: String,
    /// Observed value or short description.
    pub detail: String,
}

/// Aggregate result of all SQL hypergraph quality gates.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QualityGateReport {
    /// Whether all mandatory quality gates passed.
    pub passed: bool,
    /// Gate run status (`"ok"`, `"unpopulated_store"`, or `"failed"`).
    pub status: String,
    /// Number of indexed source files checked.
    pub files_checked: u64,
    /// Number of STRIDE security controls indexed.
    pub stride_controls: u64,
    /// Number of formal proof artifacts indexed.
    pub formal_artifacts: u64,
    /// Number of indexed mutable sites.
    pub mutable_sites: u64,
    /// List of blocking gate violations (empty when `passed == true`).
    pub violations: Vec<GateViolation>,
    /// Full wall elapsed time in milliseconds across all executed gate phases.
    pub elapsed_ms: u64,
    /// Elapsed time for base SQL quality gates in milliseconds.
    #[serde(default)]
    pub base_ms: u64,
    /// Elapsed time for unified hypergraph gates in milliseconds.
    #[serde(default)]
    pub unified_ms: u64,
    /// Elapsed time for off-codebase policy engine gates in milliseconds.
    #[serde(default)]
    pub policy_ms: u64,
}

struct IndexPass<'a> {
    store: &'a mut SqliteHyperGraph,
    root: &'a Path,
    existing: &'a BTreeMap<String, String>,
    seen_keys: BTreeSet<String>,
    summary: IndexSummary,
    batch: HyperGraph,
    vectors: Vec<NodeVectorRecord>,
    ci_policy: ci_workflow::CiPolicy,
    sec_policy: sec_boundary::SecurityBoundaryPolicy,
    perf_cfg: perf_telemetry::PerfBaselinesConfig,
    adapters: adapters::LoadedAdapters,
}

/// Incrementally index the repository into `store`, unloading deleted/changed files.
pub fn index_repo(store: &mut SqliteHyperGraph, root: &Path) -> io::Result<IndexSummary> {
    index_repo_with_options(store, root, &IndexOptions::default())
}

/// Incrementally index the repository into `store` with custom `--include`/`--exclude` roots (`Task 4.6`).
pub fn index_repo_with_options(
    store: &mut SqliteHyperGraph,
    root: &Path,
    opts: &IndexOptions,
) -> io::Result<IndexSummary> {
    let start = Instant::now();
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(prpl_diag::error_text!(graph_missing_root), root.display()),
        ));
    }
    for inc in &opts.include_dirs {
        let target = root.join(inc);
        if !target.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    prpl_diag::error_text!(graph_missing_include),
                    target.display()
                ),
            ));
        }
    }
    let loaded_adapters =
        adapters::prepare_adapters(root, opts.allow_adapters, opts.adapter_dir.as_deref())?;
    let extra_exts = loaded_adapters.claimed_extensions();
    let existing = store.indexed_file_shas().map_err(err_io)?;
    let disk_files = walker::collect_repo_files(root, opts, &extra_exts)
        .map_err(|e| io_with_path(root, "scan repository", e))?;
    let summary = IndexSummary {
        adapters_skipped: loaded_adapters.skipped,
        ..IndexSummary::default()
    };
    let mut pass = IndexPass {
        store,
        root,
        existing: &existing,
        seen_keys: BTreeSet::new(),
        summary,
        batch: HyperGraph::new(),
        vectors: Vec::new(),
        ci_policy: ci_workflow::CiPolicy::load(root),
        sec_policy: sec_boundary::SecurityBoundaryPolicy::load(root),
        perf_cfg: perf_telemetry::PerfBaselinesConfig::load(root),
        adapters: loaded_adapters,
    };

    for path in &disk_files {
        process_disk_file(&mut pass, path)?;
    }
    for stale in existing.keys().filter(|k| !pass.seen_keys.contains(*k)) {
        unload_stale_file(pass.store, stale)?;
        pass.summary.unloaded += 1;
    }

    index_repo_manifests(&mut pass)?;
    flush_index_pass(&mut pass)?;

    pass.summary.parser_coverage = pass.store.parser_coverage().map_err(err_io)?;
    pass.summary.elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(pass.summary)
}

fn index_repo_manifests(pass: &mut IndexPass<'_>) -> io::Result<()> {
    walker::index_cargo_deps(pass.store, pass.root, &mut pass.batch)?;
    walker::index_stride_and_formal(pass.store, pass.root, &mut pass.batch)?;
    walker::index_supply_chain(pass.store, pass.root, &mut pass.batch)?;
    parity_matrix::index_parity_matrix(pass.store, pass.root, &mut pass.batch)?;
    perf_telemetry::index_perf_baselines(pass.store, pass.root, &mut pass.batch)?;
    req_closure::index_req_contracts(pass.store, pass.root, &mut pass.batch)
}

fn flush_index_pass(pass: &mut IndexPass<'_>) -> io::Result<()> {
    if pass.batch.edge_count() > 0 {
        let mut writer = pass.store.batch_writer().map_err(err_io)?;
        writer.queue_hypergraph(&pass.batch);
        writer.flush().map_err(err_io)?;
    }
    if !pass.vectors.is_empty() {
        pass.store.flush_vectors(&pass.vectors)?;
    }
    Ok(())
}

fn unload_stale_file(store: &mut SqliteHyperGraph, stale: &str) -> io::Result<()> {
    store.delete_static_file_edges(stale).map_err(err_io)?;
    if let Some(rel) = stale.strip_prefix("file:") {
        store
            .delete_static_file_edges(&format!("file_ast:{rel}"))
            .map_err(err_io)?;
    }
    Ok(())
}

fn process_disk_file(pass: &mut IndexPass<'_>, path: &Path) -> io::Result<()> {
    let Ok(rel_path) = path.strip_prefix(pass.root) else {
        return Ok(());
    };
    let rel = rel_path.to_string_lossy().replace('\\', "/");
    let file_key = format!("file:{rel}");
    pass.seen_keys.insert(file_key.clone());
    pass.summary.scanned += 1;

    let Ok(bytes) = std::fs::read(path) else {
        return Ok(());
    };
    let sha_node = format!("file_sha:{}", QueryDb::digest_bytes(&bytes));
    if pass.existing.get(&file_key).map(String::as_str) == Some(sha_node.as_str()) {
        pass.summary.skipped += 1;
        return Ok(());
    }
    if pass.existing.contains_key(&file_key) {
        pass.store
            .delete_static_file_edges(&file_key)
            .map_err(err_io)?;
        pass.store
            .delete_static_file_edges(&format!("file_ast:{rel}"))
            .map_err(err_io)?;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let matching_adapters: Vec<adapters::AdapterManifest> =
        pass.adapters.matching(&ext).into_iter().cloned().collect();
    let has_override = matching_adapters
        .iter()
        .any(|a| a.mode == adapters::AdapterMode::Override);

    if has_override {
        metrics::index_file_header_only(&mut pass.batch, &rel, &file_key, &sha_node, &bytes);
    } else {
        metrics::index_single_file(
            &mut pass.batch,
            &mut pass.vectors,
            &rel,
            &file_key,
            &sha_node,
            &bytes,
        );
        rust_ast::index_file(&mut pass.batch, &rel, &file_key, &bytes);
        c11_pp::index_file(&mut pass.batch, &rel, &file_key, &bytes);
    }
    ci_workflow::index_file(&mut pass.batch, &pass.ci_policy, &rel, &file_key, &bytes);
    sec_boundary::index_file(&mut pass.batch, &pass.sec_policy, &rel, &file_key, &bytes);
    perf_telemetry::index_file(&mut pass.batch, &pass.perf_cfg, &rel, &file_key, &bytes);
    req_closure::index_test_annotations(&mut pass.batch, &file_key, &bytes);
    for adapter in &matching_adapters {
        let added =
            adapters::run_adapter_for_file(adapter, pass.root, &rel, path, &mut pass.batch)?;
        pass.summary.adapter_edges += added;
    }
    pass.summary.updated += 1;
    Ok(())
}

#[allow(clippy::needless_pass_by_value)]
pub(super) fn err_io(err: rusqlite::Error) -> io::Error {
    io::Error::other(err.to_string())
}

pub(super) fn io_with_path(path: &Path, action: &str, err: io::Error) -> io::Error {
    let msg = err.to_string();
    let display = path.display().to_string();
    if msg.contains(&display) {
        return err;
    }
    io::Error::new(
        err.kind(),
        format!(
            prpl_diag::error_text!(graph_io_with_path),
            action, display, err
        ),
    )
}
