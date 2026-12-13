//! E2E tests for `prpl-backend-llvm`:
//! - WASI (`wasm32-wasip2`) & Browser (`wasm32-unknown-unknown`) targets (`Task 10.1`, `R-BLD-2`)
//! - 100% OS-applicable conformance parity on `wasmtime` / `node:wasi` and browser WASM
//! - Tier-2 `-O3` + LTO + SIMD vectorization (`Task 11.3`)

use prpl_backend::BackendAdapter;
use prpl_backend_llvm::{
    LlvmBackend, LlvmOptConfig, SimdIsa, WasiCapabilities, WasmTarget, audit_wasi_imports,
    compile_native_o3_simd, compile_wasm_via_llvm, emit_llvm_ir, emit_simd_kernel_asm,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_pkg::bundle_package_program_with_registry;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::tempdir;

fn collect_prpl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_prpl_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("prpl") {
            out.push(p);
        }
    }
}

fn parse_header_val(src: &str, key: &str) -> Option<String> {
    let prefix = format!("// {key}:");
    src.lines().find_map(|l| {
        l.trim()
            .strip_prefix(&prefix)
            .map(|rest| rest.trim().to_owned())
    })
}

fn run_node_wasi(wasm_path: &Path, env_pairs: &[(&str, &str)], args: &[String]) -> (bool, String) {
    let script = r"
const fs = require('fs');
const { WASI } = require('node:wasi');
const wasmPath = process.argv[1];
const progArgs = JSON.parse(process.argv[2]);
const envMap = JSON.parse(process.argv[3]);
const wasi = new WASI({
  version: 'preview1',
  args: ['prpl', ...progArgs],
  env: envMap,
});
const bytes = fs.readFileSync(wasmPath);
(async () => {
  const { instance } = await WebAssembly.instantiate(bytes, wasi.getImportObject());
  const code = wasi.start(instance);
  process.exit(typeof code === 'number' ? code : 0);
})().catch((e) => { console.error(e); process.exit(1); });
";
    let args_json = format!(
        "[{}]",
        args.iter()
            .map(|a| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(",")
    );
    let env_json = format!(
        "{{{}}}",
        env_pairs
            .iter()
            .map(|(k, v)| format!("\"{k}\":\"{v}\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    let out = Command::new("node")
        .args([
            "-e",
            script,
            wasm_path.to_str().expect("path"),
            &args_json,
            &env_json,
        ])
        .output()
        .expect("run node:wasi");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn run_browser_wasm(wasm_path: &Path) -> (i32, String) {
    let script = r"
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[1]);
(async () => {
  const { instance } = await WebAssembly.instantiate(bytes, {});
  let rc = 0;
  try {
    rc = instance.exports.prpl_main();
  } catch (_trap) {
    rc = instance.exports.prpl_exit_code ? (instance.exports.prpl_exit_code() || 2) : 2;
  }
  const ptr = instance.exports.prpl_stdout_ptr();
  const len = instance.exports.prpl_stdout_len();
  const out = Buffer.from(instance.exports.memory.buffer, ptr, len).toString('utf8');
  process.stdout.write(out);
  process.exit(rc);
})().catch((e) => { console.error(e); process.exit(1); });
";
    let out = Command::new("node")
        .args(["-e", script, wasm_path.to_str().expect("path")])
        .output()
        .expect("run browser wasm");
    (
        out.status.code().unwrap_or(1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn wasi_capability_policy_blocks_unauthorized_fs_and_net_imports() {
    let imports = vec![
        "wasi_snapshot_preview1::fd_write".to_owned(),
        "wasi_snapshot_preview1::path_open".to_owned(),
        "wasi_snapshot_preview1::fd_prestat_get".to_owned(),
        "wasi_snapshot_preview1::sock_accept".to_owned(),
    ];
    let denied_default =
        audit_wasi_imports(&imports, WasmTarget::WasiP2, WasiCapabilities::default());
    assert_eq!(denied_default.len(), 3);
    assert!(denied_default.iter().any(|s| s.ends_with("path_open")));
    assert!(denied_default.iter().any(|s| s.ends_with("fd_prestat_get")));
    assert!(denied_default.iter().any(|s| s.ends_with("sock_accept")));

    let denied_fs_only = audit_wasi_imports(
        &imports,
        WasmTarget::WasiP2,
        WasiCapabilities::default().allow_fs(),
    );
    assert_eq!(denied_fs_only, vec!["wasi_snapshot_preview1::sock_accept"]);

    let allowed_all = audit_wasi_imports(
        &imports,
        WasmTarget::WasiP2,
        WasiCapabilities::default().allow_fs().allow_net(),
    );
    assert!(allowed_all.is_empty());

    // Browser target must reject ANY import
    let browser_denied = audit_wasi_imports(
        &imports,
        WasmTarget::BrowserUnknown,
        WasiCapabilities::default().allow_fs().allow_net(),
    );
    assert_eq!(browser_denied.len(), imports.len());
}

#[test]
fn llvm_wasi_and_browser_wasm_execute_with_vm_parity() {
    let src = r#"
fn cube(n: int): int {
    return n * n * n
}

let mut sum = 0
for i in 1..6 {
    sum += cube(i)
}
assert(sum == 225, "sum of cubes 1..5 is 225")
print("cubes={sum}")
"#;
    let parsed = parse(src, "cubes.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "cubes.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let ir = emit_llvm_ir(&pir, "wasm32-wasip2").expect("emit llvm ir");
    assert!(ir.contains("wasm32-wasip2"));
    assert!(ir.contains("llvm.loop.vectorize.enable"));
    assert_eq!(LlvmBackend.name(), "llvm");

    let dir = tempdir().expect("tmp");
    let wasi_path = dir.path().join("cubes.wasi.wasm");
    let report = compile_wasm_via_llvm(
        &pir,
        WasmTarget::WasiP2,
        WasiCapabilities::default(),
        &wasi_path,
    )
    .expect("compile wasm32-wasi");
    assert_eq!(report.memory_backend, "tree");
    assert!(report.forbidden_imports.is_empty());
    assert!(report.wasm_bytes > 64);

    let vm_out = run_program(&parsed.program, &VmConfig::default());
    let (ok, wasi_stdout) = run_node_wasi(&wasi_path, &[], &[]);
    assert!(ok);
    assert_eq!(wasi_stdout, vm_out.stdout);
    assert_eq!(vm_out.stdout, "cubes=225\n");

    // Browser freestanding wasm32-unknown-unknown: zero imports, exact stdout parity!
    let browser_path = dir.path().join("cubes.browser.wasm");
    let br_rep = compile_wasm_via_llvm(
        &pir,
        WasmTarget::BrowserUnknown,
        WasiCapabilities::default(),
        &browser_path,
    )
    .expect("compile browser wasm");
    assert_eq!(br_rep.target, "wasm32-unknown-unknown");
    assert!(
        br_rep.imports.is_empty(),
        "browser wasm must have 0 imports"
    );
    let (rc, br_stdout) = run_browser_wasm(&browser_path);
    assert_eq!(rc, 0);
    assert_eq!(br_stdout, vm_out.stdout);
}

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

fn check_browser_wasm_case(
    pir: &prpl_pir::PirModule,
    rel: &str,
    out_path: &Path,
    vm_exit: i32,
    vm_stdout: &str,
) {
    let br_rep = compile_wasm_via_llvm(
        pir,
        WasmTarget::BrowserUnknown,
        WasiCapabilities::default(),
        out_path,
    )
    .unwrap_or_else(|e| panic!("browser wasm compile failed for {rel}: {e}"));
    assert!(br_rep.imports.is_empty());
    let (rc, br_stdout) = run_browser_wasm(out_path);
    assert_eq!(rc == 0, vm_exit == 0, "browser exit mismatch for {rel}");
    assert_eq!(br_stdout, vm_stdout, "browser stdout mismatch for {rel}");
}

fn verify_wasm_case(
    idx: usize,
    path: &Path,
    conf_root: &Path,
    reg_dir: &Path,
    out_dir: &Path,
) -> (usize, usize) {
    let src = fs::read_to_string(path).expect("read case");
    let cmd = parse_header_val(&src, "command").unwrap_or_else(|| "run".to_owned());
    let needs_fs = src.contains("read(")
        || src.contains("write(")
        || src.contains("std/fs")
        || src.contains("csv")
        || src.contains("data.csv");
    if !src.starts_with("// covers:")
        || cmd != "run"
        || parse_header_val(&src, "expect-error").is_some()
        || needs_fs
    {
        return (0, 0);
    }

    let case_dir = path.parent().unwrap_or(Path::new("."));
    let rel = path.strip_prefix(conf_root).unwrap().display().to_string();
    let parsed = parse(&src, &rel);
    assert!(parsed.diags.is_empty(), "{rel}: {:?}", parsed.diags);
    let bundled =
        bundle_package_program_with_registry(&parsed.program, case_dir, Some(path), Some(reg_dir));
    let checked = check_program(&bundled, &rel);
    let pir = lower_program(&bundled, &checked);

    let fail_stage = parse_header_val(&src, "args").and_then(|a| {
        let toks: Vec<&str> = a.split_whitespace().collect();
        toks.windows(2)
            .find_map(|w| (w[0] == "--fail-stage").then(|| w[1].to_owned()))
    });
    let budget = parse_cluster_budget(case_dir);
    let needs_env = fail_stage.is_some() || budget.is_some() || src.contains("env(");

    let mut failed_stages = BTreeSet::new();
    if let Some(ref st) = fail_stage {
        failed_stages.insert(st.clone());
    }
    let vm_out = run_program(
        &parsed.program,
        &VmConfig {
            base_dir: case_dir.to_path_buf(),
            registry_dir: Some(reg_dir.to_path_buf()),
            global_mem_budget: budget,
            failed_stages,
            ..VmConfig::default()
        },
    );

    let wasi_path = out_dir.join(format!("c{idx}.wasi.wasm"));
    let rep = compile_wasm_via_llvm(
        &pir,
        WasmTarget::WasiP2,
        WasiCapabilities::default(),
        &wasi_path,
    )
    .unwrap_or_else(|e| panic!("wasi compile failed for {rel}: {e}"));
    assert_eq!(rep.memory_backend, "tree");
    assert!(rep.forbidden_imports.is_empty());

    let mut env_pairs: Vec<(String, String)> = Vec::new();
    if let Some(ref fs_val) = fail_stage {
        env_pairs.push(("PRPL_FAIL_STAGE".to_owned(), fs_val.clone()));
    }
    if let Some(b) = budget {
        env_pairs.push(("PRPL_MEM_BUDGET".to_owned(), b.to_string()));
    }
    let env_refs: Vec<(&str, &str)> = env_pairs
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let (ok, wasi_stdout) = run_node_wasi(&wasi_path, &env_refs, &[]);
    assert_eq!(ok, vm_out.exit_code == 0, "WASI exit mismatch for {rel}");
    assert_eq!(wasi_stdout, vm_out.stdout, "WASI stdout mismatch for {rel}");

    if needs_env {
        return (1, 0);
    }
    let br_path = out_dir.join(format!("c{idx}.browser.wasm"));
    check_browser_wasm_case(&pir, &rel, &br_path, vm_out.exit_code, &vm_out.stdout);
    (1, 1)
}

#[test]
fn task_10_1_all_os_applicable_conformance_cases_match_vm_on_wasi_and_browser_wasm() {
    let conf_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../prototype/PRPL-Draft-6-E2E-v7/PRPL/conformance")
        .canonicalize()
        .expect("conformance dir");
    let reg_dir = conf_root.join("registry");
    let mut all_files = Vec::new();
    collect_prpl_files(&conf_root.join("cases"), &mut all_files);
    collect_prpl_files(&conf_root.join("pkgs"), &mut all_files);

    let dir = tempdir().expect("tmp");
    let (mut checked_wasi, mut checked_browser) = (0usize, 0usize);
    for (idx, path) in all_files.iter().enumerate() {
        let (w, b) = verify_wasm_case(idx, path, &conf_root, &reg_dir, dir.path());
        checked_wasi += w;
        checked_browser += b;
    }

    assert!(
        checked_wasi >= 50,
        "expected >=50 OS-applicable WASI conformance cases verified, got {checked_wasi}"
    );
    assert!(
        checked_browser >= 45,
        "expected >=45 zero-import browser WASM conformance cases verified, got {checked_browser}"
    );
    println!(
        "Verified {checked_wasi} WASI + {checked_browser} zero-import Browser WASM conformance cases with 100% VM parity."
    );
}

#[test]
fn llvm_tier2_o3_lto_simd_matches_vm_bit_for_bit() {
    let src = r#"
let mut acc = 0
for i in 1..20001 {
    acc += i * 3 + 1
}
print("simd_acc={acc}")
"#;
    let parsed = parse(src, "simd.prpl");
    let checked = check_program(&parsed.program, "simd.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let dir = tempdir().expect("tmp");
    let bin_path = dir.path().join("simd_bin");
    let rep = compile_native_o3_simd(&pir, &bin_path, &LlvmOptConfig::default())
        .expect("compile tier2 -O3 -flto");
    assert!(rep.flags.iter().any(|f| f == "-O3"));
    assert!(rep.flags.iter().any(|f| f == "-flto"));
    assert!(rep.flags.iter().any(|f| f == "-fvectorize"));

    let t_vm = std::time::Instant::now();
    let vm_out = run_program(&parsed.program, &VmConfig::default());
    let vm_us = t_vm.elapsed().as_micros().max(1);

    let t_bin = std::time::Instant::now();
    let run = Command::new(&bin_path).output().expect("exec tier2 bin");
    let bin_us = t_bin.elapsed().as_micros().max(1);
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), vm_out.stdout);
    assert_eq!(vm_out.stdout, "simd_acc=600050000\n");
    assert!(
        vm_us > bin_us,
        "expected Tier-2 -O3 native binary ({bin_us} us) to beat Tier-0 VM ({vm_us} us)"
    );

    // Pure cap float reduction (`con_sum_determinism.prpl`) bit-identical under -O3 + LTO + SIMD
    let cap_src = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../prototype/PRPL-Draft-6-E2E-v7/PRPL/conformance/cases/con_sum_determinism.prpl",
    ))
    .expect("read con_sum_determinism");
    let cap_parsed = parse(&cap_src, "con_sum_determinism.prpl");
    let cap_chk = check_program(&cap_parsed.program, "con_sum_determinism.prpl");
    let cap_pir = lower_program(&cap_parsed.program, &cap_chk);
    let cap_bin = dir.path().join("cap_simd_bin");
    compile_native_o3_simd(&cap_pir, &cap_bin, &LlvmOptConfig::default()).expect("compile cap");
    let cap_run = Command::new(&cap_bin).output().expect("exec cap");
    let cap_vm = run_program(&cap_parsed.program, &VmConfig::default());
    assert!(cap_run.status.success());
    assert_eq!(String::from_utf8_lossy(&cap_run.stdout), cap_vm.stdout);

    // Verify real AVX-512, ARM NEON, and ARM SVE vector instructions in emitted assembly
    let avx_asm = emit_simd_kernel_asm(SimdIsa::Avx512, dir.path()).expect("avx512 asm");
    assert!(
        avx_asm.contains("zmm") || avx_asm.contains("vfmadd"),
        "expected AVX-512 vector instructions"
    );
    let neon_asm = emit_simd_kernel_asm(SimdIsa::ArmNeon, dir.path()).expect("neon asm");
    assert!(
        neon_asm.contains(".2d") && neon_asm.contains("fmla"),
        "expected ARM64 NEON vector instructions"
    );
    let sve_asm = emit_simd_kernel_asm(SimdIsa::ArmSve, dir.path()).expect("sve asm");
    assert!(
        sve_asm.contains("z0.d") && sve_asm.contains("ld1d"),
        "expected ARM64 SVE vector instructions"
    );
}

#[test]
fn task_15_3_browser_wasm_realloc_repeat_run_and_trap() {
    let src = r#"
let mut xs = [1]
for i in 2..25 {
    xs = xs.push(i)
}
print("n={xs.len} s={xs.sum()}")
"#;
    let parsed = parse(src, "br_realloc.prpl");
    let checked = check_program(&parsed.program, "br_realloc.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let dir = tempdir().expect("tmp");
    let wasm_path = dir.path().join("br_realloc.wasm");
    let rep = compile_wasm_via_llvm(
        &pir,
        WasmTarget::BrowserUnknown,
        WasiCapabilities::default(),
        &wasm_path,
    )
    .expect("compile browser realloc wasm");
    assert!(rep.imports.is_empty());

    // Invoke prpl_main() 3 times in a single WebAssembly instance to verify repeat-run reset & 32-bit realloc!
    let script = r"
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[1]);
(async () => {
  const { instance } = await WebAssembly.instantiate(bytes, {});
  for (let i = 0; i < 3; ++i) {
    const rc = instance.exports.prpl_main();
    if (rc !== 0) process.exit(10 + i);
    const out = Buffer.from(
      instance.exports.memory.buffer,
      instance.exports.prpl_stdout_ptr(),
      instance.exports.prpl_stdout_len(),
    ).toString('utf8').trim();
    if (out !== 'n=24 s=300') { console.error('mismatch:', out); process.exit(20 + i); }
  }
  console.log('WASM_REPEAT_REALLOC_OK');
})().catch((e) => { console.error(e); process.exit(1); });
";
    let out = Command::new("node")
        .args(["-e", script, wasm_path.to_str().expect("path")])
        .output()
        .expect("run node");
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "WASM_REPEAT_REALLOC_OK"
    );
}

#[test]
fn tier2_llvm_mem_engine_slab_and_heap_flag_killers() {
    let parsed = prpl_syntax::parse("print(42)\n", "me.prpl");
    let checked = prpl_check::check_program(&parsed.program, "me.prpl");
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    let td = tempfile::tempdir().expect("tempdir");

    for (engine, expected_flag) in [
        (Some("slab".to_owned()), "-DPRPL_MEM_ENGINE_SLAB=1"),
        (Some("heap".to_owned()), "-DPRPL_MEM_ENGINE_HEAP=1"),
        (None, "-DPRPL_MEM_ENGINE_TREE=1"),
    ] {
        let bin = td
            .path()
            .join(format!("bin_{}", engine.as_deref().unwrap_or("tree")));
        let opts = prpl_backend_llvm::LlvmOptConfig {
            opt_level_3: false,
            lto: false,
            simd_vectorize: false,
            mem_engine: engine,
            ..prpl_backend_llvm::LlvmOptConfig::default()
        };
        let rep = prpl_backend_llvm::compile_native_o3_simd(&pir, &bin, &opts)
            .expect("compile native tier2");
        assert!(
            rep.flags.iter().any(|f| f == expected_flag),
            "missing {expected_flag} in {:?}",
            rep.flags
        );
    }
}
