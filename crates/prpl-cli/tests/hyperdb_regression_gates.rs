//! `HyperDB` v4 compiler/runtime regression gate suite (Task 14.8).
//!
//! Covers typed record `filter().map()` pipelines with captures and nested lambdas,
//! pure pipe fusion, `cap` concurrency bounds, `mem.limit` scopes, native SIMD
//! (`dot_i8`/`matmul`), shared-ABI `prpl_view`/`prpl_status` error rejection,
//! VM vs C11 (`tree` + `slab`) vs LLVM parity, emitted-code and performance
//! receipts, and the zero-test-invocation negative guard.

use prpl_test_support::{ManifestBuilder, TempWorkspace};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;

fn prpl_bin() -> PathBuf {
    let raw = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    PathBuf::from(raw).canonicalize().expect("canonical prpl")
}

fn run_cli(dir: &Path, args: &[&str]) -> Output {
    Command::new(prpl_bin())
        .current_dir(dir)
        .env_remove(prpl_constants::env::SIGNING_KEY)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args(args)
        .output()
        .expect("run prpl cli")
}

fn assert_ok(out: &Output, label: &str) -> String {
    assert!(
        out.status.success(),
        "{label} failed (code {:?}):\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn has_zig() -> bool {
    Command::new("zig")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

struct ParityTimings {
    stdout: String,
    vm_ms: u128,
    c11_tree_ms: u128,
    c11_slab_ms: u128,
    llvm_ms: Option<u128>,
}

fn build_and_run_native(
    dir: &Path,
    out_name: &str,
    build_args: &[&str],
    label: &str,
    expected_stdout: &str,
) -> u128 {
    let bin = dir.join(out_name);
    let mut args = build_args.to_vec();
    let bin_str = bin.to_str().unwrap();
    args.extend(["-o", bin_str]);
    assert_ok(&run_cli(dir, &args), &format!("{label} build"));
    let t = Instant::now();
    let run = Command::new(&bin)
        .current_dir(dir)
        .output()
        .expect("run native");
    let stdout = assert_ok(&run, &format!("{label} run"));
    assert_eq!(stdout, expected_stdout, "{label} parity mismatch");
    t.elapsed().as_millis()
}

fn run_parity_matrix(dir: &Path, file: &str, level: &str) -> ParityTimings {
    let t_vm = Instant::now();
    let vm_out = run_cli(dir, &["run", "--vm", "--level", level, file]);
    let vm_stdout = assert_ok(&vm_out, "vm run");
    let vm_ms = t_vm.elapsed().as_millis();

    let c11_tree_ms = build_and_run_native(
        dir,
        "out_c11_tree",
        &[
            "build",
            "--level",
            level,
            "--backend",
            "c11",
            "--mem-engine",
            "tree",
            file,
        ],
        "c11 tree",
        &vm_stdout,
    );
    let c11_slab_ms = build_and_run_native(
        dir,
        "out_c11_slab",
        &[
            "build",
            "--level",
            level,
            "--backend",
            "c11",
            "--mem-engine",
            "slab",
            file,
        ],
        "c11 slab",
        &vm_stdout,
    );
    let llvm_ms = has_zig().then(|| {
        build_and_run_native(
            dir,
            "out_llvm",
            &["build", "--level", level, "--backend", "llvm", file],
            "llvm",
            &vm_stdout,
        )
    });

    ParityTimings {
        stdout: vm_stdout,
        vm_ms,
        c11_tree_ms,
        c11_slab_ms,
        llvm_ms,
    }
}

fn record_pipeline_source() -> String {
    [
        "type Row = { id: int, live: bool, degree: int }",
        "@pure fn bump(x: int, factor: int): int { return x * factor + 1 }",
        "let minimum = 3",
        "let factor = 2",
        "let rows: Row[] = [",
        "    { id: 10, live: true, degree: 5 },",
        "    { id: 20, live: false, degree: 9 },",
        "    { id: 30, live: true, degree: 2 },",
        "    { id: 40, live: true, degree: 4 }",
        "]",
        "let offset = 7",
        "let adjust = (base: int) => (v: int) => base + v + offset",
        "let scorer = adjust(100)",
        "let fused = rows.filter(r => r.live && r.degree >= minimum).map(r => scorer(bump(r.id, factor)))",
        "let piped = [1, 2, 3, 4, 5, 6].filter(x => x % 2 == 0).map(x => bump(x, 3))",
        "print(fused)",
        "print(piped)",
    ]
    .join("\n")
}

#[test]
fn hyperdb_typed_record_pipeline_and_pure_fusion_parity() {
    let work = TempWorkspace::new("hyperdb-record-fusion");
    work.write_manifest(&ManifestBuilder::new("hyperdb_fusion", "0.1.0").level(2));
    std::fs::write(work.path().join("main.prpl"), record_pipeline_source()).expect("write main");
    let timings = run_parity_matrix(work.path(), "main.prpl", "2");
    assert_eq!(timings.stdout, "[128, 188]\n[7, 13, 19]\n");
}

#[test]
fn hyperdb_cap_concurrency_and_mem_limit_scopes_parity() {
    let work = TempWorkspace::new("hyperdb-cap-mem");
    work.write_manifest(&ManifestBuilder::new("hyperdb_cap_mem", "0.1.0").level(2));
    let src = [
        "use `std/mem`",
        "fn make_slice(n: int): int[] {",
        "    return for i in 0..n { yield i * 3 }",
        "}",
        "let par = for i in 0..256 cap 4 { yield (i * i) % 97 }",
        "let seq = for i in 0..256 cap 1 { yield (i * i) % 97 }",
        "print(sum(par) == sum(seq))",
        "print(sum(par))",
        "let ok_len = mem.limit(16_000, () => len(make_slice(16))) or -1",
        "print(ok_len)",
        "let oom = mem.limit(1_000, () => len(make_slice(500)))",
        "if oom is MemoryError.Full(needed, limit) {",
        "    print(`oom:{needed > 0}:{limit}`)",
        "}",
    ]
    .join("\n");
    std::fs::write(work.path().join("main.prpl"), src).expect("write main");
    let timings = run_parity_matrix(work.path(), "main.prpl", "2");
    assert_eq!(timings.stdout, "true\n12347\n16\noom:true:1000\n");
}

#[test]
fn hyperdb_native_simd_dot_i8_and_matmul_parity() {
    let work = TempWorkspace::new("hyperdb-simd");
    work.write_manifest(&ManifestBuilder::new("hyperdb_simd", "0.1.0").level(2));
    let src = [
        "let a = [-12, 7, 15, -4, 9, -8, 3, 11]",
        "let b = [5, -6, 2, 10, -3, 4, 8, -1]",
        "print(dot_i8(a, b))",
        "let m1 = [[1, 2, 3], [4, 5, 6]]",
        "let m2 = [[7, 8], [9, 10], [11, 12]]",
        "print(matmul(m1, m2))",
    ]
    .join("\n");
    std::fs::write(work.path().join("main.prpl"), src).expect("write main");
    let timings = run_parity_matrix(work.path(), "main.prpl", "2");
    assert_eq!(timings.stdout, "-158\n[[58.0, 64.0], [139.0, 154.0]]\n");
}

fn shared_ffi_harness_c() -> &'static str {
    r#"
#include "hyperdb_abi.h"
#include <assert.h>
#include <limits.h>
#include <stdio.h>

static prpl_view mk(uint32_t kind, uint32_t own, uint32_t align, void *base,
                    uint64_t bytes, uint64_t count, int64_t stride) {
    prpl_view v = {PRPL_VIEW_ABI_VERSION, kind, own, align, 0, bytes, 0, count, stride, base};
    return v;
}

int main(void) {
    int8_t a8[4] = {2, -3, 4, -5};
    int8_t b8[4] = {10, 20, -2, -4};
    prpl_view va8 = mk(PRPL_VIEW_I8, PRPL_OWN_BORROW_RO, 1, a8, sizeof(a8), 4, 1);
    prpl_view vb8 = mk(PRPL_VIEW_I8, PRPL_OWN_BORROW_RO, 1, b8, sizeof(b8), 4, 1);
    int64_t dot = 0;
    assert(sq8_dot(&va8, &vb8, &dot) == PRPL_V1_OK);
    assert(dot == (2 * 10) + (-3 * 20) + (4 * -2) + (-5 * -4));

    int64_t x[4] = {1, 2, 3, 4};
    int64_t y[4] = {10, 20, 30, 40};
    int64_t out[4] = {0, 0, 0, 0};
    prpl_view vx = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, x, sizeof(x), 4, 8);
    prpl_view vy = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, y, sizeof(y), 4, 8);
    prpl_view vo = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RW, 8, out, sizeof(out), 4, 8);
    uint64_t out_len = 0;
    assert(vec_add(&vx, &vy, &vo, &out_len) == PRPL_V1_OK);
    assert(out_len == 4 && out[0] == 11 && out[3] == 44);

    prpl_view bad_ver = vx;
    bad_ver.version = 999;
    assert(sq8_dot(&bad_ver, &vy, &dot) == PRPL_V1_VERSION);

    prpl_view bad_own = mk(PRPL_VIEW_I64, 0, 8, x, sizeof(x), 4, 8);
    assert(sq8_dot(&bad_own, &vy, &dot) == PRPL_V1_OWNERSHIP);

    prpl_view ro_out = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, out, sizeof(out), 4, 8);
    assert(vec_add(&vx, &vy, &ro_out, &out_len) == PRPL_V1_OWNERSHIP);

    prpl_view bad_align = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 4, x, sizeof(x), 4, 8);
    assert(sq8_dot(&bad_align, &vy, &dot) == PRPL_V1_ALIGNMENT);

    prpl_view bad_stride = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RO, 8, x, sizeof(x), 4, 4);
    assert(sq8_dot(&bad_stride, &vy, &dot) == PRPL_V1_BOUNDS);

    prpl_view alias_out = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RW, 8, x, sizeof(x), 4, 8);
    assert(vec_add(&vx, &vy, &alias_out, &out_len) == PRPL_V1_ALIAS);

    prpl_view small_out = mk(PRPL_VIEW_I64, PRPL_OWN_BORROW_RW, 8, out, 16, 2, 8);
    assert(vec_add(&vx, &vy, &small_out, &out_len) == PRPL_V1_CAPACITY);

    puts("hyperdb_ffi_ok");
    return 0;
}
"#
}

