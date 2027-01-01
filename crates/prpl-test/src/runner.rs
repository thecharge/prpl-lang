//! Test execution engine (`Task 5.6`):
//! `@unit` / `@integration` / `@e2e` tiers (`E043`, `F007`), table tests (`E042`),
//! seeded `{ ...any(), ... }` property factories, `testing.snapshot` (`--update`, `--ci`),
//! mocks / tempdir / `testing.run`, and line coverage gating (`E040`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Decorator, Item, Program, Stmt, TestDecl, TypeExpr};
use prpl_syntax::parse;
use prpl_vm::{Value, VmConfig, VmOutcome, run_program, show_value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Enforced test tier (`@unit`, `@integration`, `@e2e`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TestTier {
    /// Pure unit test (`forbid_io = true`, faults `F007` on real FS/net IO).
    Unit,
    /// Integration test (permits controlled FS/tempdir/mock IO).
    Integration,
    /// End-to-end test (permits full execution).
    E2e,
}

/// Snapshot checking behavior (`testing.snapshot`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotMode {
    /// Save missing snapshots and fail on mismatches.
    Check,
    /// Write or update snapshot files on disk.
    Update,
    /// Strict CI mode: never create missing snapshots, always fail on drift.
    Ci,
}

/// Configuration for executing a PRPL test suite.
#[derive(Debug, Clone)]
pub struct TestRunConfig {
    /// Working directory for relative test file paths.
    pub base_dir: PathBuf,
    /// Require at least one test in each tier (`E043`).
    pub require_all_tiers: bool,
    /// Minimum required line coverage percentage (`E040` if below).
    pub min_coverage_pct: Option<u8>,
    /// Collect statement identities. A package minimum always enables this.
    pub collect_coverage: bool,
    /// Deterministic PRNG seed for `{ ...any(), ... }` factories.
    pub seed: u64,
    /// Snapshot checking mode (`--update` / `--ci`).
    pub snapshot_mode: SnapshotMode,
    /// Optional tier filter (`--tier unit|integration|e2e`).
    pub tier_filter: Option<TestTier>,
    /// Select one expanded test name, after validating duplicates.
    pub name_filter: Option<String>,
    /// Wall time available to one trial, excluding compilation.
    pub timeout_ms: u64,
    /// Use the host driver for checked end-to-end child programs.
    pub test_program: Option<prpl_vm::eval::TestProgram>,
    /// Source file path (for snapshots and coverage attribution).
    pub source_file: Option<PathBuf>,
    /// Optional in-memory mutated file overrides `(basename -> source)`.
    pub mutated_files: BTreeMap<String, String>,
    /// Optional VM step limit override.
    pub max_steps: Option<u64>,
    /// Optional memory backend policy (`tree`, `slab`, `auto`, `fixed_slab`).
    pub memory_backend: Option<String>,
    /// Optional global memory budget in bytes (e.g. `fixed_slab` cap).
    pub global_mem_budget: Option<u64>,
    /// Optional in-memory virtual files (`filename -> source`) for browser WASM execution.
    pub virtual_files: BTreeMap<String, String>,
}

impl Default for TestRunConfig {
    fn default() -> Self {
        Self {
            base_dir: PathBuf::from("."),
            require_all_tiers: false,
            min_coverage_pct: None,
            collect_coverage: true,
            seed: 1,
            snapshot_mode: SnapshotMode::Check,
            tier_filter: None,
            name_filter: None,
            timeout_ms: 30_000,
            test_program: None,
            source_file: None,
            mutated_files: BTreeMap::new(),
            max_steps: None,
            memory_backend: None,
            global_mem_budget: None,
            virtual_files: BTreeMap::new(),
        }
    }
}

/// Outcome of a single executed test case (or table row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestCaseResult {
    /// Rendered display name (with `{c.field}` interpolated for table tests).
    pub name: String,
    /// Enforced test tier.
    pub tier: TestTier,
    /// True if test passed with exit code 0.
    pub passed: bool,
    /// Number of property runs executed (`100` when `any()` is used, else `1`).
    pub runs: usize,
    /// Captured stdout.
    pub stdout: String,
    /// Captured diagnostics, independent of assertion results.
    pub stderr: String,
    /// Optional failure/fault message.
    pub error: Option<String>,
    /// Optional fault code (`F001`–`F009`).
    pub fault_code: Option<String>,
    /// Source line reported by the runtime for an uncaught fault.
    pub fault_line: Option<usize>,
}

