//! Incremental whole-repo multi-language indexer and SQL quality gate engine.
//!
//! Replaces external Python indexers and CSV ledgers (`hypergraph_db.py`, `complexity.py`,
//! `readers.csv`) with native Rust delta indexing directly into the 3-table `UUIDv7` hypergraph.

use crate::graph::HyperGraph;
use crate::pipeline::index_prpl_source;
use crate::red_green::QueryDb;
use crate::sqlite_store::SqliteHyperGraph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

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
    /// Elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
}

const INDEX_ROOTS: &[&str] = &[
    "crates", "runtime", "examples", "tests", "web", "formal", "security", "docs",
];

const CORE_FORBID_UNSAFE_CRATES: &[&str] = &[
    "prpl-constants",
    "prpl-config",
    "prpl-query",
    "prpl-diag",
    "prpl-syntax",
    "prpl-pkg",
    "prpl-check",
    "prpl-expand",
    "prpl-pir",
    "prpl-opt",
    "prpl-cli",
];

/// Incrementally index the repository into `store`, unloading deleted/changed files.
pub fn index_repo(store: &mut SqliteHyperGraph, root: &Path) -> io::Result<IndexSummary> {
    let start = Instant::now();
    let existing = store.indexed_file_shas().map_err(err_io)?;
    let disk_files = collect_repo_files(root)?;
    let mut seen_keys = BTreeSet::new();
    let mut summary = IndexSummary::default();
    let mut batch = HyperGraph::new();

    for path in &disk_files {
        process_disk_file(
            store,
            root,
            path,
            &existing,
            &mut seen_keys,
            &mut summary,
            &mut batch,
        )?;
    }
    for stale in existing.keys().filter(|k| !seen_keys.contains(*k)) {
        store.delete_static_file_edges(stale).map_err(err_io)?;
        summary.unloaded += 1;
    }

    index_cargo_deps(store, root, &mut batch)?;
    index_stride_and_formal(store, root, &mut batch)?;
    if batch.edge_count() > 0 {
        store.flush_graph(&batch)?;
    }

    summary.elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(summary)
}

fn collect_repo_files(root: &Path) -> io::Result<BTreeSet<PathBuf>> {
    let mut disk_files = BTreeSet::new();
    for dir_name in INDEX_ROOTS {
        let dir = root.join(dir_name);
        if dir.is_dir() {
            walk_source_files(&dir, &mut disk_files)?;
        }
    }
    Ok(disk_files)
}

#[allow(clippy::too_many_arguments)]
fn process_disk_file(
    store: &mut SqliteHyperGraph,
    root: &Path,
    path: &Path,
    existing: &BTreeMap<String, String>,
    seen_keys: &mut BTreeSet<String>,
    summary: &mut IndexSummary,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    let Ok(rel_path) = path.strip_prefix(root) else {
        return Ok(());
    };
    let rel = rel_path.to_string_lossy().replace('\\', "/");
    let file_key = format!("file:{rel}");
    seen_keys.insert(file_key.clone());
    summary.scanned += 1;

    let Ok(bytes) = std::fs::read(path) else {
        return Ok(());
    };
    let sha_node = format!("file_sha:{}", QueryDb::digest_bytes(&bytes));
    if existing.get(&file_key).map(String::as_str) == Some(sha_node.as_str()) {
        summary.skipped += 1;
        return Ok(());
    }
    if existing.contains_key(&file_key) {
        store.delete_static_file_edges(&file_key).map_err(err_io)?;
    }
    index_single_file(batch, &rel, &file_key, &sha_node, &bytes);
    summary.updated += 1;
    Ok(())
}

