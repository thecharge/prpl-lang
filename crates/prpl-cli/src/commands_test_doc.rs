//! Testing, mutation, fuzzing, and E2E documentation subcommands:
//! `test`, `mutate`, and `doc`.

use crate::commands_core::{
    compile_run_binary, find_flag_value, find_positional, print_diags, read_and_parse,
    read_checked_entry,
};
use prpl_backend_c11::emit_c11;
use prpl_backend_smt::prove_program;
use prpl_diag::cli_message;
use prpl_pir::PirModule;
use prpl_test::{
    SnapshotMode, TestRunConfig, TestTier, check_doc_drift, generate_docs_from_source, run_kb_doc,
    run_mutation_suite, run_package_tests, run_type_fuzzer, write_doc_bundle,
};
use std::path::Path;
use std::process::Command;

pub(crate) fn cmd_test(args: &[String]) -> u8 {
    let use_vm = args.iter().any(|a| a == "--vm");
    let fuzz_mode = args.iter().any(|a| a == "--fuzz");
    let show_cov = args.iter().any(|a| a == "--coverage");
    let snap_mode = if args.iter().any(|a| a == "--update") {
        SnapshotMode::Update
    } else if args.iter().any(|a| a == "--ci") {
        SnapshotMode::Ci
    } else {
        SnapshotMode::Check
    };
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(test_usage));
        return 3;
    };
    let path = Path::new(file);
    let (src, prog) = match read_checked_entry(path) {
        Ok(entry) => entry,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    if fuzz_mode {
        return run_fuzz_cmd(file, &src);
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let level = crate::commands_core::resolve_effective_level(args, dir);
    if let Err(diags) = crate::package_check::check_package(path, level, false)
        .and_then(crate::package_check::CheckedPackage::into_valid)
    {
        print_diags(&diags, false);
        return 3;
    }
    let tier_filter = match find_flag_value(args, "--tier") {
        Some("unit") => Some(TestTier::Unit),
        Some("integration") => Some(TestTier::Integration),
        Some("e2e") => Some(TestTier::E2e),
        _ => None,
    };
    if use_vm || show_cov || snap_mode != SnapshotMode::Check || tier_filter.is_some() {
        return run_vm_test_cmd(path, file, &prog, show_cov, snap_mode, tier_filter);
    }
    run_native_test_cmd(path, &prog)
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

fn run_vm_test_cmd(
    path: &Path,
    file: &str,
    program: &prpl_syntax::ast::Program,
    show_cov: bool,
    snapshot_mode: SnapshotMode,
    tier_filter: Option<TestTier>,
) -> u8 {
    let base_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let mut siblings = Vec::new();
    for sibling in prpl_pkg::bundle::sibling_paths(&base_dir, Some(path)) {
        match read_and_parse(&sibling) {
            Ok((_, parsed)) => siblings.push((sibling, parsed)),
            Err(diags) => {
                print_diags(&diags, false);
                return 3;
            }
        }
    }
    let cfg = TestRunConfig {
        base_dir,
        snapshot_mode,
        tier_filter,
        source_file: Some(path.to_path_buf()),
        ..TestRunConfig::default()
    };
    let [tree, slab] = prpl_constants::memory::TEST_BACKENDS;
    let mut cfg = cfg;
    cfg.memory_backend = Some(tree.to_owned());
    let rep = run_package_tests(file, program, &siblings, &cfg);
    cfg.memory_backend = Some(slab.to_owned());
    if cfg.snapshot_mode == SnapshotMode::Update {
        cfg.snapshot_mode = SnapshotMode::Check;
    }
    let second = run_package_tests(file, program, &siblings, &cfg);
    if rep.cases != second.cases || rep.diagnostics != second.diagnostics {
        eprintln!(cli_message!(memory_test_drift), file);
        return 2;
    }
    if !rep.diagnostics.is_empty() {
        print_diags(&rep.diagnostics, false);
        return 3;
    }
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
        #[allow(clippy::cast_precision_loss)]
        let pct = if rep.coverage.total_lines == 0 {
            100.0
        } else {
            (rep.coverage.covered_lines as f64 * 100.0) / rep.coverage.total_lines as f64
        };
        println!(
            "coverage: {} of {} statements ran ({pct:.1}%)",
            rep.coverage.covered_lines, rep.coverage.total_lines
        );
        for (fname, lines) in &rep.coverage.missed_by_file {
            let line_list = lines
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            println!("{fname}: lines {line_list} never ran");
        }
    }
    u8::from(rep.failed_count() > 0)
}

fn run_native_test_cmd(path: &Path, prog: &prpl_syntax::ast::Program) -> u8 {
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let bundled = prpl_pkg::bundle_package_program(prog, work_dir, Some(path));
    let checked = prpl_check::check_program(&bundled, &path.display().to_string());
    let errors: Vec<prpl_diag::Diagnostic> = checked
        .diags
        .iter()
        .filter(|d| d.severity == prpl_diag::Severity::Error)
        .cloned()
        .collect();
    if !errors.is_empty() {
        print_diags(&errors, false);
        return 3;
    }
    let pir = prpl_pir::lower_program(&bundled, &checked);
    let mut passed = 0usize;
    let mut failed = 0usize;
    for (idx, t) in pir.tests.iter().enumerate() {
        if has_duplicate_table_cases(&bundled, idx) {
            eprintln!(cli_message!(duplicate_table_case), t.name);
            failed += 1;
            continue;
        }
        match run_native_test(&pir, idx, path, work_dir) {
            Ok(_) => {
                println!(cli_message!(passed_case), t.name, "", "");
                passed += 1;
            }
            Err(err) => {
                eprintln!(cli_message!(test_failed), t.name, err);
                failed += 1;
            }
        }
    }
    println!("{passed} passed, {failed} failed (native C11 via zig cc)");
    u8::from(failed > 0)
}

pub(crate) fn cmd_prove(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(prove_usage));
        return 3;
    };
    let (_, prog) = match read_and_parse(Path::new(file)) {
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
    let outcomes = prove_program(&prog);
    let mut proved = 0usize;
    let mut failed = 0usize;
    for o in &outcomes {
        if o.proved {
            println!("PROVED {}: {} obligation(s)", o.name, o.obligations);
            proved += 1;
        } else {
            println!("FAILED {}", o.name);
            if let Some(cx) = &o.counterexample {
                println!("  {cx}");
            }
            failed += 1;
        }
    }
    println!("{proved} proved, {failed} not proved");
    u8::from(failed > 0)
}

