//! Repository file walking, Cargo dependency graph, STRIDE, formal, and supply-chain indexing.

use super::{IndexOptions, err_io};
use crate::graph::HyperGraph;
use crate::sqlite_store::SqliteHyperGraph;
use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DEP, EDGE_IDX_EXT_DEP, EDGE_IDX_FORMAL, EDGE_IDX_STRIDE,
    INDEX_ROOTS, STRIDE_TOML_REL, TOOL_CARGO,
};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Standard polyglot source roots scanned when `--allow-adapters` is active and `--include` is empty.
const POLYGLOT_INDEX_ROOTS: &[&str] = &["cmd", "internal", "pkg", "lib", "packages", "app"];

/// Hyperedge kind for Cargo `[dev-dependencies]` (tracked separately from the compile-time DAG `idx:dep`).
const EDGE_IDX_DEV_DEP: &str = "idx:dev_dep";

pub(super) fn collect_repo_files(
    root: &Path,
    opts: &IndexOptions,
    extra_exts: &BTreeSet<String>,
) -> io::Result<BTreeSet<PathBuf>> {
    let mut disk_files = BTreeSet::new();
    if opts.include_dirs.is_empty() {
        let polyglot: &[&str] = if opts.allow_adapters {
            POLYGLOT_INDEX_ROOTS
        } else {
            &[]
        };
        for dir_name in INDEX_ROOTS
            .iter()
            .copied()
            .chain(std::iter::once("src"))
            .chain(polyglot.iter().copied())
        {
            let dir = root.join(dir_name);
            if dir.is_dir()
                && !(dir_name == "pkg" && is_wasm_pack_pkg_dir(root, &dir))
                && !is_excluded_path(root, &dir, &opts.exclude_dirs)
            {
                walk_source_files_filtered(root, &dir, &opts.exclude_dirs, &mut disk_files)?;
            }
        }
        collect_root_source_files(root, &opts.exclude_dirs, extra_exts, &mut disk_files);
    } else {
        for inc in &opts.include_dirs {
            let target = root.join(inc);
            if target.is_dir() && !is_excluded_path(root, &target, &opts.exclude_dirs) {
                walk_source_files_filtered(root, &target, &opts.exclude_dirs, &mut disk_files)?;
            } else if target.is_file() && !is_excluded_path(root, &target, &opts.exclude_dirs) {
                disk_files.insert(target);
            }
        }
    }
    Ok(disk_files)
}

fn is_excluded_path(root: &Path, path: &Path, excludes: &[String]) -> bool {
    if excludes.is_empty() {
        return false;
    }
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let fname = path
        .file_name()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    excludes.iter().any(|ex| {
        let norm = ex.trim_matches('/');
        !norm.is_empty()
            && (rel == norm || rel.starts_with(&format!("{norm}/")) || fname.as_ref() == norm)
    })
}

fn collect_root_source_files(
    root: &Path,
    excludes: &[String],
    extra_exts: &BTreeSet<String>,
    out: &mut BTreeSet<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if is_excluded_path(root, &path, excludes) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let is_builtin = matches!(ext.as_deref(), Some("prpl" | "py" | "c" | "rs"));
        let is_adapter = ext.as_deref().is_some_and(|e| extra_exts.contains(e));
        if path.is_file() && (is_builtin || is_adapter) {
            out.insert(path);
        }
    }
}

pub(super) fn walk_source_files(dir: &Path, out: &mut BTreeSet<PathBuf>) -> io::Result<()> {
    walk_source_files_filtered(dir, dir, &[], out)
}

fn is_wasm_pack_pkg_dir(root: &Path, path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    if matches!(rel.as_str(), "web/pkg" | "site/ide/pkg") {
        return true;
    }
    if !path.join("package.json").is_file() {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return false;
    };
    entries.flatten().any(|e| {
        e.file_name()
            .to_str()
            .is_some_and(|n| n.ends_with("_bg.wasm"))
    })
}

fn walk_source_files_filtered(
    root: &Path,
    dir: &Path,
    excludes: &[String],
    out: &mut BTreeSet<PathBuf>,
) -> io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let s = name.to_string_lossy();
        if matches!(
            s.as_ref(),
            ".git" | "target" | "node_modules" | "__pycache__" | "vendor"
        ) || (s.as_ref() == "pkg" && is_wasm_pack_pkg_dir(root, &path))
            || is_excluded_path(root, &path, excludes)
        {
            continue;
        }
        if path.is_dir() {
            walk_source_files_filtered(root, &path, excludes, out)?;
        } else if path.is_file() {
            out.insert(path);
        }
    }
    Ok(())
}

pub(super) fn index_cargo_deps(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    if !root.join("Cargo.toml").is_file() {
        store.delete_edges_by_kind(EDGE_IDX_DEP).map_err(err_io)?;
        store
            .delete_edges_by_kind(EDGE_IDX_DEV_DEP)
            .map_err(err_io)?;
        return Ok(());
    }
    let out = match Command::new(TOOL_CARGO)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output()
    {
        Ok(out) => out,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    if !out.status.success() {
        return Ok(());
    }
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return Ok(());
    };
    let Some(pkgs) = val.get("packages").and_then(|v| v.as_array()) else {
        return Ok(());
    };
    let workspace_names: BTreeSet<String> = pkgs
        .iter()
        .filter_map(|p| p.get("name").and_then(|v| v.as_str()).map(str::to_string))
        .collect();
    store.delete_edges_by_kind(EDGE_IDX_DEP).map_err(err_io)?;
    store
        .delete_edges_by_kind(EDGE_IDX_DEV_DEP)
        .map_err(err_io)?;
    for pkg in pkgs {
        emit_pkg_deps(pkg, &workspace_names, batch);
    }
    Ok(())
}

