//! Build the case inventory once. The VM and native adapters only run a trial.
use super::properties::Inputs;
use super::{
    TestCaseResult, TestRunConfig, TestSuiteReport, TestTier, build_test_vm_config,
    compute_statement_coverage, enforce_tier_and_coverage, split_decls_and_tests, test_tier,
    write_p0_snapshots,
};
use prpl_diag::testing;
use prpl_syntax::ast::{Item, Program, Stmt, TestDecl};
use prpl_vm::{VmConfig, run_program};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

/// One test after expansion. A table row is already bound in the body.
pub struct Case {
    /// Checked declarations shared by all cases from this source.
    pub declarations: Arc<Vec<Item>>,
    /// The test has its final display name and no iterator.
    pub test: TestDecl,
    /// Where this test was written, including its snapshot owner.
    pub file: PathBuf,
    /// Number of deterministic trials in a successful test.
    pub runs: usize,
    /// The host already linked this program and performed its checks.
    pub linked: bool,
    inputs: Inputs,
    indexed: Option<TestDecl>,
    traced: Option<Arc<Vec<Item>>>,
}

impl Case {
    /// Checked declarations with any requested statement probes.
    #[must_use]
    pub fn executable(&self) -> &[Item] {
        self.traced.as_deref().unwrap_or(&self.declarations)
    }

    /// Lower the indexed generator calls only after checking the original source.
    #[must_use]
    pub fn prepared(&self) -> &TestDecl {
        self.indexed.as_ref().unwrap_or(&self.test)
    }
}

/// Observable effects of one trial. Failed output participates in comparison too.
#[derive(Default, PartialEq, Eq)]
pub struct Trial {
    /// Output consumed by the test report.
    pub stdout: String,
    /// Diagnostics received by the runner.
    pub stderr: String,
    /// Failed assertion, fault, or adapter failure.
    pub error: Option<String>,
    /// Structured fault identifier when available.
    pub fault_code: Option<String>,
    /// Source line reported by the runtime for an uncaught fault.
    pub fault_line: Option<usize>,
    /// Source locations reached by this trial.
    pub covered: BTreeSet<(String, usize)>,
    /// Snapshot writes are deferred until the backends agree.
    pub snapshots: BTreeMap<String, String>,
    /// Actual engine and memory policy reported by a trial that started.
    pub execution: Option<(&'static str, String)>,
}

impl Trial {
    /// A failed trial with no program output.
    #[must_use]
    pub fn failed(message: String) -> Self {
        Self {
            error: Some(message),
            ..Self::default()
        }
    }

    fn result(self, case: &Case, runs: usize) -> TestCaseResult {
        TestCaseResult {
            name: case.test.name.clone(),
            tier: test_tier(&case.test.decorators),
            passed: self.error.is_none(),
            runs,
            stdout: self.stdout,
            stderr: self.stderr,
            error: self.error,
            fault_code: self.fault_code,
            fault_line: self.fault_line,
        }
    }
}

/// A host can provide an executor without reimplementing suite policy.
pub trait CaseExecutor {
    /// Prepare exactly the selected cases before executing their isolated trials.
    fn prepare(&mut self, _cases: &[&Case], _cfg: &TestRunConfig) {}

