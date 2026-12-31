//! Wave 5 Agent A integration, sanitizer, scaling, and VM-parity tests
//! covering Tasks 1.31 + 9.4 (`PRPL-12`/`SYS-ABI-01`/`P9`), 1.15, 1.33 (C11), 6.1, and 6.2.

use prpl_backend_c11::emit_c11;
use prpl_backend_c11::shared_abi::{SharedAbiError, emit_shared_c_and_header};
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::fs;
use std::process::Command;
use std::time::Instant;

fn lower_src(src: &str, name: &str) -> PirModule {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    lower_program(&parsed.program, &checked)
}

fn run_vm(src: &str, name: &str) -> String {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let out = run_program(&parsed.program, &VmConfig::default());
    assert!(out.fault.is_none(), "vm fault: {:?}", out.fault);
    out.stdout.trim_end_matches('\n').to_owned()
}

fn compile_and_run_c11(src: &str, name: &str, extra_defines: &[&str]) -> (String, String, u128) {
    let pir = lower_src(src, name);
    let c_src = emit_c11(&pir, None).expect("emit_c11");
    let dir = tempfile::tempdir().expect("tempdir");
    let c_path = dir.path().join("prog.c");
    let bin_path = dir.path().join("prog");
    fs::write(&c_path, &c_src).expect("write c");

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_owned());
    let mut cmd = Command::new(cc);
    cmd.args([
        "-std=c11",
        "-O3",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Wno-unused-variable",
        "-Wno-unused-parameter",
    ]);
    for def in extra_defines {
        cmd.arg(format!("-D{def}"));
    }
    let build = cmd
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .args(["-lm", "-lpthread"])
        .output()
        .expect("compile C11");
    assert!(
        build.status.success(),
        "C11 compile failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );

    let t0 = Instant::now();
    let run = Command::new(&bin_path).output().expect("run C11");
    let elapsed_ms = t0.elapsed().as_millis();
    assert!(
        run.status.success(),
        "C11 run failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8_lossy(&run.stdout)
        .trim_end_matches('\n')
        .to_owned();
    (c_src, stdout, elapsed_ms)
}

const VIEW_CONSUMER_C: &str = r#"
#include "views.h"
#include <assert.h>
#include <limits.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

static prpl_view make_view(uint32_t kind, uint32_t own, uint32_t align, uint64_t epoch,
                           void *base, uint64_t bytes, uint64_t offset, uint64_t count,
                           int64_t stride) {
    prpl_view v = {PRPL_VIEW_ABI_VERSION, kind, own, align, epoch, bytes, offset, count, stride,
                   base};
    return v;
}

static void test_valid_multi_buffer_types(void) {
    int8_t a8[4] = {1, -2, 3, -4};
    int8_t b8[4] = {10, 20, -5, -2};
    prpl_view va8 = make_view(PRPL_VIEW_I8, PRPL_OWN_BORROW_RO, 1, 0, a8, sizeof(a8), 0, 4, 1);
    prpl_view vb8 = make_view(PRPL_VIEW_I8, PRPL_OWN_BORROW_RO, 1, 0, b8, sizeof(b8), 0, 4, 1);
    int64_t dot8 = 0;
    assert(sq8_dot(&va8, &vb8, &dot8) == PRPL_V1_OK);
    assert(dot8 == (1 * 10) + (-2 * 20) + (3 * -5) + (-4 * -2));

    uint32_t au32[3] = {100u, 200u, 300u};
    uint32_t bu32[3] = {2u, 3u, 4u};
    prpl_view vau32 = make_view(PRPL_VIEW_U32, PRPL_OWN_BORROW_RO, 4, 0, au32, sizeof(au32), 0, 3, 4);
    prpl_view vbu32 = make_view(PRPL_VIEW_U32, PRPL_OWN_BORROW_RO, 4, 0, bu32, sizeof(bu32), 0, 3, 4);
    int64_t dot32 = 0;
    assert(sq8_dot(&vau32, &vbu32, &dot32) == PRPL_V1_OK);
    assert(dot32 == 2000);

    int64_t ai64[3] = {10, 20, 30};
    int64_t bi64[3] = {1, 2, 3};
    int64_t oi64[4] = {0, 0, 0, 99};
    prpl_view vai64 = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, ai64, sizeof(ai64), 0, 3, 8);
    prpl_view vbi64 = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, bi64, sizeof(bi64), 0, 3, 8);
    prpl_view voi64 = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RW, 8, 0, oi64, sizeof(oi64), 0, 4, 8);
    uint64_t out_len = 0;
    assert(vec_add_i64(&vai64, &vbi64, &voi64, &out_len) == PRPL_V1_OK);
    assert(out_len == 3 && oi64[0] == 11 && oi64[1] == 22 && oi64[2] == 33 && oi64[3] == 99);

    float fx[3] = {1.0f, 2.0f, 3.0f};
    float fy[3] = {0.5f, 1.5f, 2.5f};
    float fo[3] = {0.0f, 0.0f, 0.0f};
    prpl_view vfx = make_view(PRPL_VIEW_F32, PRPL_OWN_BORROW_RO, 4, 0, fx, sizeof(fx), 0, 3, 4);
    prpl_view vfy = make_view(PRPL_VIEW_F32, PRPL_OWN_BORROW_RO, 4, 0, fy, sizeof(fy), 0, 3, 4);
    prpl_view vfo = make_view(PRPL_VIEW_F32, PRPL_OWN_BORROW_RW, 4, 0, fo, sizeof(fo), 0, 3, 4);
    uint64_t flen = 0;
    assert(saxpy(2.0, &vfx, &vfy, &vfo, &flen) == PRPL_V1_OK);
    assert(flen == 3 && fabsf(fo[0] - 2.5f) < 1e-6f && fabsf(fo[1] - 5.5f) < 1e-6f &&
           fabsf(fo[2] - 8.5f) < 1e-6f);
}

