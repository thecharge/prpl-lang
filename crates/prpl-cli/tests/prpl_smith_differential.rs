//! Typed `prpl-smith` differential fuzzer and `fuzz/corpus/` regression replay (`Task 14.2`).
//!
//! Asserts byte-exact stdout parity across `vm`, `c11` (`-O0`/dev and `-O3`/release),
//! `llvm` (when `zig` is available), `cranelift` (for supported PIR subsets), and
//! `wasm32-wasip1` (compiled when `zig` is available, executed when `wasmtime` is installed).
//! Honors `PRPL_FUZZ_SECONDS`.

#![forbid(unsafe_code)]

use prpl_check::{
    ClusterConfig, check_level_gates, check_memory_boundaries, check_program,
    check_soundness_passes,
};
use prpl_syntax::{format_source, parse};
use prpl_test_support::prpl_smith::{
    SmithConfig, SmithRng, generate_typed_program, shrink_program,
};
use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn path_with_local_bin() -> String {
    let cur = std::env::var("PATH").unwrap_or_default();
    let Some(home) = std::env::var_os("HOME") else {
        return cur;
    };
    let local_bin = PathBuf::from(home).join(".local/bin");
    if local_bin.is_dir() && !cur.split(':').any(|p| Path::new(p) == local_bin) {
        format!("{}:{cur}", local_bin.display())
    } else {
        cur
    }
}

