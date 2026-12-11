//! E2E tests for `prpl-backend-llvm`: WASI + Browser WASM (`Task 10.1`)
//! and Tier-2 `-O3` + LTO + SIMD vectorization (`Task 11.3`).

use prpl_backend::BackendAdapter;
use prpl_backend_llvm::{
    LlvmBackend, LlvmOptConfig, WasiCapabilities, WasmTarget, compile_native_o3_simd,
    compile_wasm_via_llvm, emit_llvm_ir,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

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

    // Execute real WASI binary inside Node.js `node:wasi` and check exact parity with `prpl-vm`
    let node_wasi = r"
const fs = require('fs');
const { WASI } = require('node:wasi');
const wasi = new WASI({ version: 'preview1' });
const bytes = fs.readFileSync(process.argv[1]);
(async () => {
  const { instance } = await WebAssembly.instantiate(bytes, wasi.getImportObject());
  wasi.start(instance);
})().catch((e) => { console.error(e); process.exit(1); });
";
    let wasi_run = Command::new("node")
        .args(["-e", node_wasi, wasi_path.to_str().expect("path")])
        .output()
        .expect("run node wasi");
    assert!(
        wasi_run.status.success(),
        "node:wasi failed: {}",
        String::from_utf8_lossy(&wasi_run.stderr)
    );
    let vm_out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(String::from_utf8_lossy(&wasi_run.stdout), vm_out.stdout);
    assert_eq!(vm_out.stdout, "cubes=225\n");

    // Browser freestanding wasm32-unknown-unknown build + V8 instantiation
    let browser_path = dir.path().join("cubes.browser.wasm");
    let br_rep = compile_wasm_via_llvm(
        &pir,
        WasmTarget::BrowserUnknown,
        WasiCapabilities::default(),
        &browser_path,
    )
    .expect("compile browser wasm");
    assert_eq!(br_rep.target, "wasm32-unknown-unknown");
    let node_browser = r"
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[1]);
(async () => {
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const res = instance.exports.prpl_entry(10n);
  process.stdout.write(res.toString());
})().catch((e) => { console.error(e); process.exit(1); });
";
    let br_run = Command::new("node")
        .args(["-e", node_browser, browser_path.to_str().expect("path")])
        .output()
        .expect("run browser wasm");
    assert!(br_run.status.success());
    assert!(!br_run.stdout.is_empty());
}

#[test]
fn llvm_tier2_o3_lto_simd_matches_vm_bit_for_bit() {
    let src = r#"
let mut acc = 0
for i in 1..1001 {
    acc += i * 3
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

    let run = Command::new(&bin_path).output().expect("exec tier2 bin");
    assert!(run.status.success());
    let vm_out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(String::from_utf8_lossy(&run.stdout), vm_out.stdout);
    assert_eq!(vm_out.stdout, "simd_acc=1501500\n");
}