/// Execute unified SQL quality gates over the embedded hypergraph.
pub fn run_quality_gates(
    store: &SqliteHyperGraph,
    root: &Path,
    compiler_digest: &str,
) -> io::Result<QualityGateReport> {
    let start = Instant::now();
    let vendor_paths = load_vendor_exceptions(root);
    let mut violations = Vec::new();

    check_file_lengths(store, &vendor_paths, &mut violations)?;
    check_function_complexity(store, &vendor_paths, &mut violations)?;
    check_secret_findings(store, &mut violations)?;
    check_forbid_unsafe(root, &mut violations)?;

    let stats = store.stats().map_err(err_io)?;
    let stride_controls = count_edge_kind(store, "idx:stride")?;
    let formal_artifacts = count_edge_kind(store, "idx:formal")?;
    if stride_controls == 0 {
        violations.push(GateViolation {
            rule: "stride_inventory".to_string(),
            subject: "security/stride.toml".to_string(),
            detail: "zero STRIDE controls indexed".to_string(),
        });
    }
    if formal_artifacts == 0 {
        violations.push(GateViolation {
            rule: "formal_inventory".to_string(),
            subject: "formal/".to_string(),
            detail: "zero formal proof artifacts indexed".to_string(),
        });
    }

    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let passed = violations.is_empty();
    let gate_status = if passed { "ok" } else { "error" };
    let input_digest = QueryDb::digest_bytes(
        format!(
            "files:{}:muts:{}:stride:{}:formal:{}",
            stats.indexed_files, stats.mutable_sites, stride_controls, formal_artifacts
        )
        .as_bytes(),
    );
    let _ = store.record_gate_run(
        "graph-gates",
        &input_digest,
        compiler_digest,
        gate_status,
        stats.indexed_files,
        elapsed_ns,
    );

    Ok(QualityGateReport {
        passed,
        files_checked: stats.indexed_files,
        stride_controls,
        formal_artifacts,
        mutable_sites: stats.mutable_sites,
        violations,
        elapsed_ms: elapsed_ns / 1_000_000,
    })
}

fn index_single_file(
    graph: &mut HyperGraph,
    rel: &str,
    file_key: &str,
    sha_node: &str,
    bytes: &[u8],
) {
    let text = String::from_utf8_lossy(bytes);
    let lines = text.lines().count();
    let lang = detect_lang(rel);
    let unit = detect_unit(rel);
    let loc_bucket = if lines > 1000 && is_code_lang(lang) {
        "loc_bucket:over_1000"
    } else {
        "loc_bucket:ok"
    };
    graph.add_edge(
        &[
            "idx:file",
            file_key,
            &format!("lang:{lang}"),
            &unit,
            sha_node,
            loc_bucket,
        ],
        lines as u64,
        0,
    );

    if lang == "prpl" {
        let _ = index_prpl_source(graph, rel, &text);
    } else if is_brace_lang(lang) {
        index_brace_metrics(graph, rel, file_key, lang, &unit, &text);
    }

    if is_code_lang(lang) {
        scan_secrets_and_env(graph, file_key, &text);
    }
}