static void test_invalid_layouts_fail_closed(void) {
    int64_t a[4] = {1, 2, 3, 4};
    int64_t b[4] = {5, 6, 7, 8};
    int64_t out[4] = {0};
    int64_t scalar = 0;
    uint64_t out_len = 0;

    prpl_view bad_ver = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, a, sizeof(a), 0, 4, 8);
    bad_ver.version = 99;
    prpl_view good_b = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, b, sizeof(b), 0, 4, 8);
    assert(sq8_dot(&bad_ver, &good_b, &scalar) == PRPL_V1_VERSION);

    prpl_view bad_own = make_view(PRPL_VIEW_I64, 0, 8, 0, a, sizeof(a), 0, 4, 8);
    assert(sq8_dot(&bad_own, &good_b, &scalar) == PRPL_V1_OWNERSHIP);

    prpl_view ro_out = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, out, sizeof(out), 0, 4, 8);
    prpl_view good_a = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, a, sizeof(a), 0, 4, 8);
    assert(vec_add_i64(&good_a, &good_b, &ro_out, &out_len) == PRPL_V1_OWNERSHIP);

    prpl_view bad_align = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 4, 0, a, sizeof(a), 0, 4, 8);
    assert(sq8_dot(&bad_align, &good_b, &scalar) == PRPL_V1_ALIGNMENT);

    prpl_view bad_stride = make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, a, sizeof(a), 0, 4, 4);
    assert(sq8_dot(&bad_stride, &good_b, &scalar) == PRPL_V1_BOUNDS);

    prpl_view min_stride =
        make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, 0, a, sizeof(a), 0, 4, INT64_MIN);
    assert(sq8_dot(&min_stride, &good_b, &scalar) == PRPL_V1_BOUNDS);

    prpl_view alias_out =
        make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RW, 8, 0, a, sizeof(a), 0, 4, 8);
    assert(vec_add_i64(&good_a, &good_b, &alias_out, &out_len) == PRPL_V1_ALIAS);

    prpl_view small_out =
        make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RW, 8, 0, out, 16, 0, 2, 8);
    assert(vec_add_i64(&good_a, &good_b, &small_out, &out_len) == PRPL_V1_CAPACITY);

    prpl_scope_t sc = {0};
    assert(prpl_scope_begin(&sc) == PRPL_V1_OK);
    uint64_t live_epoch = sc.epoch;
    prpl_view scoped_a =
        make_view(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, live_epoch, a, sizeof(a), 0, 4, 8);
    assert(sq8_dot(&scoped_a, &good_b, &scalar) == PRPL_V1_OK);
    assert(prpl_scope_end(&sc) == PRPL_V1_OK);
    assert(sq8_dot(&scoped_a, &good_b, &scalar) == PRPL_V1_EPOCH);
}

static void test_10k_scope_rewinds_zero_leaks(void) {
    int8_t a8[4] = {2, 3, 4, 5};
    int8_t b8[4] = {1, 1, 1, 1};
    int64_t baseline = prpl_live_bytes();
    for (int i = 0; i < 10000; i++) {
        prpl_scope_t sc = {0};
        assert(prpl_scope_begin(&sc) == PRPL_V1_OK);
        prpl_view va =
            make_view(PRPL_VIEW_I8, PRPL_OWN_BORROW_RO, 1, sc.epoch, a8, sizeof(a8), 0, 4, 1);
        prpl_view vb =
            make_view(PRPL_VIEW_I8, PRPL_OWN_BORROW_RO, 1, sc.epoch, b8, sizeof(b8), 0, 4, 1);
        int64_t dot = 0;
        assert(sq8_dot(&va, &vb, &dot) == PRPL_V1_OK);
        assert(dot == 14);
        assert(prpl_scope_end(&sc) == PRPL_V1_OK);
    }
    assert(prpl_live_bytes() == baseline);
}

int main(void) {
    prpl_init();
    test_valid_multi_buffer_types();
    test_invalid_layouts_fail_closed();
    test_10k_scope_rewinds_zero_leaks();
    puts("wave5_shared_views_ok");
    return 0;
}
"#;

