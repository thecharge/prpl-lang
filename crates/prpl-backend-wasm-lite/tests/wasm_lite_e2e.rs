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
    let (ok, stdout, stderr) = run_in_node_wasm_status(wasm_bytes);
    assert!(ok, "node WebAssembly execution failed: {stderr}");
    stdout
}

#[test]
fn wasm_lite_executes_functions_loops_and_matches_vm_byte_for_byte() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-wasm-lite/wasm_lite_e2e_wasm_lite_executes_functions_loops_and_matches_v.prpl"
    ));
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
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-wasm-lite/wasm_lite_e2e_task_15_4_wasm_lite_short_circuit_scoping_overfl.prpl"
    ));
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

fn lower(source: &str) -> (prpl_syntax::ast::Program, prpl_pir::PirModule) {
    let parsed = parse(source, "probe.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "probe.prpl");
    let module = lower_program(&parsed.program, &checked);
    (parsed.program, module)
}

fn compare(source: &str, expected: &str) {
    let (program, pir) = lower(source);
    let vm = run_program(&program, &VmConfig::default());
    assert_eq!(vm.stdout, expected);
    let wasm = emit_wasm_bytes(&pir).unwrap();
    assert_eq!(run_in_node_wasm(&wasm), expected);
}

#[test]
fn bit_patterns_and_invalid_counts() {
    let source = include_str!("../../../tests/language/bit_patterns.prpl");
    for expr in [
        "1 << 64", "1 >> -1", "1 >>> 65", "x << 8", "y >>> 16", "z >> 32",
    ] {
        let (_, module) = lower(&format!(
            "let x: u8 = 1\nlet y: i16 = -1\nlet z: i32 = 1\nprint({expr})"
        ));
        let (ok, _, err) = run_in_node_wasm_status(&emit_wasm_bytes(&module).unwrap());
        assert!(!ok && err.contains("unreachable"), "{err}");
    }
    compare(source, "8\n-3\n1\n-2\n-9223372036854775808\n0\n");
    compare(
        "let x: u8 = 255\nlet y: i16 = -1\nlet z: i32 = 1\nprint(x << 1)\nprint(y >>> 15)\nprint(z << 31)",
        "254\n1\n-2147483648\n",
    );
}

#[test]
fn closed_range_can_skip_its_maximum_without_wrapping() {
    compare(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-wasm-lite/wasm_lite_e2e_closed_range_can_skip_its_maximum_without_wrappi.prpl"
        )),
        "9223372036854775806\n2\n",
    );
}

#[test]
fn range_skip_advances_and_nested_stop_only_leaves_the_inner_loop() {
    compare(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-wasm-lite/wasm_lite_e2e_range_skip_advances_and_nested_stop_only_leaves_.prpl"
        )),
        "24\n",
    );
    compare(
        "let i = 3\nfor i in i..5 { print(i) }\nprint(i)",
        "3\n4\n3\n",
    );
}

#[test]
fn while_and_forever_respect_conditional_branches() {
    compare(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-wasm-lite/wasm_lite_e2e_while_and_forever_respect_conditional_branches.prpl"
        )),
        "2\n1\n",
    );
}

#[test]
fn booleans_and_shadowed_calls_match_vm_output() {
    compare("print(2 > 1)\nprint(false)", "true\nfalse\n");
    compare(
        "fn div(a: int, b: int): int { return a + b }\nprint(div(8, 2))",
        "10\n",
    );
}

#[test]
fn signed_remainder_and_assertion_traps_are_observable_in_v8() {
    for source in [
        "print(-9223372036854775808 % -1)",
        "print(10 % 0)",
        "print(10 / 0)",
        "assert(false)",
    ] {
        let (_, pir) = lower(source);
        let wasm = emit_wasm_bytes(&pir).unwrap();
        let (ok, _, err) = run_in_node_wasm_status(&wasm);
        assert!(!ok && err.contains("RuntimeError"), "{source}: {err}");
    }
    compare("print(-9 % 4)\nprint(7 % -1)", "-1\n0\n");
}

