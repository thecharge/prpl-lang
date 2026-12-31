//! Wave 6B integration tests for Tasks 5.2, 6.7, and 1.27:
//! - 5.2: Splitting `TAIL_DATA` & `TIME_DATA` behind actual imports (`>= 40%` size reduction).
//! - 6.7: Zero-PGO hot/cold cluster layout (`cluster_id`, `idiom_mask`, `.text.hot.c*`/`.text.cold`,
//!   `readelf -S` verification, bit-exact parity).
//! - 1.27: Standalone `fs="none"` Landlock enforcement + exact `F011` ABI/syscall/errno diagnostic.

mod common;
use common::run_cmd_retry;
use prpl_backend_c11::{
    BuildOptions, compile_c11_to_binary, compile_c11_with_options, emit_c11,
    linux_sandbox_constructor_c,
};
use prpl_check::check_program;
use prpl_pir::{CompilerMarkers, PirModule, lower_program};
use prpl_syntax::parse;
use std::process::Command;
use tempfile::tempdir;

fn lower_src(src: &str) -> PirModule {
    let parsed = parse(src, "wave6b.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "wave6b.prpl");
    assert!(checked.diags.is_empty(), "check: {:?}", checked.diags);
    lower_program(&parsed.program, &checked)
}

#[test]
fn task_5_2_minimal_program_omits_unused_tail_and_time_runtime() {
    let minimal =
        emit_c11(&lower_src("let xs = [1, 2, 3]\nprint(xs)\n"), None).expect("emit minimal");
    let full_std = emit_c11(
        &lower_src(
            "use `std/time`\nuse `std/iso`\nuse `std/crypto`\nuse `std/pqc`\nuse `std/compress`\nuse `std/ui`\nuse `std/rpc`\nlet xs = [1, 2, 3]\nprint(xs)\n",
        ),
        None,
    )
    .expect("emit full");

    for forbidden in [
        "pv_std_time(",
        "pv_std_iso(",
        "pv_std_pqc(",
        "pv_std_compress(",
        "pv_std_ui(",
        "pv_std_rpc(",
    ] {
        assert!(!minimal.contains(forbidden), "minimal omits {forbidden}");
        assert!(full_std.contains(forbidden), "full includes {forbidden}");
    }

    assert!(
        (full_std.len() - minimal.len()) * 100 >= full_std.len() * 40,
        "expected >= 40% reduction (minimal={} vs full={})",
        minimal.len(),
        full_std.len()
    );

    let dir = tempdir().unwrap();
    let bin = dir.path().join("minimal_bin");
    compile_c11_to_binary(&minimal, &bin).expect("compile minimal");
    let run = run_cmd_retry(&mut Command::new(&bin));
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"[1, 2, 3]\n");
}

#[test]
fn task_6_7_hot_cold_cluster_sections_and_markers() {
    let src = r"
@hot
fn hot_step(x: int): int {
    let mut acc = 0
    for i in 0..x {
        acc += i
    }
    return acc
}

@cold
fn cold_err(code: int): text {
    return `err:` + text(code)
}

let total = hot_step(10)
if total < 0 {
    print(cold_err(total))
} else {
    print(total)
}
";
    let (opt_pir, _) = prpl_opt::optimize_pir(&lower_src(src)).expect("optimize_pir");
    let hot_fn = opt_pir
        .functions
        .iter()
        .find(|f| f.name == "hot_step")
        .unwrap();
    let cold_fn = opt_pir
        .functions
        .iter()
        .find(|f| f.name == "cold_err")
        .unwrap();
    assert!(hot_fn.markers.cluster_id.is_some());
    assert_ne!(hot_fn.markers.idiom_mask & CompilerMarkers::IDIOM_LOOP, 0);
    assert!(cold_fn.markers.cluster_id.is_none());
    assert_ne!(
        cold_fn.markers.idiom_mask & CompilerMarkers::IDIOM_IO_COLD,
        0
    );

    let c = emit_c11(&opt_pir, None).expect("emit_c11");
    assert!(c.contains("__attribute__((section(\".text.hot.c"));
    assert!(c.contains("__attribute__((section(\".text.cold\")))"));

    let dir = tempdir().unwrap();
    let bin = dir.path().join("cluster_bin");
    compile_c11_with_options(
        &c,
        &bin,
        &BuildOptions {
            opt_level: 2,
            ..BuildOptions::default()
        },
    )
    .expect("compile cluster bin");
    let run = run_cmd_retry(&mut Command::new(&bin));
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"45\n");

    #[cfg(target_os = "linux")]
    verify_elf_cluster_sections(dir.path(), &c);
}

