//! Typed `prpl-smith` differential fuzzer and `fuzz/corpus/` regression replay (`Task 14.2`).
//!
//! Asserts byte-exact stdout parity across `vm`, `c11` (`-O0`, `-O3`, and `ASan+UBSan`),
//! `llvm` (when `zig` is available), `cranelift` (for supported PIR subsets), and
//! `wasm32-wasip1` executed live via host `wasmtime` or the `prpl-ci-toolchain` Docker image.
//! Honors `PRPL_FUZZ_SECONDS` and `PRPL_REQUIRE_WASMTIME=1`.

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
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
enum WasmRunner {
    Host,
    Docker(String),
    Unavailable,
}

#[derive(Debug, Default)]
struct ParitySummary {
    cases: usize,
    c11_san: usize,
    llvm: usize,
    cranelift: usize,
    wasmtime: usize,
}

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

fn require_wasmtime() -> bool {
    std::env::var(prpl_constants::env::REQUIRE_WASMTIME).is_ok_and(|v| v == "1")
}

fn discover_docker_wasmtime_image() -> Option<String> {
    let out = Command::new("docker")
        .args([
            "images",
            "prpl-ci-toolchain",
            "--format",
            "{{.Repository}}:{{.Tag}}",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let tag = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.ends_with(":<none>"))?
        .to_owned();
    let probe = Command::new("docker")
        .args([
            "run",
            "--rm",
            "--network=none",
            &tag,
            "wasmtime",
            "--version",
        ])
        .output()
        .ok()?;
    probe.status.success().then_some(tag)
}

fn wasm_runner() -> &'static WasmRunner {
    static RUNNER: OnceLock<WasmRunner> = OnceLock::new();
    RUNNER.get_or_init(|| {
        if has_tool("wasmtime", "--version") {
            return WasmRunner::Host;
        }
        if let Some(img) = discover_docker_wasmtime_image() {
            return WasmRunner::Docker(img);
        }
        WasmRunner::Unavailable
    })
}

#[cfg(unix)]
fn chmod_world_readable(work_dir: &Path, wasm_path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(work_dir, fs::Permissions::from_mode(0o755))
        .expect("chmod work_dir 0755 for container wasmtime");
    fs::set_permissions(wasm_path, fs::Permissions::from_mode(0o644))
        .expect("chmod wasm file 0644 for container wasmtime");
}

#[cfg(not(unix))]
fn chmod_world_readable(_work_dir: &Path, _wasm_path: &Path) {}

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

fn check_c11_sanitizer(
    file: &Path,
    level_args: &[&str],
    expected_stdout: &[u8],
    label: &str,
    work_dir: &Path,
) -> bool {
    let c_out = work_dir.join("case_san.c");
    let mut emit_args = vec!["build", "--emit-c"];
    emit_args.extend_from_slice(level_args);
    let emit = Command::new(prpl_bin())
        .current_dir(work_dir)
        .env(prpl_constants::env::NO_CACHE, "1")
        .env("PATH", path_with_local_bin())
        .args(&emit_args)
        .args(["-o", c_out.to_str().unwrap()])
        .arg(file)
        .output()
        .expect("prpl build --emit-c");
    assert!(
        emit.status.success(),
        "prpl build --emit-c failed on {label}:\n{}",
        String::from_utf8_lossy(&emit.stderr)
    );
    let sanitizer = repo_root().join("scripts/run_c11_sanitizer.sh");
    let exec = Command::new("bash")
        .current_dir(work_dir)
        .arg(&sanitizer)
        .args([
            "address,undefined",
            "./bin_c11_san",
            "-Wno-unused-function",
            "case_san.c",
        ])
        .output()
        .expect("run c11 ASan+UBSan");
    assert!(
        exec.status.success(),
        "C11 ASan+UBSan failed on {label}:\n{}",
        String::from_utf8_lossy(&exec.stderr)
    );
    assert!(
        exec.stderr.is_empty(),
        "C11 ASan+UBSan emitted stderr on {label}:\n{}",
        String::from_utf8_lossy(&exec.stderr)
    );
    assert_eq!(
        expected_stdout,
        exec.stdout.as_slice(),
        "VM vs C11-ASan+UBSan mismatch on {label}"
    );
    true
}