pub(crate) fn cmd_mutate(args: &[String]) -> u8 {
    let min_score: Option<f64> = find_flag_value(args, "--min").and_then(|v| v.parse::<f64>().ok());
    let Some(file) = find_positional(args) else {
        eprintln!(cli_message!(mutate_usage));
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!(cli_message!(cannot_read), file);
        return 3;
    };
    let cfg = TestRunConfig {
        base_dir: path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
        source_file: Some(path.to_path_buf()),
        ..TestRunConfig::default()
    };
    let rep = run_mutation_suite(file, &src, &cfg);
    if !rep.diagnostics.is_empty() {
        for d in &rep.diagnostics {
            if d.code == "E044" {
                println!("E044: {}", d.message);
            } else {
                eprintln!("{d}");
            }
        }
        return if rep.diagnostics.iter().all(|d| d.code == "E044") {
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
        return 1;
    }
    0
}

pub(crate) fn cmd_doc(args: &[String]) -> u8 {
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

fn has_duplicate_table_cases(prog: &prpl_syntax::ast::Program, test_idx: usize) -> bool {
    let td = prog
        .items
        .iter()
        .filter_map(|it| match it {
            prpl_syntax::ast::Item::TestDecl(t) => Some(t),
            prpl_syntax::ast::Item::Export { item, .. } => match item.as_ref() {
                prpl_syntax::ast::Item::TestDecl(t) => Some(t),
                _ => None,
            },
            _ => None,
        })
        .nth(test_idx);
    let Some(td) = td else { return false };
    let Some((_, prpl_syntax::ast::Expr::List { items, .. })) = &td.for_each else {
        return false;
    };
    let mut seen = std::collections::BTreeSet::new();
    for (_, expr) in items {
        let key = format!("{expr:?}");
        if !seen.insert(key) {
            return true;
        }
    }
    false
}

fn run_native_test(
    pir: &PirModule,
    idx: usize,
    source_path: &Path,
    work_dir: &Path,
) -> Result<String, String> {
    let c_src = emit_c11(pir, Some(idx))?;
    let [tree, slab] = prpl_constants::memory::TEST_BACKENDS;
    let run = |engine: &str| {
        let flags = ["--mem-engine".to_owned(), engine.to_owned()];
        let source = crate::commands_build::apply_manifest_c11_hardening(
            c_src.clone(),
            work_dir,
            &flags,
            false,
        );
        run_native_backend(&source, pir, idx, source_path, work_dir, engine)
    };
    let first = run(tree);
    let second = run(slab);
    if first != second {
        return Err(format!(
            cli_message!(memory_test_drift),
            source_path.display()
        ));
    }
    first
}

fn run_native_backend(
    c_src: &str,
    pir: &PirModule,
    idx: usize,
    source_path: &Path,
    work_dir: &Path,
    engine: &str,
) -> Result<String, String> {
    let (tmp_bin, _workspace) = compile_run_binary(c_src)?;
    let mut cmd = Command::new(&tmp_bin);
    cmd.current_dir(work_dir);
    cmd.env(prpl_constants::env::MEMORY_BACKEND, engine);
    if let Some(fname) = source_path.file_name().and_then(|n| n.to_str()) {
        cmd.env(
            prpl_constants::env::SNAP_FILE,
            format!("__snapshots__/{fname}.snap"),
        );
    }
    if let Some(t) = pir.tests.get(idx) {
        cmd.env(prpl_constants::env::TEST_NAME, &t.name);
    }
    if let Ok(exe) = std::env::current_exe() {
        cmd.env(prpl_constants::env::BIN, exe);
    }
    let out = cmd
        .output()
        .map_err(|e| format!(prpl_diag::error_text!(execute_command), e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(if stderr.is_empty() {
            format!("exit code {}", out.status.code().unwrap_or(1))
        } else {
            stderr
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
