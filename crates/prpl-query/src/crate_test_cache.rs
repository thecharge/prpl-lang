//! Hypergraph-cached per-crate unit-test runner (`unit_test:<crate>`).
//!
//! Uses each crate's transitive `crate_closure_digest` and `compiler_digest`
//! stored in the hypergraph `gate_runs` ledger so unchanged crates skip
//! redundant test runs in `0 ms` while any transitive source or dependency
//! edit invalidates the cache fail-closed.

use crate::sqlite_store::SqliteHyperGraph;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// Default hypergraph gate-name prefix for cached crate unit-test receipts.
pub const DEFAULT_UNIT_TEST_GATE_PREFIX: &str = "unit_test";
/// Default number of Cargo build jobs when executing uncached crate tests.
pub const DEFAULT_TEST_BUILD_JOBS: usize = 4;
const STATUS_OK: &str = "ok";
const STATUS_ERROR: &str = "error";
const NANOS_PER_MS: u64 = 1_000_000;

/// Typed TOML-configurable policy for hypergraph-cached crate unit testing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrateTestCacheConfig {
    /// Gate prefix recorded in the hypergraph (`<prefix>:<crate_name>`).
    pub gate_prefix: String,
    /// Maximum Cargo build jobs passed via `CARGO_BUILD_JOBS`.
    pub build_jobs: usize,
    /// Stop immediately on the first failing crate when `true`.
    pub fail_fast: bool,
    /// Use `cargo nextest run` when `true`, else `cargo test`.
    pub prefer_nextest: bool,
}

impl Default for CrateTestCacheConfig {
    fn default() -> Self {
        Self {
            gate_prefix: DEFAULT_UNIT_TEST_GATE_PREFIX.to_string(),
            build_jobs: DEFAULT_TEST_BUILD_JOBS,
            fail_fast: true,
            prefer_nextest: false,
        }
    }
}

impl CrateTestCacheConfig {
    /// Parse a `CrateTestCacheConfig` from TOML text.
    pub fn from_toml_str(raw: &str) -> io::Result<Self> {
        toml::from_str(raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))
    }

    /// Return the canonical hypergraph gate key for `crate_name`.
    #[must_use]
    pub fn gate_key(&self, crate_name: &str) -> String {
        format!("{}:{crate_name}", self.gate_prefix)
    }
}

/// Execution or cache-hit outcome for one crate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrateTestOutcome {
    /// Workspace crate package name.
    pub crate_name: String,
    /// Transitive closure SHA-256 digest of the crate and its dependencies.
    pub closure_digest: String,
    /// `true` when the hypergraph cache satisfied this crate in `0 ms`.
    pub cached: bool,
    /// `true` when the crate's tests passed (or hit a passing cache entry).
    pub passed: bool,
    /// Wall-clock duration in milliseconds (`0` on cache hit).
    pub elapsed_ms: u64,
}

/// Aggregated report across all requested crates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrateTestReport {
    /// `true` iff every requested crate passed.
    pub passed: bool,
    /// Number of crates satisfied directly from the hypergraph cache.
    pub cached_hits: usize,
    /// Number of crates executed because their closure or compiler changed.
    pub executed: usize,
    /// Per-crate outcomes in deterministic input order.
    pub crates: Vec<CrateTestOutcome>,
    /// Total wall-clock duration in milliseconds.
    pub elapsed_ms: u64,
}

/// Strategy trait for executing one uncached crate's unit tests (enables deterministic testing).
pub trait CrateTestExecutor: Send + Sync {
    /// Run unit tests for `crate_name` rooted at `root`; return `Ok(true)` on pass.
    fn run_crate_tests(
        &self,
        root: &Path,
        crate_name: &str,
        cfg: &CrateTestCacheConfig,
    ) -> io::Result<bool>;
}

/// Default production executor running `cargo test --locked -p <crate>` (or `cargo nextest`).
pub struct CargoCrateTestExecutor;

