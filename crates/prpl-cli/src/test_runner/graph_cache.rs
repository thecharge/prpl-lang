//! Hypergraph-backed test receipt cache for `prpl test --cached`.
//!
//! Computes a deterministic closure SHA-256 over the target PRPL source files,
//! optional package manifest, active execution profile, and compiler executable
//! digest. Passing runs are stored in `<project_root>/.prpl/hypergraph.sqlite`
//! via [`prpl_query::SqliteHyperGraph`]; failing runs are never cached.

use crate::commands_core::{find_flag_value, resolve_effective_level};
use prpl_constants::graph::EXIT_OK;
use prpl_query::{SqliteHyperGraph, current_exe_sha256};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const FLAG_CACHED: &str = "--cached";
const FLAG_NO_CACHE: &str = "--no-cache";
const FLAG_UPDATE: &str = "--update";
const FLAG_VM: &str = "--vm";
const FLAG_JSON: &str = "--json";
const FLAG_BACKEND: &str = "--backend";
const FLAG_MEM_ENGINE: &str = "--mem-engine";
const FLAG_MEM: &str = "--mem";
const EXTRA_TOGGLE_FLAGS: &[&str] = &["--ci", "--coverage"];
const EXTRA_VALUE_FLAGS: &[&str] = &[
    "--tier",
    "--filter",
    "--seed",
    "--timeout-ms",
    "--profile",
    "--arch",
    "--simd",
    "--slab-bytes",
];
const CACHE_DB_REL: &str = ".prpl/hypergraph.sqlite";
const ENGINE_VM: &str = "vm";
const ENGINE_DEFAULT: &str = "c11";
const MEM_DEFAULT: &str = "both";
const GATE_PREFIX: &str = "prpl_test";
const STATUS_OK: &str = "ok";
const NO_CACHE_ENABLED_VAL: &str = "1";
const HASH_DOMAIN_TAG: &[u8] = b"prpl-test-hypergraph-cache-v1\0";
const PASS_SAMPLES_MIN: u64 = 1;
const ZERO_ELAPSED_MS: u64 = 0;

/// Deterministic execution profile and cache coordinates for one `prpl test --cached` invocation.
pub(crate) struct TestCacheContext {
    db_path: PathBuf,
    gate_name: String,
    closure_digest: String,
    compiler_digest: &'static str,
    json_output: bool,
}

impl TestCacheContext {
    /// Prepare a hypergraph cache context when `--cached` is enabled and not bypassed.
    ///
    /// Returns `None` (fail-closed bypass) when `--cached` is absent, `--no-cache` or
    /// `--update` is passed, `PRPL_NO_CACHE=1` is set, or input files cannot be hashed.
    pub(crate) fn prepare(path: &Path, args: &[String]) -> Option<Self> {
        if !is_cache_enabled(args) || !path.exists() {
            return None;
        }
        let base_dir = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf()
        };
        let project_root = prpl_pkg::resolver::find_workspace_root(&base_dir);
        let profile = resolve_profile(args, &base_dir);
        let compiler_digest = current_exe_sha256();
        let files = collect_input_files(path, &base_dir)?;
        let closure_digest = compute_closure_digest(
            &project_root,
            &files,
            &profile,
            &collect_extra_flags(args),
            compiler_digest,
        )?;
        let gate_name = format!(
            "{GATE_PREFIX}:{}:{profile}",
            normalize_rel_path(&project_root, path)
        );
        Some(Self {
            db_path: project_root.join(CACHE_DB_REL),
            gate_name,
            closure_digest,
            compiler_digest,
            json_output: args.iter().any(|a| a == FLAG_JSON),
        })
    }

    /// Check the hypergraph store for a passing receipt; emit summary and return `Some(0)` on hit.
    pub(crate) fn try_hit(&self) -> Option<u8> {
        let store = self
            .db_path
            .is_file()
            .then(|| SqliteHyperGraph::open(&self.db_path).ok())??;
        store
            .check_gate_cached(&self.gate_name, &self.closure_digest, self.compiler_digest)
            .ok()??;
        Some(self.emit_hit())
    }

    /// Record a passing test run receipt in `<project_root>/.prpl/hypergraph.sqlite`.
    pub(crate) fn record_pass(&self, samples: u64, elapsed_ns: u64) {
        if let Some(parent) = self.db_path.parent()
            && std::fs::create_dir_all(parent).is_err()
        {
            return;
        }
        let Ok(store) = SqliteHyperGraph::open(&self.db_path) else {
            return;
        };
        let _ = store.record_gate_run(
            &self.gate_name,
            &self.closure_digest,
            self.compiler_digest,
            STATUS_OK,
            samples.max(PASS_SAMPLES_MIN),
            elapsed_ns,
        );
    }

    fn emit_hit(&self) -> u8 {
        if self.json_output {
            let report = serde_json::json!({
                "cached": true, "passed": true, "evidence": "TESTED",
                "gate": self.gate_name, "closure_digest": self.closure_digest,
                "elapsed_ms": ZERO_ELAPSED_MS,
            });
            println!("{report}");
        } else {
            println!("PASS (cached in hypergraph, {ZERO_ELAPSED_MS} ms)");
        }
        EXIT_OK
    }
}