fn index_brace_metrics(
    graph: &mut HyperGraph,
    rel: &str,
    file_key: &str,
    lang: &str,
    unit: &str,
    src: &str,
) {
    let mut cur_fn: Option<(String, usize, u64, usize)> = None;
    let mut brace_depth: usize = 0;

    for (idx, raw_line) in src.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') {
            continue;
        }
        if cur_fn.is_none()
            && let Some(name) = extract_fn_name(lang, trimmed)
        {
            cur_fn = Some((name, line_no, 1, brace_depth));
        }

        let opens = trimmed.matches('{').count();
        let closes = trimmed.matches('}').count();
        brace_depth = brace_depth.saturating_add(opens).saturating_sub(closes);

        if let Some((ref name, start_line, ref mut cc, entry_depth)) = cur_fn {
            *cc += count_branch_tokens(trimmed);
            record_brace_mut_sites(graph, rel, file_key, lang, unit, name, line_no, trimmed);
            if closes > 0 && brace_depth <= entry_depth {
                let fn_lines = line_no.saturating_sub(start_line) + 1;
                let cc_val = *cc;
                let fn_name = name.clone();
                let cc_bucket = if cc_val > 15 {
                    "cc_bucket:over_15"
                } else {
                    "cc_bucket:ok"
                };
                let len_bucket = if fn_lines > 80 {
                    "fnlen_bucket:over_80"
                } else {
                    "fnlen_bucket:ok"
                };
                graph.add_edge(
                    &[
                        "idx:fn",
                        file_key,
                        &format!("fn:{rel}::{fn_name}"),
                        cc_bucket,
                        len_bucket,
                    ],
                    cc_val,
                    0,
                );
                cur_fn = None;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn record_brace_mut_sites(
    graph: &mut HyperGraph,
    rel: &str,
    file_key: &str,
    lang: &str,
    unit: &str,
    fn_name: &str,
    line_no: usize,
    trimmed: &str,
) {
    let op = if trimmed.starts_with("if ") || trimmed.contains(" if ") {
        Some("cond")
    } else if trimmed.starts_with("return ") {
        Some("return")
    } else if trimmed.contains(" == ")
        || trimmed.contains(" != ")
        || trimmed.contains(" >= ")
        || trimmed.contains(" <= ")
    {
        Some("cmp")
    } else {
        None
    };
    if let Some(op_name) = op {
        let mut_hash =
            QueryDb::digest_bytes(format!("{rel}::{fn_name}::{op_name}::{trimmed}").as_bytes());
        graph.add_edge(
            &[
                "idx:mut_site",
                file_key,
                unit,
                &format!("lang:{lang}"),
                &format!("mut_op:{op_name}"),
                &format!("mut_id:{}", &mut_hash[..16]),
                &format!("line:{line_no}"),
            ],
            1,
            0,
        );
    }
}

fn scan_secrets_and_env(graph: &mut HyperGraph, file_key: &str, src: &str) {
    let is_fixture = file_key.contains("sec_scan.prpl") || file_key.contains("repo_index.rs");
    for (idx, line) in src.lines().enumerate() {
        let line_no = idx + 1;
        if !is_fixture && line.contains("AKIA") && line.len() >= 20 {
            let trimmed = line.trim();
            if !trimmed.starts_with("//") && !trimmed.contains("EXAMPLE") {
                graph.add_edge(
                    &[
                        "idx:security",
                        file_key,
                        "rule:hardcoded_aws_key",
                        &format!("line:{line_no}"),
                    ],
                    1,
                    0,
                );
            }
        }
        if line.contains("std::env::var(") || line.contains("getenv(") {
            graph.add_edge(
                &["idx:env_read", file_key, &format!("line:{line_no}")],
                1,
                0,
            );
        }
    }
}

fn index_cargo_deps(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    let out = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output()?;
    if !out.status.success() {
        return Ok(());
    }
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return Ok(());
    };
    let Some(pkgs) = val.get("packages").and_then(|v| v.as_array()) else {
        return Ok(());
    };
    let mut workspace_names = BTreeSet::new();
    for pkg in pkgs {
        if let Some(name) = pkg.get("name").and_then(|v| v.as_str()) {
            workspace_names.insert(name.to_string());
        }
    }
    store.delete_edges_by_kind("idx:dep").map_err(err_io)?;
    for pkg in pkgs {
        let Some(src_name) = pkg.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(deps) = pkg.get("dependencies").and_then(|v| v.as_array()) else {
            continue;
        };
        for dep in deps {
            if let Some(dep_name) = dep.get("name").and_then(|v| v.as_str())
                && workspace_names.contains(dep_name)
            {
                batch.add_edge(
                    &[
                        "idx:dep",
                        &format!("crate:{src_name}"),
                        &format!("crate:{dep_name}"),
                    ],
                    1,
                    0,
                );
            }
        }
    }
    Ok(())
}

fn index_stride_and_formal(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    store.delete_edges_by_kind("idx:stride").map_err(err_io)?;
    let stride_path = root.join("security/stride.toml");
    if let Ok(raw) = std::fs::read_to_string(&stride_path)
        && let Ok(doc) = raw.parse::<toml::Value>()
        && let Some(tbl) = doc.as_table()
    {
        for (_cat, val) in tbl {
            if let Some(entries) = val.as_table() {
                for key in entries.keys() {
                    batch.add_edge(
                        &[
                            "idx:stride",
                            "file:security/stride.toml",
                            &format!("stride:{key}"),
                        ],
                        1,
                        0,
                    );
                }
            }
        }
    }

    store.delete_edges_by_kind("idx:formal").map_err(err_io)?;
    let formal_dir = root.join("formal");
    if formal_dir.is_dir() {
        let mut files = BTreeSet::new();
        walk_source_files(&formal_dir, &mut files)?;
        for path in files {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if matches!(ext, "smt2" | "opt" | "qnt" | "c")
                && let Ok(rel) = path.strip_prefix(root)
            {
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                batch.add_edge(
                    &[
                        "idx:formal",
                        &format!("file:{rel_s}"),
                        &format!("proof:{ext}"),
                    ],
                    1,
                    0,
                );
            }
        }
    }
    Ok(())
}

fn check_file_lengths(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), e.samples
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'6964783a66696c65'
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i5 ON i5.edge_id = e.id AND i5.position = 5
             JOIN nodes n5 ON n5.id = i5.node_id AND n5.key = X'6c6f635f6275636b65743a6f7665725f31303030'",
        )
        .map_err(err_io)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(err_io)?;
    for row in rows {
        let (fkey, lines) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
        if is_vendor_or_generated(rel, vendors) {
            continue;
        }
        violations.push(GateViolation {
            rule: "max_file_lines".to_string(),
            subject: rel.to_string(),
            detail: format!("{lines} lines > 1000"),
        });
    }
    Ok(())
}

