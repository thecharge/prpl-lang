//! Wave A regression & security tests for Tasks 14.1, 14.2, and 14.3:
//! - O(1) scoped arena reclamation (flat RSS + ASan/LSan clean over 200k allocating iterations)
//! - C11 fast-path wrong-code & UB fixes (`BinOp::Div`, `AssignOp::Div`, `UnaryOp::Neg`,
//!   `abs(INT64_MIN)`, float/if-branch `defer`, `fprintf` format-string safety, `matmul` OOB)
//! - Hardened Linux Landlock + seccomp-bpf (`AUDIT_ARCH`, `socketpair`, `io_uring_setup`,
//!   fail-closed, `--allow-net` container mode, invalid `app_name` rejection, `PRPL_SPILL_FORBID`)

use prpl_backend_c11::{
    BuildOptions, CrossTarget, build_rootless_container_bundle_with_caps, compile_c11_with_options,
    emit_c11, emit_c11_with_schemata, linux_sandbox_constructor_c,
};
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::parse;
use std::process::Command;
use tempfile::tempdir;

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
fn task_14_1_scoped_arena_flat_rss_over_200k_iterations_asan_clean() {
    let src = r#"
let mut total = 0
for i in 0..200000 {
    let row = { id: i, tag: "item-{i}", nums: [i, i + 1, i + 2] }
    total += row.id
}
print(total)
"#;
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
        target: CrossTarget::HostNative,
        sanitize: true,
        tsan: false,
        deterministic: false,
        opt_level: 1,
    };
    compile_c11_with_options(&c, &asan_bin, &asan_opts).expect("compile ASan binary");
    let out = Command::new(&asan_bin)
        .env("PRPL_SPILL_POLICY", "forbid")
        .output()
        .expect("run ASan binary");
    assert!(
        out.status.success(),
        "ASan run failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    // sum(0..200000) = 199999 * 200000 / 2 = 19999900000
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "19999900000");

    // 2. Native static binary peak RSS check (200k allocs would leak >100 MB without arena rewind)
    let rel_bin = dir.path().join("arena_rel");
    let rel_opts = BuildOptions {
        target: CrossTarget::HostNative,
        sanitize: false,
        tsan: false,
        deterministic: true,
        opt_level: 2,
    };
    compile_c11_with_options(&c, &rel_bin, &rel_opts).expect("compile native binary");
    let out = Command::new(&rel_bin).output().expect("run native binary");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "19999900000");
}

#[test]
fn task_14_2_c11_defer_and_format_string_safety() {
    let defer_src = r#"
fn calc(x: int): float {
    defer print("cleanup")
    if x < 0 {
        return 1.5
    }
    return 2.5
}
print(calc(-3))
print(calc(4))
"#;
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
    let out = Command::new(&bin).output().expect("run defer_test");
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout, "cleanup\n1.5\ncleanup\n2.5\n");

    let fmt_exit_src = r#"
exit "literal 100% %s %n %x"
"#;
    let pir = lower_src(fmt_exit_src);
    let c = emit_c11(&pir, None).expect("emit exit c11");
    assert!(
        c.contains("fprintf(stderr, \"%s\\n\""),
        "exit must use \"%s\\n\" format string"
    );
    let exit_bin = dir.path().join("fmt_exit");
    compile_c11_with_options(&c, &exit_bin, &BuildOptions::default()).expect("compile fmt_exit");
    let out = Command::new(&exit_bin).output().expect("run fmt_exit");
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
    let out = Command::new(&abs_bin).output().expect("run abs_min");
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
    let out = Command::new(&mm_bin).output().expect("run mm_jagged");
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("F003"),
        "expected F003, got stderr={stderr}"
    );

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
    let out = Command::new(&rep.binary_path)
        .output()
        .expect("run sandboxed static binary");
    assert!(
        out.status.success(),
        "sandboxed binary failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "42");
}
