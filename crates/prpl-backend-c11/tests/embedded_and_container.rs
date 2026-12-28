//! E2E tests for `--profile embedded` (`Task 10.2`) and `prpl build --container` (`Task 10.3`).

mod common;
use common::run_cmd_retry;
use prpl_backend_c11::{EmbeddedArch, build_rootless_container_bundle, compile_embedded_object};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn embedded_arm_cortex_m_and_riscv32_have_zero_os_syscalls() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/embedded_and_container_embedded_arm_cortex_m_and_riscv32_have_zero_os_s.prpl"
    ));
    let parsed = parse(src, "mcu.prpl");
    let checked = check_program(&parsed.program, "mcu.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let dir = tempdir().expect("tmp");
    for (arch, fname) in [
        (EmbeddedArch::ArmCortexM4, "mcu_arm.o"),
        (EmbeddedArch::Riscv32Imac, "mcu_rv32.o"),
    ] {
        let obj = dir.path().join(fname);
        let rep = compile_embedded_object(&pir, arch, 16_384, &obj).expect("compile embedded");
        assert!(rep.object_bytes > 200);
        assert!(
            rep.forbidden_symbols.is_empty(),
            "forbidden symbols: {:?}",
            rep.forbidden_symbols
        );
        let hdr = fs::read_to_string(obj.with_extension("h")).expect("emitted .h header");
        assert!(hdr.contains("prpl_telemetry_read"));
        assert!(hdr.contains("prpl_emb_set_trap_hook"));
    }
}

const EMB_HARNESS_OK: &str = r#"#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
typedef struct { uint32_t span_id; uint32_t seq; uint32_t slab_used; } prpl_ring_event_t;
extern int32_t prpl_embedded_run(void);
extern const char *prpl_emb_stdout_ptr(void);
extern uint32_t prpl_emb_stdout_len(void);
extern uint32_t prpl_telemetry_count(void);
extern bool prpl_telemetry_read(uint32_t idx, prpl_ring_event_t *out);
int main(void) {
    for (int run = 0; run < 3; ++run) {
        if (prpl_embedded_run() != 0) return 10 + run;
        prpl_ring_event_t ev;
        if (prpl_telemetry_count() < 2u || !prpl_telemetry_read(0u, &ev) || ev.span_id != 1u) return 20;
        if (strstr(prpl_emb_stdout_ptr(), "len=19 sum=190") == NULL) return 30;
        if (strstr(prpl_emb_stdout_ptr(), "int main(void) {") == NULL) return 31;
        if (strstr(prpl_emb_stdout_ptr(), "int main(int _c_argc, char **_c_argv) {") == NULL) return 32;
    }
    puts("REPEAT_OK");
    return 0;
}
"#;

const EMB_HARNESS_FLT: &str = r#"#include <setjmp.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
extern int32_t prpl_embedded_run(void);
extern void prpl_emb_set_trap_hook(void (*hook)(int32_t code));
extern const char *prpl_emb_stderr_ptr(void);
static jmp_buf g_jb;
static int32_t g_code = 0;
static void on_trap(int32_t code) { g_code = code; longjmp(g_jb, 1); }
int main(void) {
    prpl_emb_set_trap_hook(on_trap);
    if (setjmp(g_jb) == 0) {
        (void)prpl_embedded_run();
        return 1;
    }
    if (g_code != 2 || strstr(prpl_emb_stderr_ptr(), "F004") == NULL) return 2;
    puts("TRAP_F004_OK");
    return 0;
}
"#;

#[test]
fn task_15_2_embedded_subset_rejection() {
    for bad_src in [
        "let x = read(`a.txt`)\n",
        "use `std/http`\nlet r = http.get(`https://x`) or exit `err`\n",
        "let ys = for i in 0..4 cap 2 { yield i }\nprint(ys)\n",
    ] {
        let parsed = parse(bad_src, "bad_emb.prpl");
        let checked = check_program(&parsed.program, "bad_emb.prpl");
        let pir = lower_program(&parsed.program, &checked);
        assert!(
            prpl_backend_c11::emit_embedded_c11(&pir, 16_384).is_err(),
            "embedded target must reject: {bad_src}"
        );
    }
}