    /// Execute exactly one trial using the selected memory backend.
    fn execute(&mut self, case: &Case, cfg: &VmConfig, iteration: usize) -> Trial;
}

/// Execute the same prepared cases on the interpreter.
pub struct VmExecutor;

// A trial has two limits. Scheduling decides which one stops it first.
fn vm_failure(cfg: &VmConfig, code: &str, message: &str) -> String {
    if let Some((_, ms)) = cfg.test_deadline
        && code == prpl_diag::code::F006
        && (message == prpl_diag::runtime::STEP_LIMIT || message == testing::timeout(ms))
    {
        return testing::fault(code, &testing::vm_budget(ms, cfg.max_steps));
    }
    testing::fault(code, message)
}

impl CaseExecutor for VmExecutor {
    fn execute(&mut self, case: &Case, cfg: &VmConfig, _: usize) -> Trial {
        let mut items = case.executable().to_vec();
        items.extend(case.prepared().body.stmts.iter().cloned().map(Item::Stmt));
        let program = Program { items };
        let out = if case.linked {
            prpl_vm::eval::run_bundle(program, cfg)
        } else {
            run_program(&program, cfg)
        };
        let error = if let Some(f) = &out.fault {
            Some(vm_failure(cfg, f.code, &f.message))
        } else if out.exit_code != 0 {
            Some(
                out.exit_message
                    .unwrap_or_else(|| format!("exit code {}", out.exit_code)),
            )
        } else {
            None
        };
        Trial {
            execution: Some(("vm", out.memory_backend)),
            stdout: out.stdout,
            stderr: out.stderr,
            error,
            fault_line: out.fault.as_ref().map(|f| f.line),
            fault_code: out.fault.map(|f| f.code.to_owned()),
            covered: out.covered_lines,
            snapshots: out.snapshot_writes,
        }
    }
}

/// One package and its ordered cases before any test body runs.
#[derive(Default)]
pub struct TestPlan {
    cases: Vec<Case>,
    report: TestSuiteReport,
    names: BTreeMap<String, String>,
    inventory: prpl_syntax::coverage::Inventory,
    /// Files containing no test declarations, independent of filters.
    pub empty: Vec<PathBuf>,
}

impl TestPlan {
    /// Discover a source. Linked inputs already include their sibling declarations.
    pub fn add(
        &mut self,
        file: &str,
        program: &Program,
        cfg: &TestRunConfig,
        origins: Option<&prpl_syntax::origins::Origins>,
    ) {
        let start = self.cases.len();
        self.collect(file, program, cfg, origins);
        if cfg.tracing() {
            let sources = prpl_syntax::origins::Sources {
                entry: file,
                origins,
            };
            let mut copy = program.clone();
            self.inventory
                .extend(prpl_syntax::coverage::instrument(&mut copy, sources));
            let (decls, _) = split_decls_and_tests(&copy);
            let traced = Arc::new(decls);
            for case in &mut self.cases[start..] {
                case.traced = Some(Arc::clone(&traced));
            }
        }
    }

    fn collect(
        &mut self,
        file: &str,
        program: &Program,
        cfg: &TestRunConfig,
        origins: Option<&prpl_syntax::origins::Origins>,
    ) {
        let linked = origins.is_some();
        let (decls, _) = split_decls_and_tests(program);
        let sources = prpl_syntax::origins::Sources {
            entry: file,
            origins,
        };
        let tests: Vec<(TestDecl, &str)> = sources
            .items(program)
            .filter_map(|(item, owner)| match item {
                Item::TestDecl(test) => Some((test.clone(), owner)),
                _ => None,
            })
            .collect();
        if tests.is_empty() {
            self.empty.push(PathBuf::from(file));
        }
        let decls = Arc::new(decls);
        for (test, owner) in tests {
            let Some((pat, iter)) = &test.for_each else {
                self.insert(owner, &decls, test, linked);
                continue;
            };
            let rows = match super::tables::expand(&decls, &test, pat, iter, cfg, linked) {
                Ok(rows) => rows,
                Err(reason) => {
                    self.report
                        .diagnostics
                        .push(testing::table_error(owner, test.line, &test.name, &reason));
                    continue;
                }
            };
            if rows.is_empty() {
                self.report
                    .diagnostics
                    .push(testing::empty_table(owner, test.line, &test.name));
                continue;
            }
            let mut row_names = BTreeMap::new();
            for (index, (name, row)) in rows.into_iter().enumerate() {
                if let Some(first) = row_names.insert(name.clone(), index + 1) {
                    self.duplicate_row(owner, &test, &name, first, index + 1);
                    break;
                }
                let mut expanded = test.clone();
                expanded.name = name;
                expanded.for_each = None;
                expanded.body.stmts.insert(
                    0,
                    Stmt::Let {
                        decorators: Vec::new(),
                        is_mut: false,
                        pat: pat.clone(),
                        ty: None,
                        value: row,
                        line: test.line,
                    },
                );
                self.insert(owner, &decls, expanded, linked);
            }
        }
    }