fn is_cache_enabled(args: &[String]) -> bool {
    let requested = args.iter().any(|a| a == FLAG_CACHED);
    let bypassed = args.iter().any(|a| a == FLAG_NO_CACHE || a == FLAG_UPDATE)
        || std::env::var(prpl_constants::env::NO_CACHE).ok().as_deref()
            == Some(NO_CACHE_ENABLED_VAL);
    requested && !bypassed
}

fn resolve_profile(args: &[String], base_dir: &Path) -> String {
    let engine = if args.iter().any(|a| a == FLAG_VM) {
        ENGINE_VM
    } else {
        find_flag_value(args, FLAG_BACKEND).unwrap_or(ENGINE_DEFAULT)
    };
    let mem = find_flag_value(args, FLAG_MEM_ENGINE)
        .or_else(|| find_flag_value(args, FLAG_MEM))
        .unwrap_or(MEM_DEFAULT);
    let level = resolve_effective_level(args, base_dir);
    format!("{engine}:{mem}:L{level}")
}

fn collect_extra_flags(args: &[String]) -> Vec<String> {
    let mut flags = Vec::new();
    for key in EXTRA_VALUE_FLAGS {
        if let Some(val) = find_flag_value(args, key) {
            flags.push(format!("{key}={val}"));
        }
    }
    for toggle in EXTRA_TOGGLE_FLAGS {
        if args.iter().any(|a| a == toggle) {
            flags.push((*toggle).to_owned());
        }
    }
    flags.sort();
    flags
}

fn collect_input_files(path: &Path, base_dir: &Path) -> Option<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    let has_manifest = base_dir.join(prpl_constants::MANIFEST_FILE).is_file();
    for cfg_name in [prpl_constants::MANIFEST_FILE, prpl_constants::CLUSTER_FILE] {
        let candidate = base_dir.join(cfg_name);
        if candidate.is_file() {
            files.insert(candidate);
        }
    }
    if path.is_dir() || has_manifest {
        for entry in std::fs::read_dir(base_dir).ok()? {
            let p = entry.ok()?.path();
            if p.is_file()
                && p.extension()
                    .is_some_and(|ext| ext == prpl_constants::PRPL_FILE_EXT)
            {
                files.insert(p);
            }
        }
    }
    if path.is_file() {
        files.insert(path.to_path_buf());
    }
    Some(files)
}

fn compute_closure_digest(
    project_root: &Path,
    files: &BTreeSet<PathBuf>,
    profile: &str,
    extra_flags: &[String],
    compiler_digest: &str,
) -> Option<String> {
    let mut hasher = Sha256::new();
    for part in [
        HASH_DOMAIN_TAG,
        compiler_digest.as_bytes(),
        profile.as_bytes(),
    ] {
        hasher.update(part);
        hasher.update(b"\0");
    }
    for flag in extra_flags {
        hasher.update(flag.as_bytes());
        hasher.update(b"\0");
    }
    for file in files {
        let bytes = std::fs::read(file).ok()?;
        hasher.update(normalize_rel_path(project_root, file).as_bytes());
        hasher.update(b"\0");
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
        hasher.update(b"\0");
    }
    Some(format!("{:x}", hasher.finalize()))
}

fn normalize_rel_path(root: &Path, target: &Path) -> String {
    let rel = match (std::fs::canonicalize(root), std::fs::canonicalize(target)) {
        (Ok(r), Ok(t)) => t.strip_prefix(&r).map(Path::to_path_buf).unwrap_or(t),
        _ => target
            .strip_prefix(root)
            .map_or_else(|_| target.to_path_buf(), Path::to_path_buf),
    };
    let rendered = rel.to_string_lossy().replace('\\', "/");
    if rendered.is_empty() {
        ".".to_owned()
    } else {
        rendered
    }
}

#[cfg(test)]
#[path = "graph_cache_tests.rs"]
mod tests;