#[test]
fn unsupported_function_shapes_never_reach_the_encoder() {
    let (_, valid) = lower("fn id(x: int): int { return x }\nprint(id(42))");
    for flag in ["generator", "isolate", "rest", "mut"] {
        let mut pir = valid.clone();
        let f = &mut pir.functions[0];
        match flag {
            "generator" => f.is_generator = true,
            "isolate" => f.is_isolated = true,
            "rest" => f.has_rest_param = true,
            "mut" => f.mut_params = vec![true],
            _ => unreachable!(),
        }
        assert_eq!(
            emit_wasm_bytes(&pir).unwrap_err(),
            "wasm-lite: function 'id' uses unsupported feature (generator/isolate/rest/mut)"
        );
    }
    assert_eq!(run_in_node_wasm(&emit_wasm_bytes(&valid).unwrap()), "42\n");
}

#[test]
fn invalid_loop_jumps_and_references_report_the_original_name() {
    use prpl_pir::{PirExpr, PirStmt};
    for (stmt, error) in [
        (PirStmt::Skip, "wasm-lite: skip outside loop"),
        (PirStmt::Stop, "wasm-lite: stop outside loop"),
        (
            PirStmt::Expr(PirExpr::Var("missing".to_owned(), prpl_check::Ty::Int)),
            "wasm-lite: undefined variable 'missing'",
        ),
    ] {
        let (_, mut pir) = lower("");
        pir.main_stmts.push(stmt);
        assert_eq!(emit_wasm_bytes(&pir).unwrap_err(), error);
    }
    let (_, pir) = lower("div(1)");
    assert_eq!(
        emit_wasm_bytes(&pir).unwrap_err(),
        "wasm-lite: unknown function 'div'"
    );
    compare("print(div(14, 2))", "7\n");
}

#[test]
fn remainder_evaluates_operands_once_in_source_order() {
    compare(
        "fn mark(x: int): int { print(x)\nreturn x }\nprint(mark(11) % mark(4))",
        "11\n4\n3\n",
    );
}

#[test]
fn jumps_in_a_conditional_loop_stay_inside_the_outer_if() {
    compare(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-backend-wasm-lite/wasm_lite_e2e_jumps_in_a_conditional_loop_stay_inside_the_oute.prpl"
        )),
        "1\n3\n7\n9\n",
    );
}

#[test]
fn explicit_entry_runs_once_after_the_top_level_without_host_export_collisions() {
    let source = "fn memory(): int { return 7 }\nfn main() { print(memory()) }\nprint(42)";
    let parsed = parse(source, "entry.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "entry.prpl");
    let module = lower_program(&parsed.program, &checked);
    let bytes = emit_wasm_bytes(&module).expect("compile entry point");
    assert_eq!(run_in_node_wasm(&bytes), "42\n7\n");
}

#[test]
fn conditional_skips_faulting_branches_in_wasm() {
    compare(
        "print(2 > 1 ? 17 : 1 % 0)\nprint(0 > 1 ? 1 % 0 : 32)",
        "17\n32\n",
    );
}

#[test]
fn wasm_lite_emits_distinct_provenance_custom_section_verified_in_node() {
    let (_, pir) = lower("print(42)");
    let bytes = emit_wasm_bytes(&pir).expect("emit wasm-lite");
    assert!(
        bytes.len() < 1024,
        "wasm-lite binary must stay tiny: {} B",
        bytes.len()
    );
    let script = r"
const fs = require('fs');
const bytes = fs.readFileSync(process.argv[1]);
const mod = new WebAssembly.Module(bytes);
const sections = WebAssembly.Module.customSections(mod, 'prpl.backend');
if (sections.length !== 1) process.exit(2);
const tag = Buffer.from(sections[0]).toString('utf8');
process.stdout.write(tag);
";
    let tmp = std::env::temp_dir().join(format!("prpl_wasm_lite_prov_{}.wasm", std::process::id()));
    std::fs::write(&tmp, &bytes).expect("write temp wasm");
    let out = std::process::Command::new("node")
        .args(["-e", script, tmp.to_str().unwrap()])
        .output()
        .expect("run node");
    let _ = std::fs::remove_file(&tmp);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "wasm-lite");
}
