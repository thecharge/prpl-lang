//! E2E tests for `prpl-backend-wasm-lite` executing real `.wasm` binaries in Node.js V8 (`Task 9.5`).

use prpl_backend::BackendAdapter;
use prpl_backend_wasm_lite::{WasmLiteBackend, emit_wasm_bytes};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::process::Command;
use tempfile::tempdir;

fn run_in_node_wasm(wasm_bytes: &[u8]) -> String {
    let dir = tempdir().expect("tmp");
    let wasm_path = dir.path().join("prog.wasm");
    fs::write(&wasm_path, wasm_bytes).expect("write wasm");

    let js = r"
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[1]);
(async () => {
  let mem;
  let out = '';
  const { instance } = await WebAssembly.instantiate(bytes, {
    env: {
      print_i64: (v) => { out += v.toString(); },
      print_str: (ptr, len) => {
        out += Buffer.from(mem.buffer, ptr, len).toString('utf8');
      },
      print_nl: () => { out += '\n'; },
    },
  });
  mem = instance.exports.memory;
  instance.exports.main();
  process.stdout.write(out);
})().catch((e) => { console.error(e); process.exit(1); });
";
    let out = Command::new("node")
        .args(["-e", js, wasm_path.to_str().expect("path")])
        .output()
        .expect("run node");
    assert!(
        out.status.success(),
        "node WebAssembly.instantiate failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf8")
}

#[test]
fn wasm_lite_executes_functions_loops_and_matches_vm_byte_for_byte() {
    let src = r#"
fn square(n: int): int {
    return n * n
}

fn fib(n: int): int {
    if n <= 1 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

let mut sum = 0
for i in 1..6 {
    sum += square(i)
}
assert(sum == 55, "sum of squares")
let f = fib(10)
assert(f == 55, "fib 10")
print("sum={sum} fib={f}")
"#;
    let parsed = parse(src, "demo.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "demo.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let backend = WasmLiteBackend;
    assert_eq!(backend.name(), "wasm-lite");
    let wat = backend.emit(&pir).expect("emit wat");
    assert!(wat.contains("(export \"main\")"));
    assert!(wat.contains("(export \"fib\")"));

    let wasm_bytes = emit_wasm_bytes(&pir).expect("emit wasm binary");
    assert_eq!(&wasm_bytes[..8], b"\0asm\x01\0\0\0");

    let wasm_stdout = run_in_node_wasm(&wasm_bytes);
    let vm_out = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(vm_out.exit_code, 0);
    assert_eq!(wasm_stdout, vm_out.stdout);
    assert_eq!(wasm_stdout, "sum=55 fib=55\n");
}

fn run_in_node_wasm_status(wasm_bytes: &[u8]) -> (bool, String, String) {
    let dir = tempdir().expect("tmp");
    let wasm_path = dir.path().join("prog.wasm");
    fs::write(&wasm_path, wasm_bytes).expect("write wasm");
    let js = r"
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[1]);
(async () => {
  let mem;
  let out = '';
  const { instance } = await WebAssembly.instantiate(bytes, {
    env: {
      print_i64: (v) => { out += v.toString(); },
      print_str: (ptr, len) => { out += Buffer.from(mem.buffer, ptr, len).toString('utf8'); },
      print_nl: () => { out += '\n'; },
    },
  });
  mem = instance.exports.memory;
  instance.exports.main();
  process.stdout.write(out);
})().catch((e) => { console.error(String(e)); process.exit(2); });
";
    let out = Command::new("node")
        .args(["-e", js, wasm_path.to_str().expect("path")])
        .output()
        .expect("run node");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn task_15_4_wasm_lite_short_circuit_scoping_overflow_fuel_and_errors() {
    // 1. Short-circuit `and`/`or` + scoped shadowing + single-pass real WAT instructions
    let src = r#"
let x = 10
if true {
    let x = 99
    assert(x == 99, "inner shadow")
}
assert(x == 10, "outer preserved")
let a = false and (div(1, 0) == 1)
let b = true or (div(1, 0) == 1)
print("ok={x}")
"#;
    let parsed = parse(src, "sc.prpl");
    let checked = check_program(&parsed.program, "sc.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let (wasm, wat) = prpl_backend_wasm_lite::emit_wasm_and_wat(&pir).expect("emit_wasm_and_wat");
    assert!(wat.contains("global.get 0") && wat.contains("if (result i64)"));
    assert_eq!(run_in_node_wasm(&wasm), "ok=10\n");

    // 2. Checked F002 overflow trap on i64::MAX + 1
    let ovf_src = "let m = 9223372036854775807\nlet y = m + 1\nprint(y)\n";
    let p_ovf = parse(ovf_src, "ovf.prpl");
    let ovf_wasm = emit_wasm_bytes(&lower_program(
        &p_ovf.program,
        &check_program(&p_ovf.program, "ovf.prpl"),
    ))
    .expect("emit ovf");
    let (ok_ovf, _, _) = run_in_node_wasm_status(&ovf_wasm);
    assert!(!ok_ovf, "i64::MAX + 1 must trap F002 in wasm-lite");

    // 3. Infinite loop traps F006 via fuel global instead of hanging!
    let inf_src = "for {\n    let k = 1\n}\n";
    let p_inf = parse(inf_src, "inf.prpl");
    let inf_wasm = emit_wasm_bytes(&lower_program(
        &p_inf.program,
        &check_program(&p_inf.program, "inf.prpl"),
    ))
    .expect("emit inf");
    let (ok_inf, _, _) = run_in_node_wasm_status(&inf_wasm);
    assert!(!ok_inf, "infinite loop must trap via fuel global");

    // 4. Unsupported construct returns explicit Err instead of silent i64.const 0
    let unsup_src = "let xs = [1, 2, 3]\nprint(xs)\n";
    let p_unsup = parse(unsup_src, "unsup.prpl");
    let unsup_pir = lower_program(
        &p_unsup.program,
        &check_program(&p_unsup.program, "unsup.prpl"),
    );
    assert!(
        emit_wasm_bytes(&unsup_pir).is_err(),
        "unsupported list literal must fail explicitly"
    );
}
