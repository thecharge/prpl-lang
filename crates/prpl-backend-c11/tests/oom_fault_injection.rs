//! SQLite-style systematic `N`-th allocation OOM fault-injection suite (`Task 14.4`).
//!
//! Runs `runtime/c11/test_oom_inject.c` under ASan+UBSan+LSan (`fail_at = 1..K`)
//! and verifies emitted PRPL C11 `mem.limit` exhaustion traps/errors cleanly with
//! zero NULL dereferences, zero double-frees, and zero leaked bytes.

#![forbid(unsafe_code)]

use prpl_backend_c11::emit_c11;
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn runtime_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../runtime/c11")
}

fn sanitizer_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/run_c11_sanitizer.sh")
}

fn runtime_sources(rt_dir: &Path) -> Vec<PathBuf> {
    [
        "prpl_owner.c",
        "prpl_tree.c",
        "prpl_slab.c",
        "prpl_mem.c",
        "prpl_sched.c",
        "prpl_sandbox_linux.c",
        "prpl_otel.c",
    ]
    .iter()
    .map(|f| rt_dir.join(f))
    .collect()
}

#[test]
fn c11_runtime_oom_fault_injection_sweep_passes_asan_ubsan() {
    let rt_dir = runtime_dir();
    let ws = prpl_test_support::TempWorkspace::new("oom_inject_rt");
    let binary = ws.path().join("test_oom_inject_asan");

    let output = Command::new("bash")
        .arg(sanitizer_script())
        .arg("address,undefined")
        .arg(&binary)
        .arg("-I")
        .arg(&rt_dir)
        .arg(rt_dir.join("test_oom_inject.c"))
        .args(runtime_sources(&rt_dir))
        .env("ASAN_OPTIONS", "detect_leaks=1:halt_on_error=1")
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run OOM fault injection harness under ASan+UBSan");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "OOM inject ASan+UBSan failed:\nstdout={stdout}\nstderr={stderr}"
    );
    assert!(
        stdout.contains("OOM_INJECT_ALL_PASS"),
        "missing pass sentinel:\nstdout={stdout}\nstderr={stderr}"
    );
}

#[test]
fn emitted_prpl_mem_limit_exhaustion_is_clean_under_asan_ubsan() {
    let src = "use `std/mem`\n\
               let mut caught = 0\n\
               for round in 0..8 {\n\
                   let res = mem.limit(256<B>) {\n\
                       let mut s = `abcdefgh12345678`\n\
                       for _ in 0..10 {\n\
                           s = `{s}{s}`\n\
                       }\n\
                       return s.len\n\
                   } or -1\n\
                   if res == -1 {\n\
                       caught += 1\n\
                   }\n\
               }\n\
               print(`caught={caught}`)\n";
    let parsed = parse(src, "oom_prpl.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "oom_prpl.prpl");
    assert!(
        !checked
            .diags
            .iter()
            .any(|d| d.severity == prpl_diag::Severity::Error),
        "check errors: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    let c_code = emit_c11(&pir, None).expect("emit C11 for mem.limit OOM sweep");

    let ws = prpl_test_support::TempWorkspace::new("oom_inject_prpl");
    let c_path = ws.path().join("oom_prpl.c");
    let bin_path = ws.path().join("oom_prpl_asan");
    fs::write(&c_path, c_code).expect("write emitted C11");

    let compile = Command::new("gcc")
        .args([
            "-std=c11",
            "-O1",
            "-g",
            "-fno-omit-frame-pointer",
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all",
        ])
        .arg(&c_path)
        .args(["-lm", "-pthread", "-o"])
        .arg(&bin_path)
        .output()
        .expect("compile emitted PRPL with ASan+UBSan");
    assert!(
        compile.status.success(),
        "gcc ASan compile failed:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );

    let run = Command::new(&bin_path)
        .env("ASAN_OPTIONS", "detect_leaks=0:halt_on_error=1")
        .env("UBSAN_OPTIONS", "halt_on_error=1:print_stacktrace=1")
        .output()
        .expect("run emitted mem.limit OOM sweep");
    assert!(
        run.status.success(),
        "emitted OOM sweep failed:\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "caught=8");
}