fn emit_pkg_deps(
    pkg: &serde_json::Value,
    workspace_names: &BTreeSet<String>,
    batch: &mut HyperGraph,
) {
    let Some(src_name) = pkg.get("name").and_then(|v| v.as_str()) else {
        return;
    };
    let Some(deps) = pkg.get("dependencies").and_then(|v| v.as_array()) else {
        return;
    };
    for dep in deps {
        if let Some(dep_name) = dep.get("name").and_then(|v| v.as_str())
            && workspace_names.contains(dep_name)
        {
            let edge_kind = match dep.get("kind").and_then(|v| v.as_str()) {
                Some("dev") => EDGE_IDX_DEV_DEP,
                _ => EDGE_IDX_DEP,
            };
            batch.add_edge(
                &[
                    edge_kind,
                    &format!("crate:{src_name}"),
                    &format!("crate:{dep_name}"),
                ],
                1,
                0,
            );
        }
    }
}

pub(super) fn index_stride_and_formal(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    store
        .delete_edges_by_kind(EDGE_IDX_STRIDE)
        .map_err(err_io)?;
    index_stride_toml(root, batch);
    store
        .delete_edges_by_kind(EDGE_IDX_FORMAL)
        .map_err(err_io)?;
    index_formal_dir(root, batch)
}

fn index_stride_toml(root: &Path, batch: &mut HyperGraph) {
    let stride_path = root.join(STRIDE_TOML_REL);
    let Ok(raw) = std::fs::read_to_string(&stride_path) else {
        return;
    };
    let Ok(doc) = raw.parse::<toml::Value>() else {
        return;
    };
    let Some(tbl) = doc.as_table() else {
        return;
    };
    let file_node = format!("file:{STRIDE_TOML_REL}");
    for entries in tbl.values().filter_map(toml::Value::as_table) {
        for key in entries.keys() {
            batch.add_edge(
                &[EDGE_IDX_STRIDE, &file_node, &format!("stride:{key}")],
                1,
                0,
            );
        }
    }
}

fn index_formal_dir(root: &Path, batch: &mut HyperGraph) -> io::Result<()> {
    let formal_dir = root.join("formal");
    if !formal_dir.is_dir() {
        return Ok(());
    }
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
                    EDGE_IDX_FORMAL,
                    &format!("file:{rel_s}"),
                    &format!("proof:{ext}"),
                ],
                1,
                0,
            );
        }
    }
    Ok(())
}

pub(super) fn index_supply_chain(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    store
        .delete_edges_by_kind(EDGE_IDX_EXT_DEP)
        .map_err(err_io)?;
    index_cargo_lock(root, batch);
    store
        .delete_edges_by_kind(EDGE_IDX_C11_SINK)
        .map_err(err_io)?;
    index_c11_sinks(root, batch)
}

fn index_cargo_lock(root: &Path, batch: &mut HyperGraph) {
    let Ok(raw) = std::fs::read_to_string(root.join("Cargo.lock")) else {
        return;
    };
    let Ok(doc) = raw.parse::<toml::Value>() else {
        return;
    };
    let Some(pkgs) = doc.get("package").and_then(toml::Value::as_array) else {
        return;
    };
    for pkg in pkgs {
        let Some(name) = pkg.get("name").and_then(toml::Value::as_str) else {
            continue;
        };
        let Some(source) = pkg.get("source").and_then(toml::Value::as_str) else {
            continue;
        };
        let ver = pkg
            .get("version")
            .and_then(toml::Value::as_str)
            .unwrap_or("0.0.0");
        batch.add_edge(
            &[
                EDGE_IDX_EXT_DEP,
                &format!("ext:{name}"),
                &format!("ver:{ver}"),
                &format!("src:{source}"),
            ],
            1,
            0,
        );
    }
}

fn index_c11_sinks(root: &Path, batch: &mut HyperGraph) -> io::Result<()> {
    let mut files = BTreeSet::new();
    for rel_dir in ["runtime/c11", "crates/prpl-backend-c11/c_src"] {
        let dir = root.join(rel_dir);
        if dir.is_dir() {
            walk_source_files(&dir, &mut files)?;
        }
    }
    for path in files {
        scan_c11_file_sinks(root, &path, batch);
    }
    Ok(())
}

fn scan_c11_file_sinks(root: &Path, path: &Path, batch: &mut HyperGraph) {
    const SINKS: &[&str] = &[
        "malloc(", "calloc(", "realloc(", "memcpy(", "memmove(", "setjmp(", "longjmp(", "popen(",
        "system(", "dlopen(",
    ];
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !matches!(ext, "c" | "h") {
        return;
    }
    let Ok(rel) = path.strip_prefix(root) else {
        return;
    };
    let Ok(src) = std::fs::read_to_string(path) else {
        return;
    };
    let file_node = format!("file:{}", rel.to_string_lossy().replace('\\', "/"));
    for (idx, line) in src.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') {
            continue;
        }
        for &sink in SINKS {
            if trimmed.contains(sink) {
                let sname = sink.trim_end_matches('(');
                batch.add_edge(
                    &[
                        EDGE_IDX_C11_SINK,
                        &file_node,
                        &format!("sink:{sname}"),
                        &format!("line:{}", idx + 1),
                    ],
                    1,
                    0,
                );
            }
        }
    }
}
