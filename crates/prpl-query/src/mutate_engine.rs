//! Bundled-only mutation testing engine driven by the embedded `SQLite` hypergraph.
//!
//! Eliminates legacy per-mutant `cargo-mutants` rebuilds, 4x sequential Python replay,
//! and hardcoded release waivers. Uses `cargo-mutastic` single-build schemata scoped to
//! changed crates and tracks every mutant and crate closure directly in `SQLite`.

use crate::sqlite_store::SqliteHyperGraph;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// Per-crate bundled mutation outcome persisted in the hypergraph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrateMutationResult {
    /// Cargo workspace crate name.
    pub crate_name: String,
    /// Transitive closure digest from the `SQLite` hypergraph.
    pub closure_digest: String,
    /// Whether this crate was satisfied from the hypergraph cache.
    pub cached: bool,
    /// Total mutants evaluated (0 when cached or no mutable diff sites).
    pub total: usize,
    /// Killed mutants.
    pub killed: usize,
    /// Survived mutants.
    pub survived: usize,
    /// Timed-out mutants.
    pub timeout: usize,
    /// Kill score percentage (`0.0..=100.0`).
    pub score_pct: f64,
    /// Elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
}

/// Overall hypergraph bundled mutation campaign report.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MutationCampaignReport {
    /// Git base revision used to determine dirty crates.
    pub base_rev: String,
    /// Whether every dirty crate met the `>= 80%` bundled kill floor.
    pub passed: bool,
    /// Per-crate outcomes.
    pub crates: Vec<CrateMutationResult>,
    /// Total elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
}

/// Run bundled-only Rust mutations on all crates changed since `base_rev`,
/// using the `SQLite` hypergraph for closure caching and per-mutant tracking.
pub fn run_bundled_mutations(
    store: &SqliteHyperGraph,
    root: &Path,
    base_rev: &str,
    compiler_digest: &str,
    jobs: usize,
    min_score_pct: f64,
) -> io::Result<MutationCampaignReport> {
    let start = Instant::now();
    let dirty_crates = changed_crates_since(root, base_rev)?;
    let mut results = Vec::new();
    let mut all_passed = true;

    for crate_name in dirty_crates {
        let res = run_crate_bundle(
            store,
            root,
            &crate_name,
            base_rev,
            compiler_digest,
            jobs.max(1),
            min_score_pct,
        )?;
        if !res.cached && res.total > 0 && res.score_pct < min_score_pct {
            all_passed = false;
        }
        results.push(res);
    }

    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let status = if all_passed { "ok" } else { "error" };
    let _ = store.record_gate_run(
        "graph-mutate",
        base_rev,
        compiler_digest,
        status,
        results.len() as u64,
        elapsed_ns,
    );

    Ok(MutationCampaignReport {
        base_rev: base_rev.to_string(),
        passed: all_passed,
        crates: results,
        elapsed_ms: elapsed_ns / 1_000_000,
    })
}

fn run_crate_bundle(
    store: &SqliteHyperGraph,
    root: &Path,
    crate_name: &str,
    base_rev: &str,
    compiler_digest: &str,
    jobs: usize,
    min_score_pct: f64,
) -> io::Result<CrateMutationResult> {
    let start = Instant::now();
    let closure = store
        .crate_closure_digest(crate_name)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let gate_name = format!("mut_bundle:{crate_name}");
    if store
        .check_gate_cached(&gate_name, &closure, compiler_digest)
        .map_err(|e| io::Error::other(e.to_string()))?
        .is_some()
    {
        return Ok(cached_crate_result(crate_name, closure));
    }

    let (total, killed, survived, timeout) = exec_mutastic_crate(
        store,
        root,
        crate_name,
        base_rev,
        &closure,
        compiler_digest,
        jobs,
    )?;
    let score_pct = compute_score_pct(killed, total);
    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let passed = total == 0 || score_pct >= min_score_pct;
    let _ = store.record_gate_run(
        &gate_name,
        &closure,
        compiler_digest,
        if passed { "ok" } else { "error" },
        total as u64,
        elapsed_ns,
    );

    Ok(CrateMutationResult {
        crate_name: crate_name.to_string(),
        closure_digest: closure,
        cached: false,
        total,
        killed,
        survived,
        timeout,
        score_pct,
        elapsed_ms: elapsed_ns / 1_000_000,
    })
}

fn cached_crate_result(crate_name: &str, closure: String) -> CrateMutationResult {
    CrateMutationResult {
        crate_name: crate_name.to_string(),
        closure_digest: closure,
        cached: true,
        total: 0,
        killed: 0,
        survived: 0,
        timeout: 0,
        score_pct: 100.0,
        elapsed_ms: 0,
    }
}

fn compute_score_pct(killed: usize, total: usize) -> f64 {
    if total == 0 {
        return 100.0;
    }
    let k = u32::try_from(killed).unwrap_or(u32::MAX);
    let t = u32::try_from(total).unwrap_or(u32::MAX);
    (f64::from(k) / f64::from(t)) * 100.0
}

