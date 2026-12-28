//! Testing, mutation, fuzzing, and E2E documentation subcommands:
//! `test`, `mutate`, and `doc`.

use crate::commands_core::{
    find_flag_value, find_positional, print_diags, resolve_effective_level,
};
use prpl_backend_smt::{ProofStatus, ProveOutcome, prove_program};
use prpl_diag::cli_message;
use prpl_test::{
    TestRunConfig, check_doc_drift, generate_docs_from_source, run_kb_doc, run_mutation_suite,
    run_type_fuzzer, write_doc_bundle,
};
use std::path::Path;

pub(crate) fn cmd_test(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(test_usage));
        return 3;
    };
    let path = Path::new(file);
    if args.iter().any(|a| a == "--fuzz") {
        let level = resolve_effective_level(args, path.parent().unwrap_or_else(|| Path::new(".")));
        return match crate::package_check::check_package(path, level, true)
            .and_then(crate::package_check::CheckedPackage::into_valid)
        {
            Ok((src, _)) => run_fuzz_cmd(file, &src),
            Err(diags) => {
                print_diags(&diags, false);
                3
            }
        };
    }
    crate::test_runner::run(path, args)
}

fn run_fuzz_cmd(file: &str, src: &str) -> u8 {
    let crashes = run_type_fuzzer(file, src, 1, 50);
    if crashes.is_empty() {
        println!("fuzz {file}: 0 crashes.");
        return 0;
    }
    for c in &crashes {
        eprintln!(
            cli_message!(fuzz_crash),
            c.function, c.fault_code, c.repro_call, c.message
        );
    }
    2
}

pub(crate) fn cmd_prove(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(prove_usage));
        return 3;
    };
    let path = Path::new(file);
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let level = crate::commands_core::resolve_effective_level(args, work_dir).max(2);
    let (src, prog) = match crate::commands_core::checked_build_program(path, level) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let checked = prpl_check::check_program_with_soundness(&prog, file);
    if checked
        .diags
        .iter()
        .any(|d| d.severity == prpl_diag::Severity::Error)
    {
        print_diags(&checked.diags, false);
        return 3;
    }
    let json_mode = args.iter().any(|arg| arg == "--json");
    let allow_bounded = args.iter().any(|arg| arg == "--accept-bounded");
    let outcomes = prove_program(&prog);
    report_prove_outcomes(&outcomes, file, &src, json_mode, allow_bounded)
}

fn report_prove_outcomes(
    outcomes: &[ProveOutcome],
    file: &str,
    src: &str,
    json_mode: bool,
    allow_bounded: bool,
) -> u8 {
    if outcomes.is_empty() {
        if json_mode {
            println!(
                "{}",
                serde_json::json!({
                    "evidence": "UNKNOWN",
                    "proved": 0,
                    "bounded": 0,
                    "failed": 0,
                    "total": 0,
                    "accept_bounded": allow_bounded,
                    "outcomes": [],
                })
            );
        } else {
            eprintln!(cli_message!(prove_missing));
        }
        return 1;
    }
    let mut proved = 0usize;
    let mut bounded = 0usize;
    let mut failed = false;
    for o in outcomes {
        if o.proved {
            if !json_mode {
                println!("PROVED {}: {} obligation(s)", o.name, o.obligations);
            }
            proved += 1;
        } else {
            if o.status == ProofStatus::Bounded {
                bounded += 1;
            }
            if !json_mode {
                print_unproved(o, file, src);
            }
            failed |= !allow_bounded || o.status != ProofStatus::Bounded;
        }
    }
    if json_mode {
        emit_prove_json(outcomes, proved, bounded, allow_bounded, failed);
    } else {
        println!("{proved} proved, {} not proved", outcomes.len() - proved);
    }
    u8::from(failed)
}

