//! Testing, mutation, fuzzing, and E2E documentation subcommands:
//! `test`, `mutate`, and `doc`.

use crate::commands_core::{
    find_positional, parse_and_check, print_diags, read_and_parse, temp_bin_path,
};
use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_backend_smt::prove_program;
use prpl_pir::PirModule;
use prpl_test::{
    SnapshotMode, TestRunConfig, check_doc_drift, generate_docs_from_source, run_mutation_suite,
    run_test_source, run_type_fuzzer, write_doc_bundle,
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
        eprintln!("Usage: prpl test [--vm|--fuzz|--coverage|--update|--ci] <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!("Cannot read {file}");
        return 3;
    };
    if fuzz_mode {
        return run_fuzz_cmd(file, &src);
    }
    if use_vm || show_cov || snap_mode != SnapshotMode::Check {
        return run_vm_test_cmd(path, file, &src, show_cov, snap_mode);
    }
    run_native_test_cmd(path)
}

fn run_fuzz_cmd(file: &str, src: &str) -> u8 {
    let crashes = run_type_fuzzer(file, src, 1, 50);
    if crashes.is_empty() {
        println!("fuzz {file}: 0 crashes.");
        return 0;
    }
    for c in &crashes {
        eprintln!(
            "CRASH {} ({}): {} -> {}",
            c.function, c.fault_code, c.repro_call, c.message
        );
    }
    2
}

fn run_vm_test_cmd(
    path: &Path,
    file: &str,
    src: &str,
    show_cov: bool,
    snapshot_mode: SnapshotMode,
) -> u8 {
    let base_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let cfg = TestRunConfig {
        base_dir,
        snapshot_mode,
        ..TestRunConfig::default()
    };
    let rep = run_test_source(file, src, &cfg);
    if !rep.diagnostics.is_empty() {
        print_diags(&rep.diagnostics, false);
        return 3;
    }
    for c in &rep.cases {
        if c.passed {
            println!("PASS {}", c.name);
        } else {
            eprintln!("FAIL {}\n     {}", c.name, c.error.as_deref().unwrap_or(""));
        }
    }
    println!(
        "{} passed, {} failed (tiers: unit {}, integration {}, e2e {})",
        rep.passed_count(),
        rep.failed_count(),
        rep.unit_count,
        rep.integration_count,
        rep.e2e_count
    );
    if show_cov {
        println!(
            "coverage: {}% ({}/{} lines)",
            rep.coverage.percent, rep.coverage.covered_lines, rep.coverage.total_lines
        );
    }
    u8::from(rep.failed_count() > 0)
}

fn run_native_test_cmd(path: &Path) -> u8 {
    let pir = match parse_and_check(path) {
        Ok((_, _, pir)) => pir,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
    let work_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut passed = 0usize;
    let mut failed = 0usize;
    for (idx, t) in pir.tests.iter().enumerate() {
        match run_native_test(&pir, idx, work_dir) {
            Ok(_) => {
                println!("PASS {}", t.name);
                passed += 1;
            }
            Err(err) => {
                eprintln!("FAIL {}\n     {err}", t.name);
                failed += 1;
            }
        }
    }
    println!("{passed} passed, {failed} failed (native C11 via zig cc)");
    u8::from(failed > 0)
}

pub(crate) fn cmd_prove(args: &[String]) -> u8 {
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl prove <file.prpl>");
        return 3;
    };
    let (_, prog) = match read_and_parse(Path::new(file)) {
        Ok(ok) => ok,
        Err(diags) => {
            print_diags(&diags, false);
            return 3;
        }
    };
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
    let Some(file) = find_positional(args) else {
        eprintln!("Usage: prpl mutate <file.prpl>");
        return 3;
    };
    let path = Path::new(file);
    let Ok(src) = std::fs::read_to_string(path) else {
        eprintln!("Cannot read {file}");
        return 3;
    };
    let cfg = TestRunConfig {
        base_dir: path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
        ..TestRunConfig::default()
    };
    let rep = run_mutation_suite(file, &src, &cfg);
    if !rep.diagnostics.is_empty() {
        print_diags(&rep.diagnostics, false);
        return 3;
    }
    let killed = rep.mutants.iter().filter(|m| m.killed).count();
    println!(
        "mutate {file}: {killed}/{} killed ({}%)",
        rep.mutants.len(),
        rep.kill_score_pct()
    );
    0
}

pub(crate) fn cmd_doc(args: &[String]) -> u8 {
    let check_only = args.iter().any(|a| a == "--check");
    let readme_mode = args.iter().any(|a| a == "--readme");
    let file_str = find_positional(args).unwrap_or("docs/readme_doc_test.prpl");
    let doc_path = Path::new(file_str);
    let Ok(src) = std::fs::read_to_string(doc_path) else {
        eprintln!("Cannot read {file_str}");
        return 3;
    };
    let work_dir = doc_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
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
            eprintln!("out of date: {}", p.display());
        }
        return 1;
    }
    if let Err(e) = write_doc_bundle(&bundle, root) {
        eprintln!("Failed to write docs: {e}");
        return 1;
    }
    println!(
        "Wrote {} file(s) from {} passing E2E doc test(s).",
        bundle.files.len(),
        bundle.entries.len()
    );
    0
}

fn run_native_test(pir: &PirModule, idx: usize, work_dir: &Path) -> Result<String, String> {
    let c_src = emit_c11(pir, Some(idx))?;
    let tmp_bin = temp_bin_path(&format!("test_{idx}"));
    compile_c11_to_binary(&c_src, &tmp_bin)?;
    let out = Command::new(&tmp_bin)
        .current_dir(work_dir)
        .output()
        .map_err(|e| format!("exec failed: {e}"))?;
    let _ = std::fs::remove_file(&tmp_bin);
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