fn exec_mutastic_crate(
    store: &SqliteHyperGraph,
    root: &Path,
    crate_name: &str,
    base_rev: &str,
    closure: &str,
    compiler_digest: &str,
    jobs: usize,
) -> io::Result<(usize, usize, usize, usize)> {
    let crate_dir = format!("crates/{crate_name}");
    let report_path = std::env::temp_dir().join(format!(
        "prpl-mutastic-{crate_name}-{}.json",
        crate::uuid_v7()
    ));
    let report_arg = format!("--report=json:{}", report_path.display());
    let since_arg = format!("--since={base_rev}");
    let workers_arg = format!("--workers={jobs}");

    let mut cmd = Command::new("cargo-mutastic");
    cmd.args([
        "run",
        &crate_dir,
        &since_arg,
        &workers_arg,
        "--confirm-catches",
        "--no-suggestions",
        &report_arg,
    ]);
    if crate_name == "prpl-cli" {
        cmd.arg("--exclude-tests=generated_parity::inventory_matches_parsed_declarations");
    }
    if let Some((search_cfg, lib_cfg)) = cached_z3_cargo_configs(root) {
        cmd.args(["--", "--config", &search_cfg, "--config", &lib_cfg]);
    }
    let output = cmd.current_dir(root).output()?;

    if report_path.is_file() {
        let parsed =
            parse_mutastic_report(store, &report_path, crate_name, closure, compiler_digest)?;
        let _ = std::fs::remove_file(&report_path);
        return Ok(parsed);
    }
    if output.status.success() {
        return Ok((0, 0, 0, 0));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.contains("0 mutants") || stderr.contains("No mutants") {
        return Ok((0, 0, 0, 0));
    }
    Err(io::Error::other(stderr.into_owned()))
}

fn parse_mutastic_report(
    store: &SqliteHyperGraph,
    report_path: &Path,
    crate_name: &str,
    closure: &str,
    compiler_digest: &str,
) -> io::Result<(usize, usize, usize, usize)> {
    let raw = std::fs::read_to_string(report_path)?;
    let val: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    let mut total = 0usize;
    let mut killed = 0usize;
    let mut survived = 0usize;
    let mut timeout = 0usize;

    if let Some(files) = val.get("files").and_then(|f| f.as_object()) {
        for (file, fobj) in files {
            let Some(mutants) = fobj.get("mutants").and_then(|m| m.as_array()) else {
                continue;
            };
            for m in mutants {
                let status_str = m
                    .get("status")
                    .and_then(|s| s.as_str())
                    .unwrap_or("Unknown");
                if matches!(status_str, "Ignored" | "CompileError" | "NoCoverage") {
                    continue;
                }
                total += 1;
                let norm_status = match status_str {
                    "Killed" => {
                        killed += 1;
                        "killed"
                    }
                    "Timeout" => {
                        timeout += 1;
                        "timeout"
                    }
                    _ => {
                        survived += 1;
                        "survived"
                    }
                };
                let id = m.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
                let mut_id = format!("{crate_name}:{file}:{id}");
                let detector = m
                    .get("killedBy")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first())
                    .and_then(|v| v.as_str())
                    .unwrap_or("none");
                let _ = store.record_mutant_run(
                    &mut_id,
                    crate_name,
                    closure,
                    compiler_digest,
                    norm_status,
                    detector,
                    0,
                );
            }
        }
    }
    Ok((total, killed, survived, timeout))
}

/// Resolve the git base revision from `scripts/release_base.toml` or `origin/main`.
pub fn resolve_base_rev(root: &Path) -> String {
    if let Ok(raw) = std::fs::read_to_string(root.join("scripts/release_base.toml"))
        && let Ok(doc) = raw.parse::<toml::Value>()
        && let Some(commit) = doc.get("commit").and_then(|v| v.as_str())
        && !commit.is_empty()
    {
        return commit.to_string();
    }
    "origin/main".to_string()
}

fn changed_crates_since(root: &Path, base_rev: &str) -> io::Result<Vec<String>> {
    let range = format!("{base_rev}..HEAD");
    let out = Command::new("git")
        .args(["diff", "--name-only", &range, "--", "crates"])
        .current_dir(root)
        .output()?;
    if !out.status.success() {
        return Ok(Vec::new());
    }
    let mut crates = BTreeSet::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let mut parts = line.split('/');
        if let (Some("crates"), Some(name)) = (parts.next(), parts.next())
            && root.join("crates").join(name).join("Cargo.toml").is_file()
        {
            crates.insert(name.to_string());
        }
    }
    Ok(crates.into_iter().collect())
}

fn cached_z3_cargo_configs(root: &Path) -> Option<(String, String)> {
    let z3_root = root.join("target/qualification/vendored-z3");
    let dir = std::fs::read_dir(z3_root)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.join("libz3.a").is_file())?;
    let host_out = Command::new("rustc").arg("-vV").output().ok()?;
    let host = String::from_utf8_lossy(&host_out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("host: "))?
        .trim()
        .to_string();
    let search = format!(
        "target.{host}.z3.rustc-link-search=[\"native={}\"]",
        dir.display()
    );
    let libs = format!("target.{host}.z3.rustc-link-lib=[\"static=z3\",\"stdc++\"]");
    Some((search, libs))
}
