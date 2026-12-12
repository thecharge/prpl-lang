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
    /// Optional tier filter (`--tier unit|integration|e2e`).
    pub tier_filter: Option<TestTier>,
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
            seed: 1,
            snapshot_mode: SnapshotMode::Check,
            tier_filter: None,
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
    /// Optional failure/fault message.
    pub error: Option<String>,
    /// Optional fault code (`F001`–`F009`).
    pub fault_code: Option<String>,
}

/// Coverage summary for a test run (`E040`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageReport {
    /// Executed executable statements.
    pub covered_lines: usize,
    /// Total executable statements in tested module.
    pub total_lines: usize,
    /// Integer coverage percentage (`0..=100`).
    pub percent: u8,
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
    let mut covered_set: BTreeSet<(String, usize)> = BTreeSet::new();
    let mut pending_snaps: BTreeMap<String, String> = BTreeMap::new();

    for t in &tests {
        let tier = test_tier(&t.decorators);
        if let Some(wanted) = cfg.tier_filter
            && tier != wanted
        {
            continue;
        }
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
                &mut covered_set,
                &mut pending_snaps,
            );
        } else {
            let (res, cov, snaps) =
                run_single_test(file, &decls, &t.name, &t.body, tier, cfg, None);
            covered_set.extend(cov);
            if res.passed {
                pending_snaps.extend(snaps);
            }
            report.cases.push(res);
        }
    }

    if !pending_snaps.is_empty()
        && let Some(src_path) = cfg.source_file.as_deref()
    {
        write_p0_snapshots(src_path, &pending_snaps);
    }

    let (cov_count, total_count, missed_by_file) =
        compute_statement_coverage(file, &decls, cfg, &covered_set);
    enforce_tier_and_coverage(
        file,
        cfg,
        total_count,
        cov_count,
        missed_by_file,
        &mut report,
    );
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
    covered_set: &mut BTreeSet<(String, usize)>,
    pending_snaps: &mut BTreeMap<String, String>,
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

    // Render every case name first and reject duplicates (E042)
    let mut rendered_names = Vec::with_capacity(cases_val.len());
    let mut seen = BTreeSet::new();
    for (idx, row_expr) in cases_val.iter().enumerate() {
        let name = render_case_name(decls, &t.name, pat, row_expr, t.line, cfg)
            .unwrap_or_else(|| format!("{} [case {idx}]", t.name));
        if !seen.insert(name.clone()) {
            report.cases.push(TestCaseResult {
                name: format!("{} (cases)", t.name),
                tier,
                passed: false,
                runs: 1,
                stdout: String::new(),
                error: Some(format!(
                    "E042: two cases of the test \"{}\" are named \"{name}\"",
                    t.name
                )),
                fault_code: Some("E042".to_owned()),
            });
            return;
        }
        rendered_names.push(name);
    }

    for (row_name, row_expr) in rendered_names.into_iter().zip(cases_val) {
        let binding = Stmt::Let {
            decorators: Vec::new(),
            is_mut: false,
            pat: pat.clone(),
            ty: None,
            value: row_expr,
            line: t.line,
        };
        let (res, cov, snaps) =
            run_single_test(file, decls, &row_name, &t.body, tier, cfg, Some(binding));
        covered_set.extend(cov);
        if res.passed {
            pending_snaps.extend(snaps);
        }
        report.cases.push(res);
    }
}

fn render_case_name(
    decls: &[Item],
    template: &str,
    pat: &Pattern,
    row_expr: &Expr,
    line: usize,
    cfg: &TestRunConfig,
) -> Option<String> {
    if !template.contains('{') {
        return Some(template.to_owned());
    }
    let escaped = template.replace('\\', "\\\\").replace('"', "\\\"");
    let snippet = format!("print(\"{escaped}\")\n");
    let parsed = parse(&snippet, "<case_name>");
    if !parsed.diags.is_empty() {
        return None;
    }
    let mut items = decls.to_vec();
    items.push(Item::Stmt(Stmt::Let {
        decorators: Vec::new(),
        is_mut: false,
        pat: pat.clone(),
        ty: None,
        value: row_expr.clone(),
        line,
    }));
    items.extend(parsed.program.items);
    let out = run_program(
        &Program { items },
        &VmConfig {
            base_dir: cfg.base_dir.clone(),
            ..VmConfig::default()
        },
    );
    if out.exit_code == 0 {
        Some(out.stdout.trim_end_matches('\n').to_owned())
    } else {
        None
    }
}