impl TestCaseResult {
    /// Render this case for both the CLI and the executable quickstart.
    pub fn status_line(&self) -> String {
        use prpl_diag::cli_message;
        let tier = match self.tier {
            TestTier::Unit => "",
            TestTier::Integration => cli_message!(integration_label),
            TestTier::E2e => cli_message!(e2e_label),
        };
        if !self.passed {
            return format!(
                cli_message!(failed_case),
                self.name,
                tier,
                self.error.as_deref().unwrap_or("")
            );
        }
        let runs = if self.runs > 1 {
            format!(cli_message!(property_runs), self.runs)
        } else {
            String::new()
        };
        format!(cli_message!(passed_case), self.name, runs, tier)
    }
}

/// Coverage summary for a test run (`E040`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageReport {
    /// Executed executable statements.
    pub covered_lines: usize,
    /// Total executable statements in tested module.
    pub total_lines: usize,
    /// Integer coverage percentage (`0..=100`), or `None` when zero executable statements exist.
    pub percent: Option<u8>,
    /// Unexecuted statement line numbers grouped by file basename.
    pub missed_by_file: BTreeMap<String, Vec<usize>>,
}

/// Aggregate result of running all tests in a PRPL file.
#[derive(Debug, Clone, Default)]
pub struct TestSuiteReport {
    /// Individual test outcomes in source order.
    pub cases: Vec<TestCaseResult>,
    /// Static/policy diagnostics (`E040`, `E042`, `E043`).
    pub diagnostics: Vec<Diagnostic>,
    /// Counts per tier (`unit`, `integration`, `e2e`).
    pub unit_count: usize,
    /// Integration test count.
    pub integration_count: usize,
    /// End-to-end test count.
    pub e2e_count: usize,
    /// Line coverage metrics.
    pub coverage: CoverageReport,
    /// Both observed verdicts if a test changed with the memory backend.
    pub drift: Vec<[TestCaseResult; 2]>,
    /// Observed executions, grouped first by engine and then memory policy.
    pub executions: BTreeMap<&'static str, BTreeMap<String, usize>>,
}

impl TestSuiteReport {
    /// Number of passing cases.
    pub fn passed_count(&self) -> usize {
        self.cases.iter().filter(|c| c.passed).count()
    }

    /// Number of failing cases.
    pub fn failed_count(&self) -> usize {
        self.cases.iter().filter(|c| !c.passed).count()
    }

    /// True if all cases passed and zero diagnostics were emitted.
    pub fn is_ok(&self) -> bool {
        self.failed_count() == 0 && self.diagnostics.is_empty() && self.drift.is_empty()
    }
}

/// Extract test tier from decorators (`@integration`, `@e2e`, default `@unit`).
pub fn test_tier(decorators: &[Decorator]) -> TestTier {
    for d in decorators {
        match d.name.as_str() {
            "e2e" => return TestTier::E2e,
            "integration" => return TestTier::Integration,
            "unit" => return TestTier::Unit,
            _ => {}
        }
    }
    TestTier::Unit
}

/// Execute all `test` declarations in `src` using `prpl-vm`.
pub fn run_test_source(file: &str, src: &str, cfg: &TestRunConfig) -> TestSuiteReport {
    let parsed = parse(src, file);
    let mut report = TestSuiteReport::default();
    if !parsed.diags.is_empty() {
        report.diagnostics.extend(parsed.diags);
        return report;
    }

    run_package_tests(file, &parsed.program, &[], cfg)
}

mod package;
mod properties;
mod tables;
pub use package::{Case, CaseExecutor, TestPlan, Trial, VmExecutor, run_package_tests};

fn split_decls_and_tests(program: &Program) -> (Vec<Item>, Vec<TestDecl>) {
    let mut decls = Vec::new();
    let mut tests = Vec::new();
    for item in &program.items {
        match item {
            Item::TestDecl(t) => tests.push(t.clone()),
            // A test imports declarations and their initializers. Running a
            // script's executable statements here would invoke the application.
            Item::Stmt(stmt) if !matches!(stmt, Stmt::Let { .. }) => {}
            Item::FnDecl(f) if f.name == "main" => {}
            Item::Export { item: inner, .. } if matches!(inner.as_ref(), Item::FnDecl(f) if f.name == "main") =>
                {}
            other => decls.push(other.clone()),
        }
    }
    (decls, tests)
}