fn has_tool(name: &str, version_arg: &str) -> bool {
    Command::new(name)
        .env("PATH", path_with_local_bin())
        .arg(version_arg)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn run_build_and_exec(
    file: &Path,
    out_bin: &Path,
    extra_args: &[&str],
    work_dir: &Path,
) -> Vec<u8> {
    let build = Command::new(prpl_bin())
        .current_dir(work_dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .env("PATH", path_with_local_bin())
        .arg("build")
        .args(extra_args)
        .args(["-o", out_bin.to_str().unwrap()])
        .arg(file)
        .output()
        .expect("prpl build");
    assert!(
        build.status.success(),
        "prpl build {extra_args:?} failed for {}:\n{}",
        file.display(),
        String::from_utf8_lossy(&build.stderr)
    );
    let exec = Command::new(out_bin)
        .current_dir(work_dir)
        .output()
        .expect("execute built binary");
    assert!(
        exec.status.success(),
        "binary {extra_args:?} failed for {}:\n{}",
        file.display(),
        String::from_utf8_lossy(&exec.stderr)
    );
    exec.stdout
}

fn check_cranelift_if_supported(
    file: &Path,
    level_args: &[&str],
    expected_stdout: &[u8],
    label: &str,
    work_dir: &Path,
) -> bool {
    let out_bin = work_dir.join("bin_cranelift");
    let mut args = vec!["--backend", "cranelift"];
    args.extend_from_slice(level_args);
    let build = Command::new(prpl_bin())
        .current_dir(work_dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .env("PATH", path_with_local_bin())
        .arg("build")
        .args(&args)
        .args(["-o", out_bin.to_str().unwrap()])
        .arg(file)
        .output()
        .expect("prpl build cranelift");
    if !build.status.success() {
        let stderr = String::from_utf8_lossy(&build.stderr);
        assert!(
            stderr.contains("cranelift backend does not support"),
            "unexpected Cranelift failure on {label}:\n{stderr}"
        );
        return false;
    }
    let exec = Command::new(&out_bin)
        .current_dir(work_dir)
        .output()
        .expect("execute cranelift binary");
    assert!(
        exec.status.success(),
        "cranelift binary failed on {label}:\n{}",
        String::from_utf8_lossy(&exec.stderr)
    );
    assert_eq!(
        expected_stdout,
        exec.stdout.as_slice(),
        "VM vs Cranelift mismatch on {label}"
    );
    true
}

fn check_wasm_if_available(
    file: &Path,
    level_args: &[&str],
    expected_stdout: &[u8],
    label: &str,
    work_dir: &Path,
) {
    if !has_tool("zig", "version") {
        return;
    }
    let out_wasm = work_dir.join("case.wasm");
    let mut args = vec!["--target", "wasm32-wasip1"];
    args.extend_from_slice(level_args);
    let build = Command::new(prpl_bin())
        .current_dir(work_dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .env("PATH", path_with_local_bin())
        .arg("build")
        .args(&args)
        .args(["-o", out_wasm.to_str().unwrap()])
        .arg(file)
        .output()
        .expect("prpl build wasm32-wasip1");
    assert!(
        build.status.success(),
        "wasm32-wasip1 build failed on {label}:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let bytes = fs::read(&out_wasm).expect("read wasm output");
    assert!(bytes.starts_with(b"\0asm"), "invalid wasm magic on {label}");
    if has_tool("wasmtime", "--version") {
        let exec = Command::new("wasmtime")
            .env("PATH", path_with_local_bin())
            .arg(&out_wasm)
            .output()
            .expect("execute wasmtime");
        assert!(
            exec.status.success(),
            "wasmtime failed on {label}:\n{}",
            String::from_utf8_lossy(&exec.stderr)
        );
        assert_eq!(
            expected_stdout,
            exec.stdout.as_slice(),
            "VM vs Wasmtime mismatch on {label}"
        );
    }
}

fn assert_backend_parity(src: &str, label: &str, work_dir: &Path, check_extra: bool) -> bool {
    let parsed = parse(src, "smith.prpl");
    assert!(
        parsed.diags.is_empty(),
        "{label} parse failed: {:?}",
        parsed.diags
    );
    let checked = check_program(&parsed.program, "smith.prpl");
    assert!(
        checked.diags.is_empty(),
        "{label} check failed: {:?}",
        checked.diags
    );
    let sound = check_soundness_passes(&parsed.program, "smith.prpl");
    assert!(sound.is_empty(), "{label} soundness failed: {sound:?}");

    let vm_out = run_program(
        &parsed.program,
        &VmConfig {
            max_steps: 200_000,
            forbid_io: true,
            ..VmConfig::default()
        },
    );
    assert_eq!(vm_out.exit_code, 0, "VM failed on {label}\n{src}");

    let file = work_dir.join("case.prpl");
    fs::write(&file, src).expect("write case.prpl");
    let level_args: &[&str] = if src.contains("std/mem") || src.contains("defer") {
        &["--level", "2"]
    } else {
        &[]
    };

    let mut c11_dev_args = vec!["--backend", "c11"];
    c11_dev_args.extend_from_slice(level_args);
    let c11_dev = run_build_and_exec(&file, &work_dir.join("bin_c11_o0"), &c11_dev_args, work_dir);
    assert_eq!(
        vm_out.stdout.as_bytes(),
        c11_dev.as_slice(),
        "VM vs C11-dev mismatch on {label}\n{src}"
    );

    let mut c11_rel_args = vec!["--backend", "c11", "--release"];
    c11_rel_args.extend_from_slice(level_args);
    let c11_rel = run_build_and_exec(&file, &work_dir.join("bin_c11_o3"), &c11_rel_args, work_dir);
    assert_eq!(
        vm_out.stdout.as_bytes(),
        c11_rel.as_slice(),
        "VM vs C11-O3 mismatch on {label}\n{src}"
    );

    if check_extra && has_tool("zig", "version") {
        let mut llvm_args = vec!["--backend", "llvm"];
        llvm_args.extend_from_slice(level_args);
        let llvm_out = run_build_and_exec(&file, &work_dir.join("bin_llvm"), &llvm_args, work_dir);
        assert_eq!(
            vm_out.stdout.as_bytes(),
            llvm_out.as_slice(),
            "VM vs LLVM mismatch on {label}\n{src}"
        );
    }

    let mut cranelift_ok = false;
    if check_extra {
        cranelift_ok = check_cranelift_if_supported(
            &file,
            level_args,
            vm_out.stdout.as_bytes(),
            label,
            work_dir,
        );
        check_wasm_if_available(&file, level_args, vm_out.stdout.as_bytes(), label, work_dir);
    }
    cranelift_ok
}

#[test]
fn fuzz_corpus_regression_seeds_match_across_backends() {
    let corpus_dir = repo_root().join("fuzz/corpus");
    let mut seeds: Vec<PathBuf> = fs::read_dir(&corpus_dir)
        .expect("read fuzz/corpus")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("prpl"))
        .collect();
    seeds.sort();
    assert!(
        seeds.len() >= 5,
        "expected >= 5 regression seeds in fuzz/corpus"
    );

    let ws = prpl_test_support::TempWorkspace::new("smith_corpus");
    let mut cranelift_verified = 0usize;
    for seed in seeds {
        let src = fs::read_to_string(&seed).expect("read seed");
        let label = seed.file_name().unwrap().to_string_lossy().to_string();
        if assert_backend_parity(&src, &label, ws.path(), true) {
            cranelift_verified += 1;
        }
    }
    assert!(
        cranelift_verified >= 1,
        "expected at least 1 regression seed to execute and match on Cranelift"
    );
}

#[test]
fn prpl_smith_differential_parity_across_backends() {
    let ws = prpl_test_support::TempWorkspace::new("smith_diff");
    let fuzz_secs: u64 = std::env::var("PRPL_FUZZ_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let start = Instant::now();
    let deadline = (fuzz_secs > 0).then(|| start + Duration::from_secs((fuzz_secs / 2).max(1)));
    let cfg = SmithConfig::default();

    let mut case_idx = 0usize;
    loop {
        let seed = 0xC0FF_EE42u64.wrapping_add(case_idx as u64 * 7919);
        let src = generate_typed_program(seed, &cfg);
        let check_llvm = case_idx < 3;
        assert_backend_parity(
            &src,
            &format!("smith_case_{case_idx}"),
            ws.path(),
            check_llvm,
        );

        case_idx += 1;
        let done = match deadline {
            Some(dl) => case_idx >= 8 && Instant::now() >= dl,
            None => case_idx >= 8,
        };
        if done {
            break;
        }
    }
}

#[test]
fn prpl_smith_delta_shrinker_minimizes_failing_program() {
    let src = "let a = 1\nlet b = 2\nlet trigger = 999\nlet c = 3\nprint(trigger)\n";
    let shrunk = shrink_program(src, |cand| {
        cand.contains("let trigger = 999") && cand.contains("print(trigger)")
    });
    assert_eq!(shrunk, "let trigger = 999\nprint(trigger)\n");
}

#[test]
fn grammar_aware_parser_checker_fuzz_smoke_never_panics() {
    let tokens = [
        "fn", "type", "enum", "let", "mut", "if", "else", "for", "in", "cap", "return", "yield",
        "defer", "as", "or", "is", "test", "prove", "{", "}", "(", ")", "[", "]", ":", "=", "==",
        "+", "-", "*", "/", "=>", "|>", "...", "..", "`hi {x}`", "x", "1", "\"hi\"", "\n", " ",
    ];
    let mut rng = SmithRng::new(0xDEAD_BEEF);
    for _ in 0..200 {
        let len = usize::try_from(rng.range(1, 28)).unwrap_or(5);
        let mut s = String::new();
        for _ in 0..len {
            let idx = usize::try_from(rng.next_u64() % (tokens.len() as u64)).unwrap_or(0);
            s.push_str(tokens[idx]);
            s.push(' ');
        }
        let parsed = parse(&s, "fuzz.prpl");
        let _ = check_program(&parsed.program, "fuzz.prpl");
        let _ = check_soundness_passes(&parsed.program, "fuzz.prpl");
        let _ = check_level_gates(&parsed.program, 3, "fuzz.prpl");
        let _ = check_memory_boundaries(
            &parsed.program,
            &ClusterConfig::default(),
            &BTreeMap::new(),
            "fuzz.prpl",
        );
        let f1 = format_source(&s);
        let f2 = format_source(&f1);
        assert_eq!(f1, f2, "formatter not idempotent on:\n{s}");
    }
}
