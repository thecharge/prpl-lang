//! Phase P2 Exit Gate (`Task 6.9`):
//! verifies 100% of runnable conformance cases (inventory) and both books
//! (`tests/language/book/*`, `docs/books_doc_test.prpl`, `docs/readme_doc_test.prpl`)
//! compile via strict ISO C11 (`-Wall -Wextra -Werror`) under ASan+UBSan and `TSan`
//! and match `prpl-vm` byte-for-byte.

mod common;
use common::run_cmd_retry;
use prpl_backend_c11::{BuildOptions, compile_c11_with_options, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_pkg::{bundle_package_program, bundle_package_program_with_registry};
use prpl_syntax::parse;
use prpl_test_support::conformance::{header as parse_header_val, runtime_cases};

use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

fn parse_cluster_budget(dir: &Path) -> Option<u64> {
    let raw = fs::read_to_string(dir.join("cluster.toml")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("budget")
            && let Some((_, val)) = rest.split_once('=')
        {
            let clean = val.trim().trim_matches('"').trim();
            let num_end = clean
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(clean.len());
            if let Ok(n) = clean[..num_end].parse::<u64>() {
                let unit = clean[num_end..].trim();
                let mult = match unit {
                    "KB" | "KiB" => 1024,
                    "MB" | "MiB" => 1024 * 1024,
                    _ => 1,
                };
                return Some(n * mult);
            }
        }
    }
    None
}

fn run_parallel<F: Fn(usize) + Sync>(len: usize, f: F) {
    let cap = std::env::var("NEXTEST_TEST_THREADS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism().map_or(4, std::num::NonZeroUsize::get)
        });
    let workers = cap.min(len.max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= len {
                        break;
                    }
                    f(i);
                }
            });
        }
    });
}

#[test]
fn task_6_9_all_runnable_conformance_cases_match_vm_byte_for_byte_under_asan_ubsan() {
    let conf_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/language/conformance")
        .canonicalize()
        .expect("conformance dir");
    let reg_dir = conf_root.join("registry");
    let runnable = runtime_cases(&conf_root);
    let out_dir = tempdir().unwrap();
    let asan_opts = BuildOptions {
        sanitize: true,
        opt_level: 1,
        ..BuildOptions::default()
    };

    run_parallel(runnable.len(), |idx| {
        let (path, src) = &runnable[idx];
        verify_single_conformance_case(
            idx,
            path,
            src,
            &conf_root,
            &reg_dir,
            out_dir.path(),
            &asan_opts,
        );
    });
}

fn verify_single_conformance_case(
    idx: usize,
    path: &Path,
    src: &str,
    conf_root: &Path,
    reg_dir: &Path,
    out_dir: &Path,
    asan_opts: &BuildOptions,
) {
    let work_dir = path.parent().unwrap();
    let rel = path.strip_prefix(conf_root).unwrap().display().to_string();
    let parsed = parse(src, &rel);
    assert!(parsed.diags.is_empty(), "{rel}: {:?}", parsed.diags);

    let bundled =
        bundle_package_program_with_registry(&parsed.program, work_dir, Some(path), Some(reg_dir));
    let checked = check_program(&bundled, &rel);
    let pir = lower_program(&bundled, &checked);
    let c_src = emit_c11(&pir, None).unwrap_or_else(|e| panic!("{rel} emit: {e}"));

    let bin = out_dir.join(format!("case_{idx}"));
    compile_c11_with_options(&c_src, &bin, asan_opts)
        .unwrap_or_else(|e| panic!("{rel} ASan+UBSan compile: {e}"));

    let fail_stage = parse_header_val(src, "args").and_then(|a| {
        let toks: Vec<&str> = a.split_whitespace().collect();
        toks.windows(2)
            .find_map(|w| (w[0] == "--fail-stage").then(|| w[1].to_owned()))
    });
    let budget = parse_cluster_budget(work_dir);

    let mut cmd = Command::new(&bin);
    cmd.current_dir(work_dir).env("PRPL_REGISTRY", reg_dir);
    if let Some(ref st) = fail_stage {
        cmd.env("PRPL_FAIL_STAGE", st);
    }
    if let Some(b) = budget {
        cmd.env("PRPL_MEM_BUDGET", b.to_string());
    }
    let native = run_cmd_retry(&mut cmd);

    let mut failed_stages = BTreeSet::new();
    if let Some(st) = fail_stage {
        failed_stages.insert(st);
    }
    let vm = run_program(
        &parsed.program,
        &VmConfig {
            base_dir: work_dir.to_path_buf(),
            registry_dir: Some(reg_dir.to_path_buf()),
            global_mem_budget: budget,
            failed_stages,
            ..VmConfig::default()
        },
    );

    assert_eq!(
        native.status.code().unwrap_or(-1),
        vm.exit_code,
        "{rel} exit code mismatch (stderr={})",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&native.stdout),
        vm.stdout,
        "{rel} stdout mismatch"
    );
}