fn build_test_vm_config(
    cfg: &TestRunConfig,
    tier: TestTier,
    tier_str: &str,
    name: &str,
    src_file: Option<&PathBuf>,
    iter: usize,
) -> VmConfig {
    // Identical log context for the two executions of a seeded trial.
    let mut env_vars = BTreeMap::new();
    let seed = cfg.seed.wrapping_add(iter as u64);
    env_vars.insert(
        prpl_constants::env::HOST_TRACEPARENT.to_owned(),
        format!("00-0000000000000001{seed:016x}-0000000000000001-01"),
    );
    if let Some(backend) = &cfg.memory_backend {
        env_vars.insert(
            prpl_constants::env::MEMORY_BACKEND.to_owned(),
            backend.clone(),
        );
    }
    VmConfig {
        base_dir: cfg.base_dir.clone(),
        forbid_io: tier == TestTier::Unit,
        test_mode: true,
        statement_coverage: cfg.tracing(),
        test_name: Some(name.to_owned()),
        test_tier: tier_str.to_owned(),
        source_file: src_file.cloned(),
        snapshot_ci: cfg.snapshot_mode == SnapshotMode::Ci,
        snapshot_update: cfg.snapshot_mode == SnapshotMode::Update,
        seed,
        mutated_files: cfg.mutated_files.clone(),
        max_steps: cfg.max_steps.unwrap_or(1_000_000),
        test_deadline: test_deadline(cfg.timeout_ms),
        test_program: cfg.test_program,
        global_mem_budget: cfg.global_mem_budget,
        env_vars,
        virtual_files: cfg.virtual_files.clone(),
        sandbox_fs: std::env::var(prpl_constants::env::VM_SANDBOX).as_deref() == Ok("1"),
        ..VmConfig::default()
    }
}

fn test_deadline(ms: u64) -> Option<(std::time::Instant, u64)> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = ms;
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    std::time::Instant::now()
        .checked_add(std::time::Duration::from_millis(ms))
        .map(|deadline| (deadline, ms))
}

impl TestRunConfig {
    /// Whether a native test needs the same statement probes as the VM.
    #[must_use]
    pub fn tracing(&self) -> bool {
        self.collect_coverage || self.min_coverage_pct.is_some()
    }
}

fn compute_statement_coverage(
    file_stmts: prpl_syntax::coverage::Inventory,
    covered_set: &BTreeSet<(String, usize)>,
) -> (usize, usize, BTreeMap<String, Vec<usize>>) {
    let mut total = 0usize;
    let mut ran = 0usize;
    let mut missed: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (fname, lines) in file_stmts {
        let mut miss_lines = BTreeSet::new();
        for (slot, ln) in lines.into_iter().enumerate() {
            total += 1;
            if covered_set.contains(&(fname.clone(), slot)) {
                ran += 1;
            } else {
                miss_lines.insert(ln);
            }
        }
        if !miss_lines.is_empty() {
            missed.insert(fname, miss_lines.into_iter().collect());
        }
    }
    (ran, total, missed)
}

use prpl_vm::snapshots::save as write_p0_snapshots;

fn enforce_tier_and_coverage(
    file: &str,
    cfg: &TestRunConfig,
    total_lines: usize,
    covered_lines: usize,
    missed_by_file: BTreeMap<String, Vec<usize>>,
    report: &mut TestSuiteReport,
) {
    if cfg.require_all_tiers
        && (report.unit_count == 0 || report.integration_count == 0 || report.e2e_count == 0)
    {
        report
            .diagnostics
            .push(prpl_diag::testing::missing_tier(file, 1));
    }
    #[allow(clippy::cast_possible_truncation)]
    let pct = (covered_lines * 100)
        .checked_div(total_lines)
        .map(|p| p.min(100) as u8);
    report.coverage = CoverageReport {
        covered_lines,
        total_lines,
        percent: pct,
        missed_by_file,
    };
    if total_lines == 0 && cfg.min_coverage_pct.is_some_and(|min| min > 0) {
        report
            .diagnostics
            .push(prpl_diag::testing::no_coverage(file));
    } else if let Some(min_pct) = cfg.min_coverage_pct
        && let Some(pct) = pct
        && pct < min_pct
    {
        report
            .diagnostics
            .push(prpl_diag::testing::coverage(file, 1, pct, min_pct));
    }
}

/// Deterministic PRNG for seeded `{ ...any(), ... }` property factories.
#[derive(Debug, Clone)]
pub struct SeededRng {
    state: u64,
}

impl SeededRng {
    /// Initialize deterministic xorshift64* generator.
    pub fn new(seed: u64) -> Self {
        Self { state: seed.max(1) }
    }