fn check_cranelift_if_supported(
    file: &Path,
    level_args: &[&str],
    expected_stdout: &[u8],
    label: &str,
    work_dir: &Path,
    must_succeed: bool,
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
            !must_succeed && stderr.contains("cranelift backend does not support"),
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

fn exec_wasm_module(out_wasm: &Path, work_dir: &Path, label: &str) -> Option<Vec<u8>> {
    match wasm_runner() {
        WasmRunner::Host => {
            let exec = Command::new("wasmtime")
                .env("PATH", path_with_local_bin())
                .arg(out_wasm)
                .output()
                .expect("execute host wasmtime");
            assert!(
                exec.status.success(),
                "host wasmtime failed on {label}:\n{}",
                String::from_utf8_lossy(&exec.stderr)
            );
            Some(exec.stdout)
        }
        WasmRunner::Docker(img) => {
            chmod_world_readable(work_dir, out_wasm);
            let mount = format!("{}:{}:ro", work_dir.display(), work_dir.display());
            let exec = Command::new("docker")
                .args([
                    "run",
                    "--rm",
                    "--network=none",
                    "-v",
                    &mount,
                    img,
                    "wasmtime",
                ])
                .arg(out_wasm)
                .output()
                .expect("execute container wasmtime");
            assert!(
                exec.status.success(),
                "docker wasmtime ({img}) failed on {label}:\n{}",
                String::from_utf8_lossy(&exec.stderr)
            );
            Some(exec.stdout)
        }
        WasmRunner::Unavailable => {
            assert!(
                !require_wasmtime(),
                "PRPL_REQUIRE_WASMTIME=1 but neither host wasmtime nor docker prpl-ci-toolchain is available"
            );
            None
        }
    }
}

fn check_wasm_if_available(
    file: &Path,
    level_args: &[&str],
    expected_stdout: &[u8],
    label: &str,
    work_dir: &Path,
) -> bool {
    if !has_tool("zig", "version") {
        assert!(
            !require_wasmtime(),
            "PRPL_REQUIRE_WASMTIME=1 but zig is unavailable to build wasm32-wasip1"
        );
        return false;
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
    if let Some(stdout) = exec_wasm_module(&out_wasm, work_dir, label) {
        assert_eq!(
            expected_stdout,
            stdout.as_slice(),
            "VM vs Wasmtime mismatch on {label}"
        );
        return true;
    }
    false
}

fn check_vm_and_level(src: &str, label: &str) -> (Vec<u8>, &'static [&'static str]) {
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
    let needs_l2 = src.contains("std/mem") || src.contains("defer") || src.contains("check(");
    let level_args: &'static [&'static str] = if needs_l2 { &["--level", "2"] } else { &[] };
    (vm_out.stdout.into_bytes(), level_args)
}