fn check_function_complexity(
    store: &SqliteHyperGraph,
    vendors: &BTreeMap<String, String>,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT), e.samples
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'6964783a6465636c5f726177'
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id
             JOIN incidence i3 ON i3.edge_id = e.id AND i3.position = 3
             JOIN nodes n3 ON n3.id = i3.node_id AND n3.key = X'63635f6275636b65743a6f7665725f3135'",
        )
        .map_err(err_io)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, decl, cc) = row.map_err(err_io)?;
        let rel = fkey.strip_prefix("file_ast:").unwrap_or(&fkey);
        if is_vendor_or_generated(rel, vendors)
            || (rel.starts_with("examples/") && !rel.starts_with("examples/prpl_task/"))
        {
            continue;
        }
        violations.push(GateViolation {
            rule: "max_cc".to_string(),
            subject: decl,
            detail: format!("CC={cc} > 15"),
        });
    }
    Ok(())
}

fn check_secret_findings(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = store
        .conn()
        .prepare(
            "SELECT CAST(n1.key AS TEXT), CAST(n2.key AS TEXT)
             FROM edges e
             JOIN incidence i0 ON i0.edge_id = e.id AND i0.position = 0
             JOIN nodes n0 ON n0.id = i0.node_id AND n0.key = X'6964783a7365637572697479'
             JOIN incidence i1 ON i1.edge_id = e.id AND i1.position = 1
             JOIN nodes n1 ON n1.id = i1.node_id
             JOIN incidence i2 ON i2.edge_id = e.id AND i2.position = 2
             JOIN nodes n2 ON n2.id = i2.node_id",
        )
        .map_err(err_io)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(err_io)?;
    for row in rows {
        let (fkey, rule) = row.map_err(err_io)?;
        if fkey.contains("sec_scan.prpl") || fkey.contains("repo_index.rs") {
            continue;
        }
        violations.push(GateViolation {
            rule: "secret".to_string(),
            subject: fkey,
            detail: rule,
        });
    }
    Ok(())
}

fn check_forbid_unsafe(root: &Path, violations: &mut Vec<GateViolation>) -> io::Result<()> {
    let cargo_toml = std::fs::read_to_string(root.join("Cargo.toml"))?;
    let ws_forbids = cargo_toml.contains("unsafe_code = \"forbid\"");
    for krate in CORE_FORBID_UNSAFE_CRATES {
        let path = root.join("crates").join(krate).join("Cargo.toml");
        if let Ok(raw) = std::fs::read_to_string(&path)
            && !(ws_forbids && raw.contains("[lints]\nworkspace = true"))
            && !raw.contains("unsafe_code = \"forbid\"")
        {
            violations.push(GateViolation {
                rule: "unsafe_forbid".to_string(),
                subject: format!("crates/{krate}/Cargo.toml"),
                detail: "missing workspace unsafe_code = \"forbid\"".to_string(),
            });
        }
    }
    Ok(())
}

