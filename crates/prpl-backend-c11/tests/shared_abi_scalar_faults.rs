//! Scalar shared-ABI fault propagation tests (`HGRAPH-02`, Task 16.10):
//! verifies `double_neg(INT64_MIN)`, `self_sub(INT64_MAX)`, division-by-zero,
//! out-of-bounds index, OOM, valid controls, distinguishable `prpl_last_status()`,
//! `prpl_last_fault_code()`, `prpl_last_error()`, and zero leaked arena bytes.

use prpl_backend_c11::shared_abi::emit_shared_c_and_header;
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::fs;
use std::process::Command;

const CONSUMER_C: &str = r#"
#include "faults.h"
#include <assert.h>
#include <limits.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    prpl_init();
    int64_t baseline = prpl_live_bytes();

    /* 1. Valid controls before faults */
    assert(double_neg(-123) == -123);
    assert(prpl_last_status() == PRPL_V1_OK);
    assert(prpl_last_fault_code() == NULL);
    assert(prpl_last_error() == NULL);
    assert(prpl_live_bytes() == baseline);

    assert(double_neg(123) == 123);
    assert(prpl_last_status() == PRPL_V1_OK);
    assert(self_sub(42) == 0);
    assert(prpl_last_status() == PRPL_V1_OK);

    /* 2. F002 whole-number overflow: double_neg(INT64_MIN) */
    assert(double_neg(INT64_MIN) == 0);
    assert(prpl_last_status() == PRPL_V1_FAULT_OVERFLOW);
    assert(prpl_last_fault_code() != NULL && strcmp(prpl_last_fault_code(), "F002") == 0);
    assert(prpl_last_error() != NULL && prpl_last_error()[0] != '\0');
    assert(prpl_live_bytes() == baseline);

    /* 3. F002 whole-number overflow: self_sub(INT64_MAX) */
    assert(self_sub(INT64_MAX) == 0);
    assert(prpl_last_status() == PRPL_V1_FAULT_OVERFLOW);
    assert(prpl_last_fault_code() != NULL && strcmp(prpl_last_fault_code(), "F002") == 0);
    assert(prpl_last_error() != NULL && prpl_last_error()[0] != '\0');
    assert(prpl_live_bytes() == baseline);

    /* 4. F004 division by zero */
    assert(div_int(10, 0) == 0);
    assert(prpl_last_status() == PRPL_V1_FAULT_DIV_ZERO);
    assert(prpl_last_fault_code() != NULL && strcmp(prpl_last_fault_code(), "F004") == 0);
    assert(prpl_last_error() != NULL && prpl_last_error()[0] != '\0');
    assert(prpl_live_bytes() == baseline);

    /* 5. F003 out-of-bounds index */
    assert(index_list(99) == 0);
    assert(prpl_last_status() == PRPL_V1_FAULT_INDEX);
    assert(prpl_last_fault_code() != NULL && strcmp(prpl_last_fault_code(), "F003") == 0);
    assert(prpl_last_error() != NULL && prpl_last_error()[0] != '\0');
    assert(prpl_live_bytes() == baseline);

    /* 6. F008 OOM / allocation overflow */
    assert(alloc_oom(INT64_MAX) == 0);
    assert(prpl_last_status() == PRPL_V1_FAULT_OOM);
    assert(prpl_last_fault_code() != NULL && strcmp(prpl_last_fault_code(), "F008") == 0);
    assert(prpl_last_error() != NULL && prpl_last_error()[0] != '\0');
    assert(prpl_live_bytes() == baseline);

    /* 7. Distinct fault status codes */
    assert(PRPL_V1_FAULT_OVERFLOW != PRPL_V1_OK);
    assert(PRPL_V1_FAULT_OVERFLOW != PRPL_V1_FAULT_DIV_ZERO);
    assert(PRPL_V1_FAULT_DIV_ZERO != PRPL_V1_FAULT_INDEX);
    assert(PRPL_V1_FAULT_INDEX != PRPL_V1_FAULT_OOM);

    /* 8. Recovery: valid controls clear fault state cleanly */
    assert(double_neg(-123) == -123);
    assert(prpl_last_status() == PRPL_V1_OK);
    assert(prpl_last_fault_code() == NULL);
    assert(prpl_last_error() == NULL);
    assert(double_neg(123) == 123);
    assert(div_int(10, 2) == 5);
    assert(index_list(1) == 20);
    assert(prpl_last_status() == PRPL_V1_OK);
    assert(prpl_live_bytes() == baseline);

    puts("shared_abi_scalar_faults_ok");
    return 0;
}
"#;

#[test]
fn shared_abi_scalar_faults_propagate_distinguishable_status_and_rewind_arena() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/shared_abi_scalar_faults.prpl"
    ));
    let parsed = parse(src, "shared_abi_scalar_faults.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "shared_abi_scalar_faults.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    let (c_src, header) =
        emit_shared_c_and_header(&pir, &[], "PRPL_FAULTS_H").expect("emit_shared_c_and_header");

    for decl in [
        "uint32_t prpl_last_status(void);",
        "const char *prpl_last_fault_code(void);",
        "const char *prpl_last_error(void);",
        "int64_t prpl_live_bytes(void);",
    ] {
        assert!(header.contains(decl), "missing header decl: {decl}");
    }

    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("faults.h"), &header).expect("write header");
    fs::write(dir.path().join("faults.c"), &c_src).expect("write shared c");
    fs::write(dir.path().join("consumer.c"), CONSUMER_C).expect("write consumer");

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
            "faults.c",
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
        "consumer build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let run = Command::new(dir.path().join("consumer"))
        .output()
        .expect("run consumer");
    assert!(
        run.status.success(),
        "consumer failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "shared_abi_scalar_faults_ok\n"
    );
}