fn emit_prove_json(
    outcomes: &[ProveOutcome],
    proved: usize,
    bounded: usize,
    allow_bounded: bool,
    failed: bool,
) {
    let evidence = prove_evidence_level(outcomes, allow_bounded, failed);
    let items: Vec<_> = outcomes
        .iter()
        .map(|o| {
            serde_json::json!({
                "name": o.name,
                "proved": o.proved,
                "status": proof_status_label(o.status),
                "obligations": o.obligations,
                "line": o.line,
                "counterexample": o.counterexample,
            })
        })
        .collect();
    println!(
        "{}",
        serde_json::json!({
            "evidence": evidence,
            "proved": proved,
            "bounded": bounded,
            "failed": outcomes.len() - proved,
            "total": outcomes.len(),
            "accept_bounded": allow_bounded,
            "outcomes": items,
        })
    );
}

const fn proof_status_label(status: ProofStatus) -> &'static str {
    match status {
        ProofStatus::Proved => "PROVED",
        ProofStatus::Bounded => "BOUNDED",
        ProofStatus::Unknown => "UNKNOWN",
        ProofStatus::Counterexample => "FAILED",
        ProofStatus::Unreachable => "UNREACHABLE",
        ProofStatus::Empty => "EMPTY",
    }
}

fn prove_evidence_level(
    outcomes: &[ProveOutcome],
    allow_bounded: bool,
    failed: bool,
) -> &'static str {
    if outcomes
        .iter()
        .any(|o| o.status == ProofStatus::Counterexample)
    {
        return "FAILED";
    }
    if outcomes
        .iter()
        .any(|o| matches!(o.status, ProofStatus::Empty | ProofStatus::Unreachable))
    {
        return "FAILED";
    }
    if outcomes.iter().any(|o| o.status == ProofStatus::Unknown) {
        return "UNKNOWN";
    }
    if outcomes.iter().any(|o| o.status == ProofStatus::Bounded) {
        return if allow_bounded { "BOUNDED" } else { "FAILED" };
    }
    if !failed && !outcomes.is_empty() {
        "PROVED"
    } else {
        "FAILED"
    }
}

fn print_unproved(result: &ProveOutcome, file: &str, source: &str) {
    let verdict = match result.status {
        ProofStatus::Counterexample => "FAILED",
        ProofStatus::Bounded => "BOUNDED",
        ProofStatus::Unknown => "UNKNOWN",
        ProofStatus::Unreachable => "UNREACHABLE",
        ProofStatus::Empty => "EMPTY",
        ProofStatus::Proved => return,
    };
    println!("{verdict} {}", result.name);
    if let Some(reason) = &result.counterexample {
        println!("  {reason}");
    }
    if result.status == ProofStatus::Unknown
        && let Some(expr) = source.lines().nth(result.line.saturating_sub(1))
    {
        println!("  {file}:{}  {}", result.line, expr.trim());
    }
}

