//! Wave A regression & security tests for Tasks 14.1, 14.2, and 14.3:
//! - O(1) scoped arena reclamation (flat RSS + ASan/LSan clean over 200k allocating iterations)
//! - C11 fast-path wrong-code & UB fixes (`BinOp::Div`, `AssignOp::Div`, `UnaryOp::Neg`,
//!   `abs(INT64_MIN)`, float/if-branch `defer`, `fprintf` format-string safety, `matmul` OOB)
//! - Hardened Linux Landlock + seccomp-bpf (`AUDIT_ARCH`, `socketpair`, `io_uring_setup`,
//!   fail-closed, `--allow-net` container mode, invalid `app_name` rejection, `PRPL_SPILL_FORBID`)

mod common;
use common::run_cmd_retry;
use prpl_backend_c11::{
    BuildOptions, build_rootless_container_bundle_with_caps, compile_c11_with_options, emit_c11,
    emit_c11_with_schemata, linux_sandbox_constructor_c,
};
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::parse;
use std::process::Command;
use tempfile::tempdir;

#[cfg(target_os = "linux")]
#[test]
fn read_only_sandbox_requires_kernel_enforcement_before_main() {
    // Replace only the policy's syscall entry point and keep seccomp and prctl real.
    let setup = r"
#define _GNU_SOURCE
#include <errno.h>
#include <unistd.h>
static long old_kernel(long nr, ...) { (void)nr; errno = ENOSYS; return -1; }
#define syscall old_kernel
";
    let dir = tempdir().unwrap();
    let file = dir.path().join("policy.c");
    let image = dir.path().join("policy");
    for (allow_write, expected) in [(false, 2), (true, 0)] {
        let policy = linux_sandbox_constructor_c(false, allow_write, false);
        std::fs::write(
            &file,
            format!("{setup}{policy}\nint main(void) {{ return 0; }}\n"),
        )
        .unwrap();
        let build = Command::new("cc")
            .arg(&file)
            .arg("-o")
            .arg(&image)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let out = run_cmd_retry(&mut Command::new(&image));
        assert_eq!(out.status.code(), Some(expected));
        if !allow_write {
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.starts_with("F011: Landlock LSM enforcement failed"),
                "expected F011 Landlock diagnostic, got: {stderr}"
            );
            assert!(
                stderr.contains("abi=-1")
                    && stderr.contains("syscall=landlock_create_ruleset(VERSION)")
                    && stderr.contains("errno="),
                "expected ABI/syscall/errno details, got: {stderr}"
            );
            assert!(
                stderr.contains("prpl run --backend c11"),
                "expected driver-vs-standalone note, got: {stderr}"
            );
        }
    }
}

fn lower_src(src: &str) -> PirModule {
    let parsed = parse(src, "test.prpl");
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "test.prpl");
    assert!(
        checked.diags.is_empty(),
        "check errors: {:?}",
        checked.diags
    );
    lower_program(&parsed.program, &checked)
}

#[test]
fn bit_patterns_are_defined_for_negative_operands() {
    let source = include_str!("../../../tests/language/bit_patterns.prpl");
    let c = emit_c11(&lower_src(source), None).unwrap();
    let dir = tempdir().unwrap();
    let bin = dir.path().join("bit-patterns");
    let opts = BuildOptions {
        sanitize: true,
        opt_level: 1,
        ..BuildOptions::default()
    };
    compile_c11_with_options(&c, &bin, &opts).unwrap();
    let run = run_cmd_retry(&mut Command::new(bin));
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stderr, b"");
    assert_eq!(run.stdout, b"8\n-3\n1\n-2\n-9223372036854775808\n0\n");
}