#[test]
fn task_1_31_and_9_4_shared_abi_views_rewind_validation_and_diagnostics() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave5_shared_views.prpl"
    ));
    let pir = lower_src(src, "wave5_shared_views.prpl");
    let (c_src, header) =
        emit_shared_c_and_header(&pir, &[], "PRPL_VIEWS_H").expect("emit_shared_c_and_header");

    for decl in [
        "prpl_status sq8_dot(const prpl_view *a, const prpl_view *b, int64_t *out_result);",
        "prpl_status vec_add_i64(const prpl_view *a, const prpl_view *b, prpl_view *out, uint64_t *out_len);",
        "prpl_status saxpy(double alpha, const prpl_view *x, const prpl_view *y, prpl_view *out, uint64_t *out_len);",
    ] {
        assert!(header.contains(decl), "missing header decl: {decl}");
    }

    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("views.h"), &header).expect("write header");
    fs::write(dir.path().join("views.c"), &c_src).expect("write shared c");
    fs::write(dir.path().join("consumer.c"), VIEW_CONSUMER_C).expect("write consumer");

    let mut cmd = Command::new("cc");
    cmd.current_dir(dir.path()).args(["-std=c11", "-O1", "-g"]);
    if cfg!(target_os = "linux") {
        cmd.args([
            "-fsanitize=address,undefined",
            "-fno-sanitize-recover=all",
            "-fno-pie",
            "-no-pie",
        ]);
    }
    let build = cmd
        .args([
            "-I.",
            "views.c",
            "consumer.c",
            "-lm",
            "-pthread",
            "-o",
            "consumer",
        ])
        .output()
        .expect("build consumer");
    assert!(
        build.status.success(),
        "consumer build failed:\n{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(dir.path().join("consumer"))
        .output()
        .expect("run consumer");
    assert!(
        run.status.success(),
        "consumer failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "wave5_shared_views_ok\n"
    );

    let unsupported_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave5_shared_unsupported.prpl"
    ));
    let unsupported_pir = lower_src(unsupported_src, "wave5_shared_unsupported.prpl");
    let err = emit_shared_c_and_header(
        &unsupported_pir,
        &["unsupported_nested".to_owned()],
        "PRPL_BAD_H",
    )
    .expect_err("unsupported export must emit explicit compile-time diagnostic");
    assert!(
        matches!(err, SharedAbiError::UnsupportedExport(_)),
        "unexpected error variant: {err}"
    );
    assert!(
        err.to_string().contains("unsupported_nested"),
        "diagnostic must name unsupported export: {err}"
    );
}

#[test]
fn task_1_15_unboxed_clz_max_log_exp_lowered_and_bit_exact() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave5_unboxed_ops.prpl"
    ));
    let vm_out = run_vm(src, "wave5_unboxed_ops.prpl");
    let (c_src, c11_out, _) = compile_and_run_c11(src, "wave5_unboxed_ops.prpl", &[]);
    assert!(c_src.contains("prpl_ufn_unboxed_clz_max("));
    assert!(c_src.contains("prpl_ufn_unboxed_log_exp("));
    assert!(c_src.contains("prpl_ubits_clz("));
    assert!(c_src.contains("prpl_umax_i64("));
    assert!(c_src.contains("prpl_umax_f64("));
    assert_eq!(c11_out, vm_out);
}

#[test]
fn task_1_33_c11_std_graph_amortized_o1_scaling_and_aliasing_safety() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave5_graph_scaling.prpl"
    ));
    let (c_src, c11_out, elapsed_ms) = compile_and_run_c11(src, "wave5_graph_scaling.prpl", &[]);
    assert!(c_src.contains("pv_graph_add_node_update(prpl_v_g"));
    assert!(c_src.contains("pv_graph_add_edge_update(prpl_v_g"));
    assert_eq!(c11_out, "4000\n4001\n1\n2");
    assert!(
        elapsed_ms < 500,
        "4k-node/edge graph build should be amortized O(1), took {elapsed_ms}ms"
    );
}

#[test]
fn task_6_1_std_bits_hardware_and_swar_bit_exact() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave5_bits_counts.prpl"
    ));
    let vm_out = run_vm(src, "wave5_bits_counts.prpl");
    let (_, hw_out, _) = compile_and_run_c11(src, "wave5_bits_counts.prpl", &[]);
    let (_, swar_out, _) =
        compile_and_run_c11(src, "wave5_bits_counts.prpl", &["PRPL_BITS_FORCE_SWAR"]);
    assert_eq!(hw_out, vm_out);
    assert_eq!(swar_out, vm_out);
}

#[test]
fn task_6_2_eisel_lemire_651_decimal_and_csv_vm_parity() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave5_decimal_and_csv.prpl"
    ));
    let vm_out = run_vm(src, "wave5_decimal_and_csv.prpl");
    let (c_src, c11_out, _) = compile_and_run_c11(src, "wave5_decimal_and_csv.prpl", &[]);
    assert!(c_src.contains("prpl_pow10_table[651]"));
    assert_eq!(c11_out, vm_out);
}