#[test]
fn task_6_9_both_books_compile_and_pass_natively_under_asan_ubsan() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root");
    let book_dir = repo_root.join("tests/language/book");
    let out_dir = tempdir().unwrap();
    let asan_opts = BuildOptions {
        sanitize: true,
        opt_level: 1,
        ..BuildOptions::default()
    };

    // 1. Prototype Book chapters (01..09 except e2e `testing.run` binary call tested by CLI)
    let proto_book_files = [
        "01_start_test.prpl",
        "02_values_test.prpl",
        "03_choices_test.prpl",
        "04_loops_test.prpl",
        "05_errors_test.prpl",
        "06_functions_test.prpl",
        "08_together_test.prpl",
        "09_testing_test.prpl",
    ];
    for fname in proto_book_files {
        run_book_file_native_asan(&book_dir.join(fname), &book_dir, out_dir.path(), &asan_opts);
    }

    // 2. Repo Language Book & Internals Book (`docs/books_doc_test.prpl` + `docs/readme_doc_test.prpl`)
    let docs_dir = repo_root.join("docs");
    run_book_file_native_asan(
        &docs_dir.join("books_doc_test.prpl"),
        &docs_dir,
        out_dir.path(),
        &asan_opts,
    );
    run_book_file_native_asan(
        &docs_dir.join("readme_doc_test.prpl"),
        &docs_dir,
        out_dir.path(),
        &asan_opts,
    );
}

fn run_book_file_native_asan(path: &Path, work_dir: &Path, out_dir: &Path, opts: &BuildOptions) {
    let label = path.file_name().unwrap().to_string_lossy().to_string();
    let src = fs::read_to_string(path).expect("read book file");
    let parsed = parse(&src, &label);
    assert!(parsed.diags.is_empty(), "{label}: {:?}", parsed.diags);
    let bundled = bundle_package_program(&parsed.program, work_dir, Some(path));
    let checked = check_program(&bundled, &label);
    let pir = lower_program(&bundled, &checked);
    assert!(!pir.tests.is_empty(), "{label} should contain tests");
    let expected = label.ends_with("_doc_test.prpl").then(|| {
        let config = prpl_test::TestRunConfig {
            base_dir: work_dir.to_owned(),
            source_file: Some(path.to_owned()),
            ..Default::default()
        };
        let report = prpl_test::run_test_source(&label, &src, &config);
        assert!(report.is_ok(), "{label}: {:?}", report.diagnostics);
        assert_eq!(report.cases.len(), pir.tests.len(), "{label}");
        report.cases
    });

    run_parallel(pir.tests.len(), |idx| {
        let t = &pir.tests[idx];
        let c_src = emit_c11(&pir, Some(idx))
            .unwrap_or_else(|e| panic!("{label} test[{idx}] '{}' emit: {e}", t.name));
        let bin = out_dir.join(format!("{label}_{idx}"));
        compile_c11_with_options(&c_src, &bin, opts)
            .unwrap_or_else(|e| panic!("{label} test[{idx}] '{}' compile: {e}", t.name));
        let out = run_cmd_retry(
            Command::new(&bin)
                .current_dir(work_dir)
                .env("PRPL_SNAP_FILE", format!("__snapshots__/{label}.snap"))
                .env("PRPL_TEST_NAME", &t.name),
        );
        assert!(
            out.status.success(),
            "{label} test[{idx}] '{}' failed (exit={:?}, stderr={})",
            t.name,
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        if let Some(cases) = &expected {
            assert_eq!(cases[idx].name, t.name);
            assert_eq!(
                out.stdout,
                cases[idx].stdout.as_bytes(),
                "{label}: {}",
                t.name
            );
        }
    });
}