fn eval_cases_expr(decls: &[Item], iter_expr: &Expr, cfg: &TestRunConfig) -> Vec<Expr> {
    if let Expr::List { items, .. } = iter_expr {
        return items.iter().map(|(_, e)| e.clone()).collect();
    }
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
    // General fallback: evaluate `len(<iter_expr>)` in the VM and index each row `(<iter_expr>)[i]`
    let mut items = decls.to_vec();
    items.push(Item::Stmt(Stmt::Expr {
        expr: Expr::Call {
            callee: Box::new(Expr::Ident {
                name: "print".to_owned(),
                line: 1,
            }),
            args: vec![(
                false,
                Expr::Call {
                    callee: Box::new(Expr::Ident {
                        name: "len".to_owned(),
                        line: 1,
                    }),
                    args: vec![(false, iter_expr.clone())],
                    line: 1,
                },
            )],
            line: 1,
        },
        line: 1,
    }));
    let out = run_program(
        &Program { items },
        &VmConfig {
            base_dir: cfg.base_dir.clone(),
            ..VmConfig::default()
        },
    );
    let count: usize = out.stdout.trim().parse().unwrap_or(0);
    (0..count)
        .map(|i| Expr::Index {
            value: Box::new(iter_expr.clone()),
            indices: vec![prpl_syntax::ast::IndexItem::Single(Expr::Int {
                value: i64::try_from(i).unwrap_or(0),
                unit: None,
                line: 1,
            })],
            line: 1,
        })
        .collect()
}

fn run_single_test(
    file: &str,
    decls: &[Item],
    name: &str,
    body: &Block,
    tier: TestTier,
    cfg: &TestRunConfig,
    row_binding: Option<Stmt>,
) -> (
    TestCaseResult,
    BTreeSet<(String, usize)>,
    BTreeMap<String, String>,
) {
    let mut items = decls.to_vec();
    if let Some(bind) = row_binding {
        items.push(Item::Stmt(bind));
    }
    for stmt in &body.stmts {
        items.push(Item::Stmt(stmt.clone()));
    }
    let prog = Program { items };
    let runs = if block_uses_any(body) { 100 } else { 1 };
    let tier_str = match tier {
        TestTier::Unit => "unit",
        TestTier::Integration => "integration",
        TestTier::E2e => "e2e",
    };
    let src_file = cfg
        .source_file
        .clone()
        .or_else(|| Some(PathBuf::from(file)));
    let mut all_cov = BTreeSet::new();
    let mut all_snaps = BTreeMap::new();
    let mut last_stdout = String::new();

    for iter in 0..runs {
        let vm_cfg = build_test_vm_config(cfg, tier, tier_str, name, src_file.as_ref(), iter);
        let out: VmOutcome = run_program(&prog, &vm_cfg);
        all_cov.extend(out.covered_lines);
        all_snaps.extend(out.snapshot_writes);
        last_stdout = out.stdout;
        if out.exit_code != 0 {
            let fault_code = out.fault.as_ref().map(|f| f.code.to_owned());
            let error = if let Some(f) = &out.fault {
                if f.message.starts_with("E043:") {
                    Some(f.message.clone())
                } else {
                    Some(format!("{}: {}", f.code, f.message))
                }
            } else {
                Some(
                    out.exit_message
                        .unwrap_or_else(|| format!("exit code {}", out.exit_code)),
                )
            };
            return (
                TestCaseResult {
                    name: name.to_owned(),
                    tier,
                    passed: false,
                    runs,
                    stdout: last_stdout,
                    error,
                    fault_code,
                },
                all_cov,
                BTreeMap::new(),
            );
        }
    }

    (
        TestCaseResult {
            name: name.to_owned(),
            tier,
            passed: true,
            runs,
            stdout: last_stdout,
            error: None,
            fault_code: None,
        },
        all_cov,
        all_snaps,
    )
}