#[test]
fn hyperdb_shared_ffi_prpl_view_and_status_rejection() {
    let work = TempWorkspace::new("hyperdb-ffi-abi");
    let src = [
        "export fn sq8_dot(a: int[], b: int[]): int { return dot_i8(a, b) }",
        "export fn vec_add(a: int[], b: int[]): int[] {",
        "    return for i in 0..len(a) { yield a[i] + b[i] }",
        "}",
    ]
    .join("\n");
    let src_path = work.path().join("hyperdb_abi.prpl");
    let lib_path = work.path().join("libhyperdb_abi.so");
    std::fs::write(&src_path, src).expect("write abi prpl");

    let build = run_cli(
        work.path(),
        &[
            "build",
            "--shared",
            "--level",
            "2",
            src_path.to_str().unwrap(),
            "-o",
            lib_path.to_str().unwrap(),
        ],
    );
    assert_ok(&build, "build --shared hyperdb_abi");
    assert!(lib_path.is_file(), "shared library missing");
    assert!(
        work.path().join("hyperdb_abi.h").is_file(),
        "header missing"
    );

    let c_main = work.path().join("harness.c");
    let c_bin = work.path().join("harness");
    std::fs::write(&c_main, shared_ffi_harness_c()).expect("write harness.c");
    let cc = Command::new("cc")
        .current_dir(work.path())
        .arg(&c_main)
        .arg(&lib_path)
        .arg(format!("-Wl,-rpath,{}", work.path().display()))
        .arg("-o")
        .arg(&c_bin)
        .output()
        .expect("compile ffi harness");
    assert_ok(&cc, "compile ffi harness");

    let run = Command::new(&c_bin)
        .current_dir(work.path())
        .output()
        .expect("run ffi harness");
    assert_eq!(assert_ok(&run, "run ffi harness").trim(), "hyperdb_ffi_ok");
}