#[test]
fn embedded_rejects_lowered_csv_loading_and_accepts_local_records() {
    let lower = |value: &str| {
        let source =
            format!("type Row = {{ amount: int }}\nlet rows = {value}\nprint(len(rows))\n");
        let parsed = parse(&source, "rows.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = check_program(&parsed.program, "rows.prpl");
        assert!(
            checked
                .diags
                .iter()
                .all(|d| d.severity != prpl_diag::Severity::Error),
            "{:?}",
            checked.diags
        );
        lower_program(&parsed.program, &checked)
    };
    let hosted = lower(r"read(`rows.csv`) as Row[] or exit `missing rows`");
    assert!(matches!(
        hosted.main_stmts.first(),
        Some(prpl_pir::PirStmt::LoadCsv { .. })
    ));
    assert_eq!(
        prpl_backend_c11::check_embedded_subset(&hosted),
        Err(vec![
            "embedded target forbids filesystem CSV loading".to_owned()
        ])
    );
    assert!(prpl_backend_c11::emit_embedded_c11(&hosted, 16_384).is_err());
    let local = lower("[{ amount: 42 }]");
    assert!(prpl_backend_c11::emit_embedded_c11(&local, 16_384).is_ok());
}

#[test]
fn embedded_port_checks_preserve_the_hosted_clock_restriction() {
    let check = |binding: &str| {
        let source =
            format!("type Port = int(1, 65535)\ntype Listener = {{ port: Port }}\n{binding}");
        let parsed = parse(&source, "listener.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = check_program(&parsed.program, "listener.prpl");
        assert!(
            checked
                .diags
                .iter()
                .all(|diag| diag.severity != prpl_diag::Severity::Error),
            "{:?}",
            checked.diags
        );
        prpl_backend_c11::check_embedded_subset(&lower_program(&parsed.program, &checked))
    };
    for binding in [
        "let port: Port = now_ns()",
        "fn configured(port: int = now_ns()): int { return port }\nprint(configured())",
        "type Timestamp = int check(t => t < now_ns(), `too late`)",
        "let listener: Listener = { port: now_ns() }",
        "let listener: Listener = { ...{ port: now_ns() } }",
    ] {
        assert_eq!(
            check(binding),
            Err(vec![
                "embedded target forbids OS builtin 'now_ns'".to_owned()
            ]),
            "{binding}"
        );
    }
    assert_eq!(
        check("let listener: Listener = { ...{ port: 80 } }"),
        Ok(())
    );
}

#[test]
fn task_15_1_embedded_realloc_repeat_run_and_fault_trap() {
    let src = "print(`int main(void) \\{`)\nprint(`int main(int _c_argc, char **_c_argv) \\{`)\nlet mut xs = [1]\nfor i in 2..20 {\n    xs = xs.push(i)\n}\nlet s = xs.join(`,`)\nprint(`len={xs.len} sum={xs.sum()} s={s}`)\n";
    let parsed = parse(src, "emb_realloc.prpl");
    let checked = check_program(&parsed.program, "emb_realloc.prpl");
    let emb_c =
        prpl_backend_c11::emit_embedded_c11(&lower_program(&parsed.program, &checked), 32_768)
            .expect("emit emb_realloc");

    let f_parsed = parse(
        "let a = 10\nlet b = 0\nprint(div(a, b))\n",
        "emb_fault.prpl",
    );
    let f_checked = check_program(&f_parsed.program, "emb_fault.prpl");
    let fault_c =
        prpl_backend_c11::emit_embedded_c11(&lower_program(&f_parsed.program, &f_checked), 16_384)
            .expect("emit emb_fault");

    let dir = tempdir().expect("tmp");
    let ok_c = dir.path().join("emb_ok.c");
    let ok_o = dir.path().join("emb_ok.o");
    let flt_c = dir.path().join("emb_flt.c");
    let flt_o = dir.path().join("emb_flt.o");
    let harness_ok = dir.path().join("harness_ok.c");
    let harness_flt = dir.path().join("harness_flt.c");
    fs::write(&ok_c, &emb_c).expect("write emb_ok.c");
    fs::write(&flt_c, &fault_c).expect("write emb_flt.c");
    fs::write(&harness_ok, EMB_HARNESS_OK).expect("write harness_ok.c");
    fs::write(&harness_flt, EMB_HARNESS_FLT).expect("write harness_flt.c");

    for (src_c, obj_o, hrn, bin_name, expect) in [
        (&ok_c, &ok_o, &harness_ok, "run_ok", "REPEAT_OK"),
        (&flt_c, &flt_o, &harness_flt, "run_flt", "TRAP_F004_OK"),
    ] {
        let c_res = Command::new("zig")
            .args([
                "cc",
                "-std=c11",
                "-ffreestanding",
                "-fno-builtin",
                "-Wall",
                "-Wextra",
                "-Wno-unused-function",
                "-Werror",
                "-c",
            ])
            .arg(src_c)
            .arg("-o")
            .arg(obj_o)
            .output()
            .expect("compile embedded obj");
        assert!(
            c_res.status.success(),
            "compile failed: {}",
            String::from_utf8_lossy(&c_res.stderr)
        );
        let bin = dir.path().join(bin_name);
        let l_res = Command::new("zig")
            .args(["cc", "-std=c11"])
            .arg(obj_o)
            .arg(hrn)
            .arg("-o")
            .arg(&bin)
            .output()
            .expect("link harness");
        assert!(
            l_res.status.success(),
            "link failed: {}",
            String::from_utf8_lossy(&l_res.stderr)
        );
        let run = run_cmd_retry(&mut Command::new(&bin));
        assert!(
            run.status.success(),
            "exec {bin_name} failed rc={:?}",
            run.status.code()
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), expect);
    }
}

#[test]
fn rootless_container_bundle_enforces_uid_10001_readonly_and_runs_static_binary() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/embedded_and_container_rootless_container_bundle_enforces_uid_10001_rea.prpl"
    ));
    let parsed = parse(src, "svc.prpl");
    let checked = check_program(&parsed.program, "svc.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let dir = tempdir().expect("tmp");
    let rep = build_rootless_container_bundle(&pir, "prpl_svc", dir.path())
        .expect("build container bundle");

    let df = fs::read_to_string(&rep.dockerfile_path).expect("read Dockerfile");
    assert!(df.contains("FROM scratch"));
    assert!(df.contains("USER 10001:10001"));
    assert!(df.contains("prpl.memory.spill=\"none\""));

    let oci = fs::read_to_string(&rep.oci_config_path).expect("read oci-config");
    assert!(oci.contains("\"uid\": 10001"));
    assert!(oci.contains("\"readonly\": true"));
    assert!(oci.contains("\"noNewPrivileges\": true"));
    assert!(oci.contains("\"bounding\": []"));

    let sbom = fs::read_to_string(&rep.sbom_path).expect("read sbom");
    assert!(sbom.contains("CycloneDX"));
    assert!(sbom.contains(&rep.binary_sha256));

    // Static musl binary runs cleanly on Linux host with zero dynamic libraries
    let run = run_cmd_retry(&mut Command::new(&rep.binary_path));
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "container_sum=55\n");
}
