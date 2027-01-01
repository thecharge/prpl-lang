//! Test CLI policy and reporting for the shared package runner.
mod graph_cache;
mod native;
mod program;
mod snapshots;
use crate::commands_core::{find_flag_value, print_diags, resolve_effective_level};
use crate::source_directory::Directory;
use prpl_diag::{Diagnostic, Severity, cli_message};
use prpl_test::runner::{
    CaseExecutor, SnapshotMode, TestPlan, TestRunConfig, TestSuiteReport, TestTier, VmExecutor,
};
use std::path::Path;

pub(crate) fn run(path: &Path, args: &[String]) -> u8 {
    let ci = args.iter().any(|a| a == "--ci");
    let update = args.iter().any(|a| a == "--update");
    if ci && update {
        eprintln!(cli_message!(test_usage));
        return 3;
    }
    let cache = graph_cache::TestCacheContext::prepare(path, args);
    if let Some(code) = cache
        .as_ref()
        .and_then(graph_cache::TestCacheContext::try_hit)
    {
        return code;
    }
    let mut cfg = config(path, args, ci, update);
    let plan = match discover(path, args, &mut cfg) {
        Ok(plan) => plan,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let vm = args.iter().any(|a| a == "--vm");
    let mut native = native::Executor::default();
    let executor: &mut dyn CaseExecutor = if vm { &mut VmExecutor } else { &mut native };
    let file = path.display().to_string();
    let started = std::time::Instant::now();
    let rep = plan.run(&file, &cfg, executor, true);
    let elapsed_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
    crate::commands_build_shared::flush_cli_hypergraph(
        "surface:test",
        if vm {
            "pass:test_vm"
        } else {
            "pass:test_native"
        },
        &file,
        if rep.failed_count() > 0 || !rep.diagnostics.is_empty() {
            "error"
        } else {
            "ok"
        },
        rep.cases.len().max(1) as u64,
        elapsed_ns,
        args,
    );
    let exit_code = if args.iter().any(|a| a == "--json") {
        report_json(&rep, cfg.name_filter.as_deref())
    } else {
        report_text(&file, &rep, vm, &cfg)
    };
    if exit_code == prpl_constants::graph::EXIT_OK
        && let Some(ctx) = cache.as_ref()
    {
        ctx.record_pass(rep.cases.len() as u64, elapsed_ns);
    }
    exit_code
}

fn report_text(file: &str, rep: &TestSuiteReport, vm: bool, cfg: &TestRunConfig) -> u8 {
    if !rep.drift.is_empty() {
        eprintln!(cli_message!(memory_test_drift), file);
        for pair in &rep.drift {
            for (backend, case) in prpl_constants::memory::TEST_BACKENDS.iter().zip(pair) {
                eprintln!(
                    cli_message!(memory_test_backend),
                    backend,
                    case.status_line()
                );
                for (stream, data) in [("stdout", &case.stdout), ("stderr", &case.stderr)] {
                    if !data.is_empty() {
                        eprintln!(cli_message!(memory_test_output), stream, data);
                    }
                }
            }
        }
        return 2;
    }
    if !rep.diagnostics.is_empty() {
        print_diags(&rep.diagnostics, false);
        if rep
            .diagnostics
            .iter()
            .any(|d| d.code != prpl_diag::code::E040)
        {
            return 3;
        }
    }
    if rep.cases.is_empty() {
        if let Some(filter) = cfg.name_filter.as_deref() {
            eprintln!(cli_message!(no_matching_test), filter);
        } else {
            eprintln!(cli_message!(no_tests), file);
        }
        return 1;
    }
    if !vm {
        println!(cli_message!(test_native));
    }
    print_results(rep, cfg.min_coverage_pct.is_some() || cfg.collect_coverage);
    if !rep.diagnostics.is_empty() {
        return 3;
    }
    u8::from(rep.failed_count() > 0)
}

fn report_json(rep: &TestSuiteReport, filter: Option<&str>) -> u8 {
    let zero_tests = rep.cases.is_empty();
    let failed = !rep.drift.is_empty()
        || !rep.diagnostics.is_empty()
        || rep.failed_count() > 0
        || zero_tests;
    let evidence = if !rep.drift.is_empty()
        || !rep.diagnostics.is_empty()
        || rep.failed_count() > 0
        || (filter.is_some() && zero_tests)
    {
        "FAILED"
    } else if zero_tests {
        "UNKNOWN"
    } else {
        "TESTED"
    };
    let report = serde_json::json!({
        "evidence": evidence,
        "executions": rep.executions,
        "cases": rep.cases,
        "coverage": rep.coverage,
        "drift": rep.drift,
        "diagnostics": rep.diagnostics.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "filter": filter,
    });
    println!("{report}");
    if !rep.drift.is_empty() {
        return 2;
    }
    if !rep.diagnostics.is_empty() {
        return 3;
    }
    u8::from(failed)
}

fn config(path: &Path, args: &[String], ci: bool, update: bool) -> TestRunConfig {
    let tier_filter = match find_flag_value(args, "--tier") {
        Some("unit") => Some(TestTier::Unit),
        Some("integration") => Some(TestTier::Integration),
        Some("e2e") => Some(TestTier::E2e),
        _ => None,
    };
    let snapshot_mode = if update {
        SnapshotMode::Update
    } else if ci {
        SnapshotMode::Ci
    } else {
        SnapshotMode::Check
    };
    let dir = if path.is_dir() {
        path
    } else {
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
    };
    let mut cfg = TestRunConfig {
        base_dir: dir.to_owned(),
        source_file: Some(path.to_owned()),
        tier_filter,
        snapshot_mode,
        test_program: Some(crate::commands_build::fixture::run_vm),
        collect_coverage: args.iter().any(|a| a == "--coverage"),
        name_filter: find_flag_value(args, "--filter").map(str::to_owned),
        ..TestRunConfig::default()
    };
    if let Some(seed) = find_flag_value(args, "--seed").and_then(|v| v.parse().ok()) {
        cfg.seed = seed;
    }
    if let Some(ms) = find_flag_value(args, "--timeout-ms").and_then(|v| v.parse().ok()) {
        cfg.timeout_ms = ms;
    }
    cfg
}

fn discover(
    path: &Path,
    args: &[String],
    cfg: &mut TestRunConfig,
) -> Result<TestPlan, Vec<Diagnostic>> {
    let paths = if path.is_dir() {
        Directory::read(path)?.tests()
    } else {
        vec![path.to_owned()]
    };
    if paths.is_empty() {
        eprintln!(cli_message!(no_tests), path.display());
    }
    let mut plan = TestPlan::default();
    let level = resolve_effective_level(args, &cfg.base_dir);
    for file in paths {
        let package = crate::package_check::check_package(&file, level, false)?;
        if package
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
        {
            return Err(package.diagnostics);
        }
        cfg.min_coverage_pct = package.thresholds.min_coverage;
        let name = file.display().to_string();
        plan.add(&name, &package.program, cfg, Some(&package.origins));
    }
    for file in &plan.empty {
        eprintln!(cli_message!(no_tests), file.display());
    }
    Ok(plan)
}

fn print_results(rep: &TestSuiteReport, show_cov: bool) {
    for case in &rep.cases {
        println!("{}", case.status_line());
    }
    println!(
        "{} passed, {} failed, in both memory backends",
        rep.passed_count(),
        rep.failed_count(),
    );
    println!(
        "tiers: unit {}, integration {}, e2e {}",
        rep.unit_count, rep.integration_count, rep.e2e_count
    );
    if show_cov {
        if rep.coverage.total_lines == 0 {
            println!(
                "coverage: {} of {} statements ran (N/A)",
                rep.coverage.covered_lines, rep.coverage.total_lines
            );
        } else {
            #[allow(clippy::cast_precision_loss)]
            let pct = (rep.coverage.covered_lines as f64 * 100.0) / rep.coverage.total_lines as f64;
            println!(
                "coverage: {} of {} statements ran ({pct:.1}%)",
                rep.coverage.covered_lines, rep.coverage.total_lines
            );
        }
        for (fname, lines) in &rep.coverage.missed_by_file {
            let line_list = lines
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            println!("{fname}: lines {line_list} never ran");
        }
    }
}
