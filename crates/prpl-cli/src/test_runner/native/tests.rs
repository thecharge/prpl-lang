//! Verify actual trial execution and error isolation at the compiler boundary.
use super::*;
use prpl_constants::memory::{TEST_BACKENDS, TREE};
use prpl_test::runner::{TestPlan, TestSuiteReport};
use prpl_test_support::TempWorkspace;

fn run(src: &str, executor: &mut dyn CaseExecutor) -> TestSuiteReport {
    let dir = TempWorkspace::new("native-cases");
    let cfg = TestRunConfig {
        base_dir: dir.path().to_owned(),
        collect_coverage: false,
        ..TestRunConfig::default()
    };
    let parsed = prpl_syntax::parse(src, "suite.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut plan = TestPlan::default();
    plan.add("suite.prpl", &parsed.program, &cfg, None);
    plan.run("suite.prpl", &cfg, executor, true)
}

#[test]
fn shared_trials_are_selected_and_a_new_suite_discards_previous_results() {
    let mut executor = Executor::default();
    let report = run(
        "test `first` { print(11) }\ntest `second` { print(22) }\n",
        &mut executor,
    );
    assert!(report.is_ok(), "{report:?}");
    assert_eq!(report.cases.len(), 2);
    assert_eq!(report.cases[0].stdout.trim(), "11");
    assert_eq!(report.cases[1].stdout.trim(), "22");
    assert_eq!(executor.binaries.len(), TEST_BACKENDS.len());
    for (slot, engine) in TEST_BACKENDS.into_iter().enumerate() {
        let entries = &executor.entries[engine];
        assert_eq!(entries["first"], Ok((slot, Some(0))));
        assert_eq!(entries["second"], Ok((slot, Some(1))));
    }
    let report = run("test `bad` { print(unknown_name) }\n", &mut executor);
    assert_eq!(report.failed_count(), 1);
    assert!(executor.binaries.is_empty());
    for engine in TEST_BACKENDS {
        let entries = &executor.entries[engine];
        assert_eq!(entries.len(), 1);
        assert!(
            entries["bad"]
                .as_ref()
                .unwrap_err()
                .contains("unknown_name")
        );
    }
}

#[test]
fn compile_failure_is_isolated_and_single_cases_are_not_retried() {
    let mut executor = Executor::default();
    let sources = [
        "#include <stdio.h>\nint main(void) {\nreturn 0;\n}\n",
        "#include <stdio.h>\nint main(void) {\n#error bad_unit\n}\n",
    ]
    .map(str::to_owned);
    let names = ["good", "bad"].map(str::to_owned);
    let mut calls = 0;
    let mut compile = |source: &str| {
        calls += 1;
        compile_run_binary(source)
    };
    executor.compile_groups(&sources, &names, TREE, &mut compile);
    executor.compile_groups(&sources[1..], &["solo".into()], TREE, &mut compile);
    assert_eq!(calls, 4);
    assert_eq!(executor.binaries.len(), 3);
    let entries = &executor.entries[TREE];
    assert_eq!(entries["good"], Ok((0, None)));
    assert_eq!(entries["bad"], Ok((1, None)));
    assert_eq!(entries["solo"], Ok((2, None)));
    let (binary, _) = executor.binaries[0].as_ref().unwrap();
    assert!(Command::new(binary).status().unwrap().success());
    for bad in &executor.binaries[1..] {
        assert!(bad.as_ref().unwrap_err().contains("bad_unit"));
    }
}

#[test]
fn compiler_diagnostics_only_hide_transient_directories() {
    let input = "/tmp/prpl_c11_13/unit.prpl.c:7: error\n/home/o/af5/unit.prpl.o: link\n/tmp/prpl_c11_x/other.c\n/home/o/abc/helper.o";
    let expected = "/tmp/prpl_c11_<build>/unit.prpl.c:7: error\n/home/o/<cache>/unit.prpl.o: link\n/tmp/prpl_c11_x/other.c\n/home/o/abc/helper.o";
    assert_eq!(normalize_compile_error(input), expected);
    assert_eq!(normalize_compile_error(expected), expected);
}

struct TierCheck;

impl CaseExecutor for TierCheck {
    fn execute(&mut self, case: &Case, _: &VmConfig, _: usize) -> Trial {
        let unit = case.test.name == "restricted";
        for collect_coverage in [false, true] {
            let cfg = TestRunConfig {
                collect_coverage,
                ..TestRunConfig::default()
            };
            let source = emit(case, &cfg, TREE).unwrap();
            assert!(source.contains("#define PRPL_TEST_WITNESS 1"));
            assert_eq!(
                source.contains("#define PRPL_TEST_COVERAGE 1"),
                collect_coverage
            );
            assert_eq!(source.contains("#define PRPL_UNIT_TEST 1"), unit);
            assert_eq!(source.contains("uses stdin. Mark it"), unit);
        }
        Trial::default()
    }
}

#[test]
fn guards_follow_the_test_tier_independently_of_coverage() {
    let report = run(
        "fn input(): bool { return is_err(read_line()) }\n@unit\ntest `restricted` { assert(input()) }\n@integration\ntest `allowed` { assert(input()) }\n",
        &mut TierCheck,
    );
    assert_eq!(report.passed_count(), 2, "{report:?}");
}
