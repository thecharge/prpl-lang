//! Regression tests proving functions referencing module-level named constants
//! (scalars and `i8[]`/`int[]`/`float[]` tables) compile to unboxed native C11
//! (`prpl_ufn_*`) with `.rodata` tables and zero silent boxed fallback.

use prpl_backend_c11::{
    BuildOptions, compile_c11_to_binary, compile_units, emit_c11, emit_native_units,
};
use prpl_check::check_program;
use prpl_pir::{PassTracer, lower_program};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use std::time::Instant;

fn lower_src(src: &str, name: &str) -> (prpl_syntax::ast::Program, prpl_pir::PirModule) {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(
        checked.diags.iter().all(|d| !d.code.starts_with('E')),
        "{name}: {:?}",
        checked.diags
    );
    let pir = lower_program(&parsed.program, &checked);
    (parsed.program, pir)
}

fn run_vm(src: &str, name: &str) -> (bool, String) {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let res = run_program(&parsed.program, &VmConfig::default());
    (
        res.fault.is_none() && res.exit_code == 0,
        res.stdout.trim().to_owned(),
    )
}

fn run_c11(src: &str, name: &str, prefix: &str) -> (bool, String, String, std::time::Duration) {
    let (_, pir) = lower_src(src, name);
    let c = format!("{prefix}{}", emit_c11(&pir, None).expect("emit_c11"));
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("bin");
    compile_c11_to_binary(&c, &bin).expect("compile_c11_to_binary");
    let start = Instant::now();
    let out = Command::new(&bin).output().expect("run native");
    let elapsed = start.elapsed();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        elapsed,
    )
}

fn assert_unboxed_codegen(c: &str) {
    for fn_name in [
        "scalar_mix",
        "float_mix",
        "text_const_check",
        "sum_weights",
        "sum_big_and_coeffs",
        "helper_sum",
        "pass_table_to_helper",
        "shadow_param",
        "shadow_local",
        "shadow_loop",
    ] {
        assert!(
            c.contains(&format!("prpl_ufn_{fn_name}(")),
            "expected unboxed prpl_ufn_{fn_name}, fell back to boxed!"
        );
    }
    assert!(c.contains("static const int8_t _prpl_uc_i8_WEIGHTS[16]"));
    assert!(c.contains("static const int64_t _prpl_uc_i64_BIG[4]"));
    assert!(c.contains("static const double _prpl_uc_f64_COEFFS[4]"));
    assert!(c.contains("_prpl_uc_i8_WEIGHTS["));
    assert!(c.contains("_prpl_uc_i64_BIG["));
    assert!(c.contains("_prpl_uc_f64_COEFFS["));
    assert!(
        !c.contains("prpl_ufn_bump_counter("),
        "mutable global reader/writer must stay boxed"
    );
}

#[test]
fn named_consts_compile_to_unboxed_native_c11_and_match_vm() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/named_consts_native_parity.prpl"
    ));
    let (_, pir) = lower_src(src, "named_consts_native_parity.prpl");
    let c = emit_c11(&pir, None).expect("emit_c11");
    assert_unboxed_codegen(&c);

    // VM, C11 tree, and C11 slab outputs must be byte-for-byte identical.
    let (vm_ok, vm_out) = run_vm(src, "named_consts_native_parity.prpl");
    assert!(vm_ok, "VM failed");
    let (tree_ok, tree_out, tree_err, _) = run_c11(src, "named_consts_native_parity.prpl", "");
    assert!(tree_ok, "C11 tree failed: {tree_err}");
    let (slab_ok, slab_out, slab_err, _) = run_c11(
        src,
        "named_consts_native_parity.prpl",
        "#define PRPL_MEM_ENGINE_SLAB 1\n",
    );
    assert!(slab_ok, "C11 slab failed: {slab_err}");
    assert_eq!(tree_out, vm_out);
    assert_eq!(slab_out, vm_out);
    // Verify mutable counter actually observed both mutations (10 -> 15 -> 22) and shadowing worked.
    assert!(
        tree_out.ends_with(" 101 22 23 15 22"),
        "unexpected shadowing/mutable output: {tree_out}"
    );
}

#[test]
fn named_consts_separate_units_compile_and_match_vm() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/named_consts_native_parity.prpl"
    ));
    let (_, pir) = lower_src(src, "named_consts_native_parity.prpl");
    let units = emit_native_units(&pir).expect("emit_native_units");
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = dir.path().join("units_bin");
    let mut tracer = PassTracer::default();
    compile_units(&units, &bin, &BuildOptions::default(), &mut tracer).expect("compile_units");
    let out = Command::new(&bin).output().expect("run units_bin");
    assert!(
        out.status.success(),
        "units_bin failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (_, vm_out) = run_vm(src, "named_consts_native_parity.prpl");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), vm_out);
}

#[test]
fn named_consts_oob_index_still_traps_f003() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/named_consts_oob.prpl"
    ));
    let (vm_ok, _) = run_vm(src, "named_consts_oob.prpl");
    assert!(!vm_ok, "VM must fault on OOB const table index");
    let (c_ok, _, c_err, _) = run_c11(src, "named_consts_oob.prpl", "");
    assert!(!c_ok, "C11 must fault on OOB const table index");
    assert!(
        c_err.contains("F003"),
        "C11 must report F003 on OOB const table index, got: {c_err}"
    );
}

#[test]
fn named_consts_hot_loop_runs_native_unboxed_and_fast() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/named_consts_hot_loop.prpl"
    ));
    let (_, pir) = lower_src(src, "named_consts_hot_loop.prpl");
    let c = emit_c11(&pir, None).expect("emit_c11");
    let (_, body) = c
        .split_once("static inline int64_t prpl_ufn_score_hot(int64_t prpl_uv_n) {")
        .expect("score_hot must be emitted as unboxed prpl_ufn_score_hot");
    let (fn_body, _) = body.split_once("\n}\n").expect("end of prpl_ufn_score_hot");
    assert!(
        fn_body.contains("_prpl_uc_i8_WEIGHTS["),
        "hot loop must directly index .rodata i8 table without bounds check:\n{fn_body}"
    );
    assert!(
        !fn_body.contains("prpl_v_"),
        "hot loop must not reference boxed prpl_v_* globals:\n{fn_body}"
    );

    let (ok, out, err, dur) = run_c11(src, "named_consts_hot_loop.prpl", "");
    assert!(ok, "hot loop failed: {err}");
    assert_eq!(out, "31334375000");
    // Boxed fallback took ~430 ms for 50M iters; native unboxed takes ~15-30 ms.
    assert!(
        dur.as_millis() < 250,
        "native unboxed hot loop regressed: {dur:?}"
    );

    // Small-N VM parity check.
    let small_src = src.replace("50000000", "100");
    let (vm_ok, vm_out) = run_vm(&small_src, "named_consts_hot_loop_small.prpl");
    let (c_ok, c_out, _, _) = run_c11(&small_src, "named_consts_hot_loop_small.prpl", "");
    assert!(vm_ok && c_ok);
    assert_eq!(c_out, vm_out);
}