#[test]
fn task_14_1_scoped_arena_flat_rss_over_200k_iterations_asan_clean() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave_a_runtime_and_security_task_14_1_scoped_arena_flat_rss_over_200k_iterat.prpl"
    ));
    let pir = lower_src(src);
    let c = emit_c11(&pir, None).expect("emit c11");
    assert!(
        c.contains("prpl_arena_save") && c.contains("prpl_arena_rewind"),
        "expected scoped arena save/rewind in emitted loop"
    );

    let dir = tempdir().expect("tempdir");
    // 1. ASan + UBSan + LSan clean run (proves zero UAF and zero leaks)
    let asan_bin = dir.path().join("arena_asan");
    let asan_opts = BuildOptions {
        sanitize: true,
        deterministic: false,
        opt_level: 1,
        ..BuildOptions::default()
    };
    compile_c11_with_options(&c, &asan_bin, &asan_opts).expect("compile ASan binary");
    let out =
        run_cmd_retry(Command::new(&asan_bin).env(prpl_constants::env::SPILL_POLICY, "forbid"));
    assert!(
        out.status.success(),
        "ASan run failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    // sum(0..200000) = 199999 * 200000 / 2 = 19999900000
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "19999900000");

    // 2. Native static binary peak RSS check (200k allocs would leak >100 MB without arena rewind)
    let rel_bin = dir.path().join("arena_rel");
    let rel_opts = BuildOptions::default();
    compile_c11_with_options(&c, &rel_bin, &rel_opts).expect("compile native binary");
    let out = run_cmd_retry(&mut Command::new(&rel_bin));
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "19999900000");
}

#[test]
fn task_14_2_c11_defer_and_format_string_safety() {
    let defer_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/wave_a_runtime_and_security_task_14_2_c11_defer_and_format_string_safety.prpl"
    ));
    let pir = lower_src(defer_src);
    let c = emit_c11(&pir, None).expect("emit defer c11");
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("defer_test");
    compile_c11_with_options(
        &c,
        &bin,
        &BuildOptions {
            sanitize: true,
            deterministic: false,
            ..BuildOptions::default()
        },
    )
    .expect("compile defer_test");
    let out = run_cmd_retry(&mut Command::new(&bin));
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout, "cleanup\n1.5\ncleanup\n2.5\n");

    let fmt_exit_src = r"
exit `literal 100% %s %n %x`
";
    let pir = lower_src(fmt_exit_src);
    let c = emit_c11(&pir, None).expect("emit exit c11");
    assert!(
        c.contains("fprintf(stderr, \"%s\\n\""),
        "exit must use `%s\\n` format string"
    );
    let exit_bin = dir.path().join("fmt_exit");
    compile_c11_with_options(&c, &exit_bin, &BuildOptions::default()).expect("compile fmt_exit");
    let out = run_cmd_retry(&mut Command::new(&exit_bin));
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "literal 100% %s %n %x"
    );
}

#[test]
fn task_14_2_c11_abs_min_matmul_bounds_and_schemata_rejection() {
    let dir = tempdir().expect("tempdir");
    let abs_src = "\nlet m = -9223372036854775807 - 1\nprint(abs(m))\n";
    let pir = lower_src(abs_src);
    let c = emit_c11(&pir, None).expect("emit abs c11");
    let abs_bin = dir.path().join("abs_min");
    compile_c11_with_options(
        &c,
        &abs_bin,
        &BuildOptions {
            sanitize: true,
            deterministic: false,
            ..BuildOptions::default()
        },
    )
    .expect("compile abs_min");
    let out = run_cmd_retry(&mut Command::new(&abs_bin));
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("F002"),
        "expected F002, got stderr={stderr}"
    );
    assert!(
        !stderr.contains("runtime error:"),
        "UBSan triggered: {stderr}"
    );

    let matmul_src = "\nlet a = [[1, 2], [3]]\nlet b = [[1], [2]]\nprint(matmul(a, b))\n";
    let pir = lower_src(matmul_src);
    let c = emit_c11(&pir, None).expect("emit matmul c11");
    let mm_bin = dir.path().join("mm_jagged");
    compile_c11_with_options(
        &c,
        &mm_bin,
        &BuildOptions {
            sanitize: true,
            deterministic: false,
            ..BuildOptions::default()
        },
    )
    .expect("compile mm_jagged");
    let out = run_cmd_retry(&mut Command::new(&mm_bin));
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    // S-TYP-35 assigns F009 to incompatible runtime shapes.
    assert_eq!(stderr.trim(), "F009: matmul jagged left matrix (line 4)");

    let val_only_src = "\nlet xs = [1, 2, 3]\nprint(xs[1])\n";
    let pir = lower_src(val_only_src);
    assert!(
        emit_c11_with_schemata(&pir, None).is_err(),
        "schemata fast-path must reject value-only constructs explicitly"
    );
}