pub(crate) fn cmd_mutate(args: &[String]) -> u8 {
    let requested = find_flag_value(args, "--min")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|value| (0.0..=100.0).contains(value));
    if requested.is_none() && args.iter().any(|arg| arg == "--min") {
        eprintln!("{}", prpl_diag::testing::INVALID_MINIMUM);
        return 3;
    }
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(mutate_usage));
        return 3;
    };
    let path = Path::new(file);
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let level = crate::commands_core::resolve_effective_level(args, dir);
    let package = match crate::package_check::check_package(path, level, false) {
        Ok(package) => package,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let threshold = package.thresholds.min_mutation_score.map(f64::from);
    let min_score = requested.into_iter().chain(threshold).reduce(f64::max);
    let (src, _) = match package.into_valid() {
        Ok(checked) => checked,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let cfg = TestRunConfig {
        base_dir: dir.to_path_buf(),
        source_file: Some(path.to_path_buf()),
        ..TestRunConfig::default()
    };
    let rep = run_mutation_suite(file, &src, &cfg);
    report_mutations(&rep, min_score)
}

fn report_mutations(rep: &prpl_test::MutationReport, min_score: Option<f64>) -> u8 {
    if !rep.diagnostics.is_empty() {
        for d in &rep.diagnostics {
            if d.code == "E044" {
                println!("E044: {}", d.message);
            } else {
                eprintln!("{d}");
            }
        }
        return if rep.diagnostics.iter().all(|d| {
            matches!(
                d.code.as_str(),
                prpl_diag::code::E041 | prpl_diag::code::E044
            )
        }) {
            1
        } else {
            3
        };
    }
    for ex in &rep.excluded {
        println!(
            "EXCLUDED {}:{}: {} ({})",
            ex.file, ex.line, ex.description, ex.reason
        );
    }
    for m in &rep.mutants {
        if !m.killed {
            println!(
                "SURVIVED {}:{}: {}, and every test still passed",
                m.file, m.line, m.description
            );
        }
    }
    let killed = rep.mutants.iter().filter(|m| m.killed).count();
    let total = rep.mutants.len();
    if let Some(min) = min_score
        && min > 0.0
        && total == 0
    {
        eprintln!(cli_message!(mutation_missing), min);
        return 1;
    }
    #[allow(clippy::cast_precision_loss)]
    let pct = if total == 0 {
        100.0
    } else {
        (killed as f64 * 100.0) / total as f64
    };
    if rep.excluded.is_empty() {
        println!("mutation score: {killed} of {total} mutants killed ({pct:.1}%)");
    } else {
        println!(
            "mutation score: {killed} of {total} mutants killed ({pct:.1}%), {} excluded with a reason",
            rep.excluded.len()
        );
    }
    if let Some(min) = min_score
        && pct < min
    {
        eprintln!(cli_message!(mutation_threshold), min);
        return 1;
    }
    0
}

fn doc_usage(args: &[String]) -> Option<u8> {
    let usage = prpl_config::cli::CLI_COMMANDS
        .iter()
        .find(|spec| spec.name == "doc")?
        .usage;
    let mut has_file = false;
    for arg in args {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{usage}");
                return Some(0);
            }
            "--readme" | "--check" => {}
            path if !path.starts_with('-') && !has_file => has_file = true,
            _ => {
                eprintln!("{usage}");
                return Some(3);
            }
        }
    }
    None
}

pub(crate) fn cmd_doc(args: &[String]) -> u8 {
    if let Some(code) = doc_usage(args) {
        return code;
    }
    let check_only = args.iter().any(|a| a == "--check");
    let readme_mode = args.iter().any(|a| a == "--readme");
    let file_str = find_positional(args).unwrap_or("docs/readme_doc_test.prpl");
    let doc_path = Path::new(file_str);
    let Ok(src) = std::fs::read_to_string(doc_path) else {
        eprintln!(cli_message!(cannot_read), file_str);
        return 3;
    };
    let work_dir = doc_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if work_dir.join("kb.toml").is_file() {
        let out = run_kb_doc(file_str, &src, work_dir, check_only);
        if !out.diagnostics.is_empty() {
            print_diags(&out.diagnostics, false);
        }
        if !out.stdout.is_empty() {
            print!("{}", out.stdout);
        }
        if !out.stderr.is_empty() {
            eprint!("{}", out.stderr);
        }
        return out.exit_code;
    }
    let bundle = match generate_docs_from_source(file_str, &src, work_dir, readme_mode) {
        Ok(b) => b,
        Err(diags) => {
            print_diags(&diags, false);
            return 1;
        }
    };
    let root = Path::new(".");
    if check_only {
        let drift = check_doc_drift(&bundle, root);
        if drift.is_clean() {
            println!("Docs match passing E2E doc tests.");
            return 0;
        }
        for p in drift.out_of_date {
            eprintln!(cli_message!(outdated_document), p.display());
        }
        return 1;
    }
    if let Err(e) = write_doc_bundle(&bundle, root) {
        eprintln!(cli_message!(document_write), e);
        return 1;
    }
    println!(
        "Wrote {} file(s) from {} passing E2E doc test(s).",
        bundle.files.len(),
        bundle.entries.len()
    );
    0
}