fn assert_backend_parity(
    src: &str,
    label: &str,
    work_dir: &Path,
    require_cranelift: bool,
    summary: &mut ParitySummary,
) {
    let (vm_stdout, level_args) = check_vm_and_level(src, label);
    let file = work_dir.join("case.prpl");
    fs::write(&file, src).expect("write case.prpl");

    let mut c11_dev_args = vec!["--backend", "c11"];
    c11_dev_args.extend_from_slice(level_args);
    let c11_dev = run_build_and_exec(&file, &work_dir.join("bin_c11_o0"), &c11_dev_args, work_dir);
    assert_eq!(
        vm_stdout, c11_dev,
        "VM vs C11-O0 mismatch on {label}\n{src}"
    );

    let mut c11_rel_args = vec!["--backend", "c11", "--release"];
    c11_rel_args.extend_from_slice(level_args);
    let c11_rel = run_build_and_exec(&file, &work_dir.join("bin_c11_o3"), &c11_rel_args, work_dir);
    assert_eq!(
        vm_stdout, c11_rel,
        "VM vs C11-O3 mismatch on {label}\n{src}"
    );

    if check_c11_sanitizer(&file, level_args, &vm_stdout, label, work_dir) {
        summary.c11_san += 1;
    }

    if has_tool("zig", "version") {
        let mut llvm_args = vec!["--backend", "llvm"];
        llvm_args.extend_from_slice(level_args);
        let llvm_out = run_build_and_exec(&file, &work_dir.join("bin_llvm"), &llvm_args, work_dir);
        assert_eq!(vm_stdout, llvm_out, "VM vs LLVM mismatch on {label}\n{src}");
        summary.llvm += 1;
    }

    if check_cranelift_if_supported(
        &file,
        level_args,
        &vm_stdout,
        label,
        work_dir,
        require_cranelift,
    ) {
        summary.cranelift += 1;
    }
    if check_wasm_if_available(&file, level_args, &vm_stdout, label, work_dir) {
        summary.wasmtime += 1;
    }
    summary.cases += 1;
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
        seeds.len() >= 6,
        "expected >= 6 regression seeds in fuzz/corpus"
    );

    let ws = prpl_test_support::TempWorkspace::new("smith_corpus");
    let mut summary = ParitySummary::default();
    for seed in seeds {
        let src = fs::read_to_string(&seed).expect("read seed");
        let label = seed.file_name().unwrap().to_string_lossy().to_string();
        assert_backend_parity(&src, &label, ws.path(), false, &mut summary);
    }
    assert!(
        summary.cranelift >= 1,
        "expected at least 1 regression seed to execute and match on Cranelift"
    );
    if require_wasmtime() {
        assert_eq!(
            summary.wasmtime, summary.cases,
            "expected live wasmtime verification on all corpus seeds"
        );
    }
    eprintln!(
        "corpus parity: cases={} c11_san={} llvm={} cranelift={} wasmtime={}",
        summary.cases, summary.c11_san, summary.llvm, summary.cranelift, summary.wasmtime
    );
}

#[test]
fn prpl_smith_differential_parity_across_backends() {
    let ws = prpl_test_support::TempWorkspace::new("smith_diff");
    let fuzz_secs: u64 = std::env::var(prpl_constants::env::FUZZ_SECONDS)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let start = Instant::now();
    let deadline = (fuzz_secs > 0).then(|| start + Duration::from_secs(fuzz_secs));
    let full_cfg = SmithConfig::default();
    let clif_cfg = SmithConfig::cranelift_subset();
    let mut summary = ParitySummary::default();

    let mut case_idx = 0usize;
    loop {
        let seed = 0xC0FF_EE42u64.wrapping_add(case_idx as u64 * 7919);
        let is_clif_case = case_idx.is_multiple_of(3);
        let cfg = if is_clif_case { &clif_cfg } else { &full_cfg };
        let src = generate_typed_program(seed, cfg);
        assert_backend_parity(
            &src,
            &format!("smith_case_{case_idx}"),
            ws.path(),
            is_clif_case,
            &mut summary,
        );

        case_idx += 1;
        let done = match deadline {
            Some(dl) => case_idx >= 6 && Instant::now() >= dl,
            None => case_idx >= 6,
        };
        if done {
            break;
        }
    }
    assert!(
        summary.cranelift >= 2,
        "expected >= 2 generated programs to match on Cranelift"
    );
    if require_wasmtime() {
        assert_eq!(
            summary.wasmtime, summary.cases,
            "expected live wasmtime verification on all generated programs"
        );
    }
    eprintln!(
        "smith parity: cases={} c11_san={} llvm={} cranelift={} wasmtime={}",
        summary.cases, summary.c11_san, summary.llvm, summary.cranelift, summary.wasmtime
    );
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