    fn insert(&mut self, file: &str, decls: &Arc<Vec<Item>>, test: TestDecl, linked: bool) {
        let location = format!("{file}:{}", test.line);
        if let Some(first) = self.names.get(&test.name) {
            self.report
                .diagnostics
                .push(testing::duplicate(file, test.line, &test.name, first));
            return;
        }
        self.names.insert(test.name.clone(), location);
        let (inputs, indexed) = Inputs::prepare(&test);
        let runs = if indexed.is_some() { 100 } else { 1 };
        self.cases.push(Case {
            declarations: Arc::clone(decls),
            test,
            file: PathBuf::from(file),
            runs,
            linked,
            inputs,
            indexed,
            traced: None,
        });
    }

    fn duplicate_row(
        &mut self,
        file: &str,
        test: &TestDecl,
        name: &str,
        first: usize,
        second: usize,
    ) {
        self.report.cases.push(TestCaseResult {
            name: format!("{} (cases)", test.name),
            tier: test_tier(&test.decorators),
            passed: false,
            runs: 0,
            stdout: String::new(),
            stderr: String::new(),
            error: Some(testing::duplicate_case(
                &test.name, name, file, test.line, first, second,
            )),
            fault_code: Some(prpl_diag::code::E042.to_owned()),
            fault_line: Some(test.line),
        });
    }

    fn include_package(&mut self, cfg: &TestRunConfig) -> Result<(), Vec<prpl_diag::Diagnostic>> {
        if cfg.tracing() {
            for mut source in crate::sources::package(&cfg.base_dir)? {
                if !self.inventory.contains_key(&source.name) {
                    let origins = prpl_syntax::origins::Sources::single(&source.name);
                    self.inventory.extend(prpl_syntax::coverage::instrument(
                        &mut source.program,
                        origins,
                    ));
                }
            }
        }
        Ok(())
    }

    /// Apply filters, run the requested backends, then publish the common result.
    pub fn run(
        mut self,
        file: &str,
        cfg: &TestRunConfig,
        executor: &mut dyn CaseExecutor,
        both: bool,
    ) -> TestSuiteReport {
        if !self.report.is_ok() {
            return self.report;
        }
        if let Err(errors) = self.include_package(cfg) {
            self.report.diagnostics.extend(errors);
            return self.report;
        }
        let mut hits = BTreeSet::new();
        let mut pending = BTreeMap::<PathBuf, BTreeMap<String, String>>::new();
        let selected_cases: Vec<_> = self
            .cases
            .iter()
            .filter(|case| selected(case, cfg, test_tier(&case.test.decorators)))
            .collect();
        if both {
            executor.prepare(&selected_cases, cfg);
        }
        for case in selected_cases {
            let tier = test_tier(&case.test.decorators);
            Self::record_tier(&mut self.report, tier);
            let mut observed = Trial::default();
            let mut runs = 0;
            for iteration in 0..case.runs {
                runs += 1;
                let mut trial =
                    match execute(case, cfg, executor, iteration, both, &mut self.report) {
                        Ok(trial) => trial,
                        Err(pair) => {
                            self.report
                                .drift
                                .push(pair.map(|trial| trial.result(case, runs)));
                            break;
                        }
                    };
                hits.append(&mut trial.covered);
                observed.stdout.push_str(&trial.stdout);
                observed.stderr.push_str(&trial.stderr);
                observed.snapshots.append(&mut trial.snapshots);
                if trial.error.is_some() {
                    observed.error = trial.error;
                    observed.fault_code = trial.fault_code;
                    observed.fault_line = trial.fault_line;
                    break;
                }
            }
            if !self.report.drift.is_empty() {
                return self.report;
            }
            if observed.error.is_none()
                && !observed.snapshots.is_empty()
                && cfg.source_file.is_some()
            {
                pending
                    .entry(case.file.clone())
                    .or_default()
                    .append(&mut observed.snapshots);
            }
            self.report.cases.push(observed.result(case, runs));
        }
        let (covered, total, missed) = compute_statement_coverage(self.inventory, &hits);
        enforce_tier_and_coverage(file, cfg, total, covered, missed, &mut self.report);
        if self.report.is_ok() {
            for (file, writes) in pending {
                if let Err(error) = write_p0_snapshots(&file, &writes) {
                    self.report
                        .diagnostics
                        .push(testing::save_snapshot(&file.display().to_string(), &error));
                }
            }
        }
        self.report
    }