fn count_edge_kind(store: &SqliteHyperGraph, kind: &str) -> io::Result<u64> {
    store
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM incidence i JOIN nodes n ON n.id = i.node_id \
             WHERE i.position = 0 AND n.key = ?1",
            rusqlite::params![kind.as_bytes()],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| u64::try_from(v).unwrap_or(0))
        .map_err(err_io)
}

fn load_vendor_exceptions(root: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(raw) = std::fs::read_to_string(root.join("tooling/standards/ownership.toml")) else {
        return map;
    };
    let Ok(doc) = raw.parse::<toml::Value>() else {
        return map;
    };
    if let Some(arr) = doc
        .get("complexity")
        .and_then(|c| c.get("vendor"))
        .and_then(|v| v.as_array())
    {
        for entry in arr {
            if let Some(p) = entry.get("path").and_then(|v| v.as_str()) {
                let sha = entry
                    .get("sha256")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                map.insert(p.to_string(), sha);
            }
        }
    }
    map
}

fn is_vendor_or_generated(rel: &str, vendors: &BTreeMap<String, String>) -> bool {
    if rel.starts_with("site/") || rel.starts_with("web/pkg/") || rel.starts_with("web/vendor/") {
        return true;
    }
    vendors.keys().any(|vp| rel == vp || rel.starts_with(vp))
}

fn walk_source_files(dir: &Path, out: &mut BTreeSet<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if matches!(
            s.as_ref(),
            ".git" | "target" | "node_modules" | "__pycache__" | "pkg" | "vendor"
        ) {
            continue;
        }
        if path.is_dir() {
            walk_source_files(&path, out)?;
        } else if path.is_file() {
            out.insert(path);
        }
    }
    Ok(())
}

fn detect_lang(rel: &str) -> &'static str {
    match Path::new(rel).extension().and_then(|e| e.to_str()) {
        Some("rs") => "rust",
        Some("prpl") => "prpl",
        Some("c" | "h") => "c11",
        Some("js" | "mjs" | "cjs") => "js",
        Some("ts" | "tsx") => "ts",
        Some("md") => "md",
        Some("toml") => "toml",
        Some("smt2" | "qnt" | "opt") => "formal",
        _ => "other",
    }
}

fn is_code_lang(lang: &str) -> bool {
    matches!(lang, "rust" | "prpl" | "c11" | "js" | "ts")
}

fn is_brace_lang(lang: &str) -> bool {
    matches!(lang, "rust" | "c11" | "js" | "ts")
}

fn detect_unit(rel: &str) -> String {
    let mut parts = rel.split('/');
    match (parts.next(), parts.next()) {
        (Some("crates"), Some(krate)) => format!("crate:{krate}"),
        (Some(top), _) => format!("dir:{top}"),
        _ => "dir:root".to_string(),
    }
}

fn extract_fn_name(lang: &str, trimmed: &str) -> Option<String> {
    if lang == "rust" && (trimmed.starts_with("fn ") || trimmed.contains(" fn ")) {
        let after = trimmed.split("fn ").nth(1)?;
        let name = after.split(['(', '<', ' ']).next()?;
        if !name.is_empty() {
            return Some(name.to_string());
        }
    }
    if matches!(lang, "js" | "ts")
        && (trimmed.starts_with("function ") || trimmed.contains(" function "))
    {
        let after = trimmed.split("function ").nth(1)?;
        let name = after.split(['(', ' ']).next()?;
        if !name.is_empty() {
            return Some(name.to_string());
        }
    }
    None
}

fn count_branch_tokens(line: &str) -> u64 {
    let mut count = 0u64;
    for kw in ["if ", "else if ", "while ", "for ", "match ", "&&", "||"] {
        count += line.matches(kw).count() as u64;
    }
    count
}

#[allow(clippy::needless_pass_by_value)]
fn err_io(err: rusqlite::Error) -> io::Error {
    io::Error::other(err.to_string())
}
