//! E2E tests for `--profile embedded` (`Task 10.2`) and `prpl build --container` (`Task 10.3`).

use prpl_backend_c11::{EmbeddedArch, build_rootless_container_bundle, compile_embedded_object};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::fs;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn embedded_arm_cortex_m_and_riscv32_have_zero_os_syscalls() {
    let src = r#"
fn step(x: int): int {
    return x + 1
}
let items = [10, 20, 30]
let mut total = 0
for x in items {
    total += step(x)
}
assert(total == 63, "embedded sum")
print("v={total}")
"#;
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
    }
}

#[test]
fn rootless_container_bundle_enforces_uid_10001_readonly_and_runs_static_binary() {
    let src = r#"
let mut s = 0
for i in 1..11 {
    s += i
}
print("container_sum={s}")
"#;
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
    let run = Command::new(&rep.binary_path)
        .output()
        .expect("exec static bin");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "container_sum=55\n");
}
