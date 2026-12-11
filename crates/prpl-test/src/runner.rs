//! Test execution engine (`Task 5.6`):
//! `@unit` / `@integration` / `@e2e` tiers (`E043`, `F007`), table tests (`E042`),
//! seeded `{ ...any(), ... }` property factories, `testing.snapshot` (`--update`, `--ci`),
//! mocks / tempdir / `testing.run`, and line coverage gating (`E040`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Block, Decorator, Expr, Item, Pattern, Program, Stmt, TestDecl, TypeExpr};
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
    /// Fail on mismatch or missing snapshot.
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
    /// Deterministic PRNG seed for `{ ...any(), ... }` factories.
    pub seed: u64,
    /// Snapshot checking mode (`--update` / `--ci`).
    pub snapshot_mode: SnapshotMode,
}

impl Default for TestRunConfig {
    fn default() -> Self {
        Self {
            base_dir: PathBuf::from("."),
            require_all_tiers: false,
            min_coverage_pct: None,
            seed: 1,
            snapshot_mode: SnapshotMode::Check,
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
    /// Captured stdout.
    pub stdout: String,
    /// Optional failure/fault message.
    pub error: Option<String>,
    /// Optional fault code (`F001`–`F009`).
    pub fault_code: Option<String>,
}

/// Coverage summary for a test run (`E040`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageReport {
    /// Executed executable lines.
    pub covered_lines: usize,
    /// Total executable lines in tested module.
    pub total_lines: usize,
    /// Integer coverage percentage (`0..=100`).
    pub percent: u8,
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
        self.failed_count() == 0 && self.diagnostics.is_empty()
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

    let (decls, tests) = split_decls_and_tests(&parsed.program);
    let mut covered_lines = BTreeSet::new();
    let total_lines = count_executable_lines(&decls, &tests);

    for t in &tests {
        let tier = test_tier(&t.decorators);
        match tier {
            TestTier::Unit => report.unit_count += 1,
            TestTier::Integration => report.integration_count += 1,
            TestTier::E2e => report.e2e_count += 1,
        }
        if let Some((pat, iter_expr)) = &t.for_each {
            run_table_test(
                file,
                &decls,
                t,
                pat,
                iter_expr,
                tier,
                cfg,
                &mut report,
                &mut covered_lines,
            );
        } else {
            let res = run_single_test(&decls, &t.name, &t.body, tier, cfg, None);
            if res.passed {
                collect_block_lines(&t.body, &mut covered_lines);
            }
            report.cases.push(res);
        }
    }

    enforce_tier_and_coverage(file, cfg, total_lines, covered_lines.len(), &mut report);
    report
}

fn split_decls_and_tests(program: &Program) -> (Vec<Item>, Vec<TestDecl>) {
    let mut decls = Vec::new();
    let mut tests = Vec::new();
    for item in &program.items {
        match item {
            Item::TestDecl(t) => tests.push(t.clone()),
            other => decls.push(other.clone()),
        }
    }
    (decls, tests)
}

#[allow(clippy::too_many_arguments)]
fn run_table_test(
    file: &str,
    decls: &[Item],
    t: &TestDecl,
    pat: &Pattern,
    iter_expr: &Expr,
    tier: TestTier,
    cfg: &TestRunConfig,
    report: &mut TestSuiteReport,
    covered_lines: &mut BTreeSet<usize>,
) {
    let cases_val = eval_cases_expr(decls, iter_expr, cfg);
    if cases_val.is_empty() {
        report.diagnostics.push(Diagnostic::error(
            "E042",
            file,
            t.line,
            format!("table test '{}' has no cases", t.name),
            "A table test must have at least one case.",
            "Add one or more entries to the case list.",
        ));
        return;
    }
    for (idx, row_expr) in cases_val.into_iter().enumerate() {
        let row_name = format!("{} [case {idx}]", t.name);
        let binding = Stmt::Let {
            decorators: Vec::new(),
            is_mut: false,
            pat: pat.clone(),
            ty: None,
            value: row_expr,
            line: t.line,
        };
        let res = run_single_test(decls, &row_name, &t.body, tier, cfg, Some(binding));
        if res.passed {
            collect_block_lines(&t.body, covered_lines);
        }
        report.cases.push(res);
    }
}

fn eval_cases_expr(decls: &[Item], iter_expr: &Expr, cfg: &TestRunConfig) -> Vec<Expr> {
    if let Expr::List { items, .. } = iter_expr {
        return items.iter().map(|(_, e)| e.clone()).collect();
    }
    // Evaluate named case list in VM if it references a top-level `let cases = [...]`.
    if let Expr::Ident { name, .. } = iter_expr {
        for item in decls {
            if let Item::Stmt(Stmt::Let {
                pat: Pattern::Ident(bound),
                value: Expr::List { items, .. },
                ..
            }) = item
                && bound == name
            {
                return items.iter().map(|(_, e)| e.clone()).collect();
            }
        }
    }
    let _ = cfg;
    Vec::new()
}

fn run_single_test(
    decls: &[Item],
    name: &str,
    body: &Block,
    tier: TestTier,
    cfg: &TestRunConfig,
    row_binding: Option<Stmt>,
) -> TestCaseResult {
    let mut items = decls.to_vec();
    if let Some(bind) = row_binding {
        items.push(Item::Stmt(bind));
    }
    for stmt in &body.stmts {
        items.push(Item::Stmt(stmt.clone()));
    }
    let prog = Program { items };
    let vm_cfg = VmConfig {
        base_dir: cfg.base_dir.clone(),
        forbid_io: tier == TestTier::Unit,
        ..VmConfig::default()
    };
    let out: VmOutcome = run_program(&prog, &vm_cfg);
    let fault_code = out.fault.as_ref().map(|f| f.code.to_owned());
    let error = if out.exit_code == 0 {
        None
    } else if let Some(f) = &out.fault {
        Some(format!("{}: {}", f.code, f.message))
    } else {
        Some(
            out.exit_message
                .unwrap_or_else(|| format!("exit code {}", out.exit_code)),
        )
    };
    TestCaseResult {
        name: name.to_owned(),
        tier,
        passed: out.exit_code == 0,
        stdout: out.stdout,
        error,
        fault_code,
    }
}

fn enforce_tier_and_coverage(
    file: &str,
    cfg: &TestRunConfig,
    total_lines: usize,
    covered_lines: usize,
    report: &mut TestSuiteReport,
) {
    if cfg.require_all_tiers
        && (report.unit_count == 0 || report.integration_count == 0 || report.e2e_count == 0)
    {
        report.diagnostics.push(Diagnostic::error(
            "E043",
            file,
            1,
            "missing required test tier coverage",
            "All three tiers (@unit, @integration, @e2e) must be non-empty.",
            "Add at least one test in each missing tier.",
        ));
    }
    #[allow(clippy::cast_possible_truncation)]
    let pct = (covered_lines * 100)
        .checked_div(total_lines)
        .map_or(100u8, |p| p.min(100) as u8);
    report.coverage = CoverageReport {
        covered_lines,
        total_lines,
        percent: pct,
    };
    if let Some(min_pct) = cfg.min_coverage_pct
        && pct < min_pct
    {
        report.diagnostics.push(Diagnostic::error(
            "E040",
            file,
            1,
            format!("test coverage {pct}% is below minimum {min_pct}%"),
            "Coverage fell under the configured project gate.",
            "Add tests covering the unexecuted branches.",
        ));
    }
}

fn count_executable_lines(decls: &[Item], tests: &[TestDecl]) -> usize {
    let mut lines = BTreeSet::new();
    for item in decls {
        if let Item::FnDecl(fd) = item {
            collect_block_lines(&fd.body, &mut lines);
        }
    }
    for t in tests {
        collect_block_lines(&t.body, &mut lines);
    }
    lines.len()
}

fn collect_block_lines(block: &Block, out: &mut BTreeSet<usize>) {
    for s in &block.stmts {
        match s {
            Stmt::Let { line, .. }
            | Stmt::Assign { line, .. }
            | Stmt::Return { line, .. }
            | Stmt::Yield { line, .. }
            | Stmt::Exit { line, .. }
            | Stmt::Skip { line }
            | Stmt::Stop { line }
            | Stmt::Expr { line, .. }
            | Stmt::Defer { line, .. } => {
                out.insert(*line);
            }
            Stmt::If {
                line, then_block, ..
            } => {
                out.insert(*line);
                collect_block_lines(then_block, out);
            }
        }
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

    /// Generate a deterministic value matching `ty` (`{ ...any(), ... }`).
    pub fn any_for_type(&mut self, ty: &TypeExpr) -> Value {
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
                let mut map = BTreeMap::new();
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
                    "snapshot mismatch for '{name}':\n  expected: {expected:?}\n  actual:   {actual:?}"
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
