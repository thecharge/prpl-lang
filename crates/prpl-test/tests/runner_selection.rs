//! Check the adapter boundary using the real interpreter for each selected trial.

use prpl_constants::{
    env::MEMORY_BACKEND,
    memory::{SLAB, TREE},
};
use prpl_test::runner::{
    Case, CaseExecutor, TestPlan, TestRunConfig, TestSuiteReport, TestTier, Trial, VmExecutor,
};
use prpl_vm::VmConfig;

#[derive(Default)]
struct ObservedVm {
    events: Vec<String>,
}

impl CaseExecutor for ObservedVm {
    fn prepare(&mut self, cases: &[&Case], _: &TestRunConfig) {
        let names = cases
            .iter()
            .map(|case| case.test.name.as_str())
            .collect::<Vec<_>>();
        self.events.push(format!("prepare {}", names.join(",")));
    }

    fn execute(&mut self, case: &Case, cfg: &VmConfig, iteration: usize) -> Trial {
        let backend = &cfg.env_vars[MEMORY_BACKEND];
        self.events
            .push(format!("{} {backend} {iteration}", case.test.name));
        VmExecutor.execute(case, cfg, iteration)
    }
}

fn run(name: Option<&str>, both: bool) -> (TestSuiteReport, Vec<String>) {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-test/runner_selection_run.prpl"
    ));
    let parsed = prpl_syntax::parse(source, "selection.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let cfg = TestRunConfig {
        collect_coverage: false,
        tier_filter: Some(TestTier::Unit),
        name_filter: name.map(str::to_owned),
        memory_backend: Some(SLAB.to_owned()),
        ..TestRunConfig::default()
    };
    let mut plan = TestPlan::default();
    plan.add("selection.prpl", &parsed.program, &cfg, None);
    let mut vm = ObservedVm::default();
    let report = plan.run("selection.prpl", &cfg, &mut vm, both);
    assert!(report.is_ok(), "{report:?}");
    assert_eq!(report.integration_count, 0);
    (report, vm.events)
}

#[test]
fn paired_backends_prepare_only_selected_cases_once_in_source_order() {
    let (report, events) = run(None, true);
    assert_eq!(
        events,
        [
            "prepare zeta,alpha",
            "zeta tree 0",
            "zeta slab 0",
            "alpha tree 0",
            "alpha slab 0"
        ]
    );
    assert_eq!(report.unit_count, 2);
    assert_eq!(report.executions["vm"][TREE], 2);
    assert_eq!(report.executions["vm"][SLAB], 2);
    let output: Vec<_> = report
        .cases
        .iter()
        .map(|case| (case.name.as_str(), case.stdout.trim()))
        .collect();
    assert_eq!(output, [("zeta", "7"), ("alpha", "9")]);
}

#[test]
fn single_backend_applies_both_filters_without_batch_preparation() {
    let (miss, events) = run(Some("external"), false);
    assert!(events.is_empty());
    assert!(miss.cases.is_empty());
    let (report, events) = run(Some("alpha"), false);
    assert_eq!(events, ["alpha slab 0"]);
    assert_eq!(report.executions["vm"].len(), 1);
    assert_eq!(report.executions["vm"][SLAB], 1);
    assert_eq!(report.cases.len(), 1);
    assert_eq!(report.cases[0].name, "alpha");
    assert_eq!(report.cases[0].stdout.trim(), "9");
}