    /// Generate next deterministic `u64`.
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Sample an inclusive signed range, including the full 64-bit domain.
    pub(crate) fn integer_in(&mut self, lo: i64, hi: i64) -> i64 {
        let width = lo.abs_diff(hi).wrapping_add(1);
        let sample = self.next_u64();
        // Width zero represents all 2^64 values. Every offset already fits.
        let offset = sample.checked_rem(width).unwrap_or(sample);
        lo.wrapping_add_unsigned(offset)
    }

    /// Generate a deterministic value matching `ty` (`{ ...any(), ... }`).
    pub fn any_for_type(&mut self, ty: &TypeExpr) -> Value {
        if let Some((lo, hi)) = prpl_syntax::aliases::integer_endpoints(ty) {
            return Value::Int(self.integer_in(lo, hi));
        }
        match ty {
            TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
                Some("int") => Value::Int((self.next_u64() % 1_000).cast_signed() - 500),
                Some("float") => {
                    #[allow(clippy::cast_precision_loss)]
                    let f = ((self.next_u64() % 10_000) as f64) / 100.0;
                    Value::Float(f)
                }
                Some("bool") => Value::Bool(self.next_u64().is_multiple_of(2)),
                Some("text") => Value::Text(format!("s{}", self.next_u64() % 10_000)),
                _ => Value::Null,
            },
            TypeExpr::Record(fields) => {
                let mut map = prpl_vm::IndexMap::new();
                for f in fields {
                    map.insert(f.name.clone(), self.any_for_type(&f.ty));
                }
                Value::Record(map)
            }
            TypeExpr::Limits { base, .. } => self.any_for_type(base),
            _ => Value::Null,
        }
    }
}

/// Run a deterministic seeded property check for `runs` iterations (default 100).
pub fn run_property_factory<F>(seed: u64, runs: usize, mut prop: F) -> Result<(), (usize, u64)>
where
    F: FnMut(&mut SeededRng) -> bool,
{
    let mut rng = SeededRng::new(seed);
    for i in 0..runs {
        if !prop(&mut rng) {
            return Err((i, seed));
        }
    }
    Ok(())
}

/// Deterministic `testing.snapshot` store (`--update` / `--ci`).
pub fn check_snapshot(
    snap_dir: &Path,
    name: &str,
    actual: &str,
    mode: SnapshotMode,
) -> Result<(), String> {
    let path = snap_dir.join(format!("{name}.snap"));
    match mode {
        SnapshotMode::Update => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&path, actual).map_err(|e| e.to_string())
        }
        SnapshotMode::Check | SnapshotMode::Ci => {
            let expected = fs::read_to_string(&path).map_err(|_| {
                format!(
                    "missing snapshot '{}' (run with --update to create)",
                    path.display()
                )
            })?;
            if expected == actual {
                Ok(())
            } else {
                Err(format!(
                    prpl_diag::error_text!(snapshot_mismatch),
                    name, expected, actual
                ))
            }
        }
    }
}

/// In-memory `testing.mock` stub registry for pure/integration tests.
#[derive(Debug, Default)]
pub struct MockRegistry {
    stubs: BTreeMap<String, Value>,
}

impl MockRegistry {
    /// Register a deterministic stub return value for `symbol`.
    pub fn register(&mut self, symbol: impl Into<String>, value: Value) {
        self.stubs.insert(symbol.into(), value);
    }

    /// Look up a mocked symbol value.
    pub fn call(&self, symbol: &str) -> Option<&Value> {
        self.stubs.get(symbol)
    }

    /// Render a mocked value cleanly.
    pub fn call_show(&self, symbol: &str) -> Option<String> {
        self.stubs.get(symbol).map(show_value)
    }
}

/// `testing.run`: execute an isolated PRPL snippet inside a clean temporary directory.
pub fn testing_run(src: &str, work_dir: &Path) -> VmOutcome {
    let parsed = parse(src, "testing_run.prpl");
    let cfg = VmConfig {
        base_dir: work_dir.to_path_buf(),
        ..VmConfig::default()
    };
    run_program(&parsed.program, &cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_executable_lines_reports_none_and_null_json() {
        let rep = run_test_source(
            "empty_cov.prpl",
            "test `ok` { assert(true, `ok`) }\n",
            &TestRunConfig::default(),
        );
        assert_eq!(rep.coverage.covered_lines, 0);
        assert_eq!(rep.coverage.total_lines, 0);
        assert_eq!(rep.coverage.percent, None);
        let json = serde_json::to_value(&rep.coverage).unwrap();
        assert!(json["percent"].is_null(), "expected null, got {json}");
    }
}