fn build_test_vm_config(
    cfg: &TestRunConfig,
    tier: TestTier,
    tier_str: &str,
    name: &str,
    src_file: Option<&PathBuf>,
    iter: usize,
) -> VmConfig {
    let mut env_vars = BTreeMap::new();
    if let Some(backend) = &cfg.memory_backend {
        env_vars.insert("PRPL_MEMORY_BACKEND".to_owned(), backend.clone());
    }
    VmConfig {
        base_dir: cfg.base_dir.clone(),
        forbid_io: tier == TestTier::Unit,
        test_mode: true,
        test_name: Some(name.to_owned()),
        test_tier: tier_str.to_owned(),
        source_file: src_file.cloned(),
        snapshot_ci: cfg.snapshot_mode == SnapshotMode::Ci,
        snapshot_update: cfg.snapshot_mode == SnapshotMode::Update,
        seed: cfg.seed.wrapping_add(iter as u64),
        mutated_files: cfg.mutated_files.clone(),
        max_steps: cfg.max_steps.unwrap_or(1_000_000),
        global_mem_budget: cfg.global_mem_budget,
        env_vars,
        virtual_files: cfg.virtual_files.clone(),
        sandbox_fs: std::env::var("PRPL_VM_SANDBOX").as_deref() == Ok("1"),
        ..VmConfig::default()
    }
}

fn block_uses_any(block: &Block) -> bool {
    block.stmts.iter().any(stmt_uses_any)
}

fn stmt_uses_any(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Let { value: e, .. }
        | Stmt::Expr { expr: e, .. }
        | Stmt::Yield { value: e, .. }
        | Stmt::Defer { expr: e, .. }
        | Stmt::Return { value: Some(e), .. }
        | Stmt::Exit {
            message: Some(e), ..
        } => expr_uses_any(e),
        Stmt::Assign { target, value, .. } => expr_uses_any(target) || expr_uses_any(value),
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            expr_uses_any(cond)
                || block_uses_any(then_block)
                || match else_branch {
                    Some(prpl_syntax::ast::ElseBranch::Block(b)) => block_uses_any(b),
                    Some(prpl_syntax::ast::ElseBranch::ElseIf(inner)) => stmt_uses_any(inner),
                    None => false,
                }
        }
        _ => false,
    }
}

fn expr_uses_any(expr: &Expr) -> bool {
    match expr {
        Expr::Call { callee, args, .. } => {
            matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "any")
                || args.iter().any(|(_, a)| expr_uses_any(a))
        }
        Expr::Record { fields, .. } => fields.iter().any(|f| match f {
            prpl_syntax::ast::RecordFieldInit::Spread(e)
            | prpl_syntax::ast::RecordFieldInit::Field { value: e, .. } => expr_uses_any(e),
        }),
        Expr::List { items, .. } => items.iter().any(|(_, e)| expr_uses_any(e)),
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            expr_uses_any(left) || expr_uses_any(right)
        }
        Expr::Or { left, .. } | Expr::As { expr: left, .. } | Expr::Unary { expr: left, .. } => {
            expr_uses_any(left)
        }
        Expr::For { body, .. } => block_uses_any(body),
        _ => false,
    }
}