impl CrateTestExecutor for CargoCrateTestExecutor {
    fn run_crate_tests(
        &self,
        root: &Path,
        crate_name: &str,
        cfg: &CrateTestCacheConfig,
    ) -> io::Result<bool> {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(root).env(
            prpl_constants::env::CARGO_BUILD_JOBS,
            cfg.build_jobs.max(1).to_string(),
        );
        if cfg.prefer_nextest {
            cmd.args([
                "nextest",
                "run",
                "--locked",
                "-p",
                crate_name,
                "--retries",
                "0",
                "--no-tests=pass",
            ]);
        } else {
            cmd.args(["test", "--locked", "-p", crate_name]);
        }
        let status = cmd.status()?;
        Ok(status.success())
    }
}

/// Run unit tests for `crates` using the hypergraph closure cache and default Cargo executor.
pub fn run_cached_crate_tests(
    store: &SqliteHyperGraph,
    root: &Path,
    crates: &[String],
    compiler_digest: &str,
    cfg: &CrateTestCacheConfig,
) -> io::Result<CrateTestReport> {
    run_cached_crate_tests_with(
        store,
        root,
        crates,
        compiler_digest,
        cfg,
        &CargoCrateTestExecutor,
    )
}

/// Run unit tests for `crates` using a custom [`CrateTestExecutor`] strategy.
pub fn run_cached_crate_tests_with(
    store: &SqliteHyperGraph,
    root: &Path,
    crates: &[String],
    compiler_digest: &str,
    cfg: &CrateTestCacheConfig,
    executor: &dyn CrateTestExecutor,
) -> io::Result<CrateTestReport> {
    let total_start = Instant::now();
    let mut outcomes = Vec::with_capacity(crates.len());
    let mut cached_hits = 0usize;
    let mut executed = 0usize;
    let mut all_passed = true;

    for crate_name in crates {
        let outcome =
            evaluate_single_crate(store, root, crate_name, compiler_digest, cfg, executor)?;
        if outcome.cached {
            cached_hits += 1;
        } else {
            executed += 1;
        }
        let failed = !outcome.passed;
        outcomes.push(outcome);
        if failed {
            all_passed = false;
            if cfg.fail_fast {
                break;
            }
        }
    }

    let elapsed_ms =
        u64::try_from(total_start.elapsed().as_nanos()).unwrap_or(u64::MAX) / NANOS_PER_MS;
    Ok(CrateTestReport {
        passed: all_passed,
        cached_hits,
        executed,
        crates: outcomes,
        elapsed_ms,
    })
}

fn evaluate_single_crate(
    store: &SqliteHyperGraph,
    root: &Path,
    crate_name: &str,
    compiler_digest: &str,
    cfg: &CrateTestCacheConfig,
    executor: &dyn CrateTestExecutor,
) -> io::Result<CrateTestOutcome> {
    let closure = store
        .crate_closure_digest(crate_name)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let gate_key = cfg.gate_key(crate_name);
    if store
        .check_gate_cached(&gate_key, &closure, compiler_digest)
        .map_err(|e| io::Error::other(e.to_string()))?
        .is_some()
    {
        return Ok(CrateTestOutcome {
            crate_name: crate_name.to_string(),
            closure_digest: closure,
            cached: true,
            passed: true,
            elapsed_ms: 0,
        });
    }

    let start = Instant::now();
    let passed = executor.run_crate_tests(root, crate_name, cfg)?;
    let elapsed_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
    let status = if passed { STATUS_OK } else { STATUS_ERROR };
    let _ = store.record_gate_run(&gate_key, &closure, compiler_digest, status, 1, elapsed_ns);

    Ok(CrateTestOutcome {
        crate_name: crate_name.to_string(),
        closure_digest: closure,
        cached: false,
        passed,
        elapsed_ms: elapsed_ns / NANOS_PER_MS,
    })
}