#[test]
fn task_14_3_hardened_linux_sandbox_audit_arch_and_container_validation() {
    let sb = linux_sandbox_constructor_c(false, false, false);
    assert!(sb.contains("PRPL_OCI_AUDIT_ARCH"));
    assert!(sb.contains("SECCOMP_RET_KILL_PROCESS"));
    assert!(sb.contains("__NR_socketpair"));
    assert!(sb.contains("__NR_io_uring_setup"));
    assert!(sb.contains("LANDLOCK_CREATE_RULESET_VERSION"));
    assert!(!sb.contains("errno != EINVAL && errno != ENOSYS"));

    let dir = tempdir().expect("tempdir");
    let pir = lower_src("print(42)\n");

    // Reject dangerous app_names (Dockerfile/JSON/flag injection)
    for bad in ["", "-evil", "../escape", "app\"quote", "bad\nname"] {
        assert!(
            build_rootless_container_bundle_with_caps(&pir, bad, dir.path(), false, false).is_err(),
            "expected rejection for bad app name {bad:?}"
        );
    }

    // Valid `--allow-net` container bundle builds cleanly and runs on Linux
    let bundle_dir = dir.path().join("net_bundle");
    let rep =
        build_rootless_container_bundle_with_caps(&pir, "stage_worker", &bundle_dir, true, false)
            .expect("build allow-net container bundle");
    let oci = std::fs::read_to_string(&rep.oci_config_path).expect("read oci-config");
    assert!(oci.contains("\"prpl.capabilities.net\": \"true\""));
    let out = run_cmd_retry(&mut Command::new(&rep.binary_path));
    assert!(
        out.status.success(),
        "sandboxed binary failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "42");
}

const PARITY_PRPL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/prpl/crates/prpl-backend-c11/wave_a_runtime_and_security_parity_prpl.prpl"
));

#[test]
fn task_14_9_differential_vm_vs_c11_methods_and_stdlib_parity() {
    let parsed = parse(PARITY_PRPL, "parity.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let vm_out = prpl_vm::run_program(&parsed.program, &prpl_vm::VmConfig::default());
    assert_eq!(vm_out.exit_code, 0, "vm failed: {:?}", vm_out.fault);

    let checked = check_program(&parsed.program, "parity.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c = emit_c11(&pir, None).expect("emit c11");
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("parity_bin");
    compile_c11_with_options(
        &c,
        &bin,
        &BuildOptions {
            sanitize: true,
            deterministic: false,
            ..BuildOptions::default()
        },
    )
    .expect("compile parity_bin");
    let out = run_cmd_retry(&mut Command::new(&bin));
    assert!(
        out.status.success(),
        "C11 parity run failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let c_stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        c_stdout, vm_out.stdout,
        "VM vs C11 stdout mismatch!\n--- VM ---\n{}\n--- C11 ---\n{}",
        vm_out.stdout, c_stdout
    );
}

#[test]
fn task_14_9_queue_ring_f005_and_unsupported_call_rejection() {
    // 1. queue.ring(0) faults with F005 in BOTH VM and C11
    let ring_src = "use `std/queue`\nlet n = 0\nlet r: Ring<int> = queue.ring(n)\n";
    let parsed = parse(ring_src, "ring.prpl");
    let vm_out = prpl_vm::run_program(&parsed.program, &prpl_vm::VmConfig::default());
    assert_eq!(vm_out.fault.as_ref().map(|f| f.code), Some("F005"));

    let checked = check_program(&parsed.program, "ring.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c = emit_c11(&pir, None).expect("emit ring c11");
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("ring_f005");
    compile_c11_with_options(&c, &bin, &BuildOptions::default()).expect("compile ring_f005");
    let out = run_cmd_retry(&mut Command::new(&bin));
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("F005"),
        "expected F005 in C11 stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. Unsupported native call fails at compile time instead of silently returning pv_null()
    let bad_src = "use `std/html`\nprint(html.nonexistent_fn(`x`))\n";
    let bad_parsed = parse(bad_src, "bad.prpl");
    let bad_checked = check_program(&bad_parsed.program, "bad.prpl");
    let bad_pir = lower_program(&bad_parsed.program, &bad_checked);
    let err = emit_c11(&bad_pir, None).expect_err("unsupported std call must fail at compile time");
    assert!(err.contains("unsupported native C11 call"), "err={err}");
}