#[cfg(target_os = "linux")]
fn verify_elf_cluster_sections(dir: &std::path::Path, c: &str) {
    let c_file = dir.join("cluster_obj.c");
    let o_file = dir.join("cluster_obj.o");
    std::fs::write(&c_file, c).expect("write cluster c");
    let cc_obj = Command::new("cc")
        .args([
            "-std=c11",
            "-O1",
            "-fno-inline",
            "-ffunction-sections",
            "-fdata-sections",
            "-c",
        ])
        .arg(&c_file)
        .arg("-o")
        .arg(&o_file)
        .output()
        .expect("compile cluster object");
    assert!(
        cc_obj.status.success(),
        "cc -c failed: {}",
        String::from_utf8_lossy(&cc_obj.stderr)
    );
    if let Ok(readelf) = Command::new("readelf")
        .args(["-S", "-W"])
        .arg(&o_file)
        .output()
        && readelf.status.success()
    {
        let sections = String::from_utf8_lossy(&readelf.stdout);
        assert!(
            sections.contains(".text.hot.c") && sections.contains(".text.cold"),
            "readelf -S on .o must show .text.hot.c* and .text.cold:\n{sections}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn task_1_27_standalone_landlock_passes_and_reports_f011_on_block() {
    let src = r"
use `std/json`
type Msg = { ok: bool }
let line = read_line()
let msg = (line as Msg) or exit `bad`
print(msg.ok)
";
    let mut c = emit_c11(&lower_src(src), None).expect("emit_c11");
    c.push_str(&linux_sandbox_constructor_c(false, false, false));

    let dir = tempdir().unwrap();
    let bin = dir.path().join("standalone_fs_none");
    compile_c11_to_binary(&c, &bin).expect("compile standalone");

    let mut cmd = Command::new(&bin);
    let mut guard =
        prpl_test_support::ChildGuard::spawn_with_stdin(&mut cmd).expect("spawn standalone");
    {
        use std::io::Write as _;
        guard
            .stdin_mut()
            .unwrap()
            .write_all(b"{\"ok\":true}\n")
            .unwrap();
    }
    let out = guard.wait_with_output().expect("wait");
    if out.status.success() {
        assert_eq!(out.stdout, b"true\n");
    } else {
        assert_eq!(out.status.code(), Some(2));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.starts_with("F011: Landlock LSM enforcement failed")
                && stderr.contains("abi=")
                && stderr.contains("syscall=")
                && stderr.contains("errno="),
            "unexpected sandbox stderr: {stderr}"
        );
    }
    verify_e2big_landlock_diag(dir.path());
}

#[cfg(target_os = "linux")]
fn verify_e2big_landlock_diag(dir: &std::path::Path) {
    let mock = format!(
        "#define _GNU_SOURCE\n#include <errno.h>\n#include <sys/syscall.h>\n#include <unistd.h>\n\
static long fake_syscall(long nr, ...) {{\n\
    if (nr == __NR_landlock_create_ruleset) {{ static int n = 0; return (++n == 1) ? 3 : 99; }}\n\
    if (nr == __NR_landlock_restrict_self) {{ errno = E2BIG; return -1; }}\n\
    errno = ENOSYS; return -1;\n\
}}\n#define syscall fake_syscall\n{}\nint main(void) {{ return 0; }}\n",
        linux_sandbox_constructor_c(false, false, false)
    );
    let mock_c = dir.join("mock_e2big.c");
    let mock_bin = dir.join("mock_e2big");
    std::fs::write(&mock_c, mock).unwrap();
    let cc = Command::new("cc")
        .args(["-std=c11", "-o"])
        .arg(&mock_bin)
        .arg(&mock_c)
        .output()
        .unwrap();
    assert!(
        cc.status.success(),
        "{}",
        String::from_utf8_lossy(&cc.stderr)
    );
    let mock_run = run_cmd_retry(&mut Command::new(&mock_bin));
    assert_eq!(mock_run.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&mock_run.stderr);
    assert!(
        stderr.contains("F011: Landlock LSM enforcement failed")
            && stderr.contains("abi=3")
            && stderr.contains("syscall=landlock_restrict_self")
            && stderr.contains("errno=7"),
        "expected exact E2BIG diagnostic, got: {stderr}"
    );
}