    fn record_tier(report: &mut TestSuiteReport, tier: TestTier) {
        match tier {
            TestTier::Unit => report.unit_count += 1,
            TestTier::Integration => report.integration_count += 1,
            TestTier::E2e => report.e2e_count += 1,
        }
    }
}

fn selected(case: &Case, cfg: &TestRunConfig, tier: TestTier) -> bool {
    cfg.tier_filter.is_none_or(|wanted| wanted == tier)
        && cfg
            .name_filter
            .as_ref()
            .is_none_or(|wanted| *wanted == case.test.name)
}

fn execute(
    case: &Case,
    cfg: &TestRunConfig,
    executor: &mut dyn CaseExecutor,
    iteration: usize,
    both: bool,
    report: &mut TestSuiteReport,
) -> Result<Trial, Box<[Trial; 2]>> {
    let tier = test_tier(&case.test.decorators);
    let kind = match tier {
        TestTier::Unit => "unit",
        TestTier::Integration => "integration",
        TestTier::E2e => "e2e",
    };
    let mut run = build_test_vm_config(
        cfg,
        tier,
        kind,
        &case.test.name,
        Some(&case.file),
        iteration,
    );
    if let Err(message) = case.inputs.draw(&case.declarations, &mut run) {
        return Ok(Trial::failed(message));
    }
    let mut trial = |run: &VmConfig| {
        let mut output = executor.execute(case, run, iteration);
        if let Some((engine, backend)) = output.execution.take() {
            if let Some(wanted) = run.env_vars.get(prpl_constants::env::MEMORY_BACKEND)
                && wanted != &backend
            {
                output.error = Some(testing::wrong_backend(wanted, &backend));
            }
            *report
                .executions
                .entry(engine)
                .or_default()
                .entry(backend)
                .or_default() += 1;
        }
        case.inputs.explain(run, &mut output.error);
        output
    };
    if !both {
        return Ok(trial(&run));
    }
    let [tree, slab] = prpl_constants::memory::TEST_BACKENDS.map(|backend| {
        run.test_deadline = super::test_deadline(cfg.timeout_ms);
        run.env_vars.insert(
            prpl_constants::env::MEMORY_BACKEND.to_owned(),
            backend.to_owned(),
        );
        trial(&run)
    });
    if tree != slab {
        return Err(Box::new([tree, slab]));
    }
    Ok(tree)
}

/// Run package tests with their original file paths and a single coverage policy.
pub fn run_package_tests(
    file: &str,
    program: &Program,
    siblings: &[(PathBuf, Program)],
    cfg: &TestRunConfig,
) -> TestSuiteReport {
    let mut plan = TestPlan::default();
    for (path, sibling) in siblings {
        plan.add(&path.to_string_lossy(), sibling, cfg, None);
    }
    plan.add(file, program, cfg, None);
    plan.run(file, cfg, &mut VmExecutor, false)
}

#[test]
fn only_matching_vm_limits_share_a_trial_failure() {
    use prpl_diag::{
        code::{F004, F006},
        runtime::STEP_LIMIT,
    };
    let mut cfg = VmConfig {
        test_deadline: Some((std::time::Instant::now(), 17)),
        max_steps: 430,
        ..VmConfig::default()
    };
    for message in [STEP_LIMIT, &testing::timeout(17)] {
        assert_eq!(
            vm_failure(&cfg, F006, message),
            "F006: test exceeded its 17 ms or 430 step limit"
        );
        assert_eq!(vm_failure(&cfg, F004, message), format!("F004: {message}"));
    }
    for message in ["limit unrelated to testing", &testing::timeout(19)] {
        assert_eq!(vm_failure(&cfg, F006, message), format!("F006: {message}"));
    }
    cfg.test_deadline = None;
    assert_eq!(
        vm_failure(&cfg, F006, STEP_LIMIT),
        format!("F006: {STEP_LIMIT}")
    );
}