#[test]
fn hyperdb_emitted_code_and_performance_receipts() {
    let work = TempWorkspace::new("hyperdb-receipts");
    work.write_manifest(&ManifestBuilder::new("hyperdb_receipts", "0.1.0").level(2));
    std::fs::write(work.path().join("main.prpl"), record_pipeline_source()).expect("write main");

    let emit_out = run_cli(
        work.path(),
        &["build", "--level", "2", "--emit-c", "main.prpl"],
    );
    let emitted_c = assert_ok(&emit_out, "emit-c");
    assert!(emitted_c.len() > 256, "emitted C unexpectedly tiny");
    assert!(
        emitted_c.contains("int main("),
        "emitted C missing main entry point"
    );

    let timings = run_parity_matrix(work.path(), "main.prpl", "2");
    assert_eq!(timings.stdout, "[128, 188]\n[7, 13, 19]\n");

    let receipt = json!({
        "suite": "hyperdb_v4_regression_gates",
        "emitted_c_bytes": emitted_c.len(),
        "parity_ok": true,
        "executed_tests": 1,
        "vm_ms": timings.vm_ms,
        "c11_tree_ms": timings.c11_tree_ms,
        "c11_slab_ms": timings.c11_slab_ms,
        "llvm_ms": timings.llvm_ms,
    });
    let receipt_path = work.path().join("hyperdb_receipt.json");
    std::fs::write(
        &receipt_path,
        serde_json::to_string_pretty(&receipt).unwrap(),
    )
    .expect("write receipt");
    let parsed: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&receipt_path).unwrap())
            .expect("parse receipt");
    assert_eq!(parsed["parity_ok"], json!(true));
    assert!(parsed["emitted_c_bytes"].as_u64().unwrap_or(0) > 256);
    assert!(parsed["executed_tests"].as_u64().unwrap_or(0) >= 1);
}

#[test]
fn hyperdb_zero_test_invocation_fails_closed() {
    let work = TempWorkspace::new("hyperdb-zero-tests");
    work.write_manifest(&ManifestBuilder::new("hyperdb_zero", "0.1.0").level(2));
    let src = [
        "test `sanity` {",
        "    assert(1 + 1 == 2, `math holds`)",
        "}",
    ]
    .join("\n");
    std::fs::write(work.path().join("main.prpl"), src).expect("write main");

    let positive = run_cli(work.path(), &["test", "--vm", "main.prpl"]);
    assert_ok(&positive, "positive prpl test");

    let zero_run = run_cli(
        work.path(),
        &[
            "test",
            "--vm",
            "--filter",
            "__hyperdb_nonexistent_filter__",
            "main.prpl",
        ],
    );
    assert!(
        !zero_run.status.success(),
        "0 executed tests MUST fail closed, got status {:?}",
        zero_run.status.code()
    );
}