fn compute_statement_coverage(
    file: &str,
    decls: &[Item],
    cfg: &TestRunConfig,
    covered_set: &BTreeSet<(String, usize)>,
) -> (usize, usize, BTreeMap<String, Vec<usize>>) {
    let mut file_stmts: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let is_pkg = cfg.base_dir.join("pkg.toml").is_file();
    if is_pkg && let Ok(entries) = fs::read_dir(&cfg.base_dir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()) == Some("prpl")
                    && !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|s| s.ends_with("_test.prpl"))
            })
            .collect();
        files.sort();
        for f in files {
            if let Ok(src) = fs::read_to_string(&f) {
                let parsed = parse(&src, &f.display().to_string());
                let base = f
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_owned();
                let mut lines = Vec::new();
                for item in &parsed.program.items {
                    let inner = match item {
                        Item::Export { item, .. } => item.as_ref(),
                        other => other,
                    };
                    if let Item::FnDecl(fd) = inner {
                        collect_fn_stmt_lines(&fd.body, &mut lines);
                    }
                }
                if !lines.is_empty() {
                    file_stmts.insert(base, lines);
                }
            }
        }
    }
    if file_stmts.is_empty() {
        let base = Path::new(file)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(file)
            .to_owned();
        let mut lines = Vec::new();
        for item in decls {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            if let Item::FnDecl(fd) = inner {
                collect_fn_stmt_lines(&fd.body, &mut lines);
            }
        }
        if !lines.is_empty() {
            file_stmts.insert(base, lines);
        }
    }

    let mut total = 0usize;
    let mut ran = 0usize;
    let mut missed: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (fname, lines) in file_stmts {
        let mut miss_lines = BTreeSet::new();
        for ln in lines {
            total += 1;
            if covered_set.contains(&(fname.clone(), ln)) {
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

fn collect_fn_stmt_lines(block: &Block, out: &mut Vec<usize>) {
    for s in &block.stmts {
        let ln = match s {
            Stmt::Let { line, .. }
            | Stmt::Assign { line, .. }
            | Stmt::If { line, .. }
            | Stmt::Return { line, .. }
            | Stmt::Yield { line, .. }
            | Stmt::Skip { line }
            | Stmt::Stop { line }
            | Stmt::Defer { line, .. }
            | Stmt::Exit { line, .. }
            | Stmt::Expr { line, .. } => *line,
        };
        out.push(ln);
        match s {
            Stmt::If {
                then_block,
                else_branch,
                ..
            } => {
                collect_fn_stmt_lines(then_block, out);
                if let Some(prpl_syntax::ast::ElseBranch::Block(b)) = else_branch {
                    collect_fn_stmt_lines(b, out);
                } else if let Some(prpl_syntax::ast::ElseBranch::ElseIf(inner)) = else_branch {
                    let tmp = Block {
                        stmts: vec![(**inner).clone()],
                        line: block.line,
                        end_line: block.end_line,
                    };
                    collect_fn_stmt_lines(&tmp, out);
                }
            }
            Stmt::Expr {
                expr: Expr::For { body, .. },
                ..
            }
            | Stmt::Let {
                value: Expr::For { body, .. },
                ..
            } => collect_fn_stmt_lines(body, out),
            _ => {}
        }
    }
}

fn write_p0_snapshots(src_path: &Path, writes: &BTreeMap<String, String>) {
    let dir = src_path.parent().unwrap_or_else(|| Path::new("."));
    let base = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("test.prpl");
    let snap_dir = dir.join("__snapshots__");
    let snap_file = snap_dir.join(format!("{base}.snap"));
    let mut entries = BTreeMap::new();
    if let Ok(raw) = fs::read_to_string(&snap_file) {
        let mut key: Option<String> = None;
        let mut lines: Vec<String> = Vec::new();
        for l in raw.lines() {
            if let Some(rest) = l.strip_prefix("== ") {
                if let Some(k) = key.take() {
                    entries.insert(k, lines.join("\n"));
                    lines.clear();
                }
                key = Some(rest.to_owned());
            } else if let Some(rest) = l.strip_prefix("| ") {
                lines.push(rest.to_owned());
            } else if l == "|" {
                lines.push(String::new());
            }
        }
        if let Some(k) = key {
            entries.insert(k, lines.join("\n"));
        }
    }
    for (k, v) in writes {
        entries.insert(k.clone(), v.clone());
    }
    let mut out = vec![
        format!("# PRPL snapshots for {base}. `prpl test --update` rewrites this file."),
        String::new(),
    ];
    for (k, v) in entries {
        out.push(format!("== {k}"));
        for ln in v.split('\n') {
            if ln.is_empty() {
                out.push("|".to_owned());
            } else {
                out.push(format!("| {ln}"));
            }
        }
        out.push(String::new());
    }
    let _ = fs::create_dir_all(&snap_dir);
    let _ = fs::write(&snap_file, out.join("\n"));
}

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
        missed_by_file,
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
