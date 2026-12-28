//! Regression tests for alpha.8.8 Tasks 3.1 (L1) and 3.2 (L2):
//! arbitrary-width 64–512-bit integer literals, wide `text as u512`/`i512`,
//! and width-specific shift diagnostics across VM, C11, and LLVM.

use std::path::PathBuf;
use std::process::Command;

fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/prpl/crates/prpl-cli")
        .join(name)
}

fn run_on_all_backends(file: &str, expected_code: i32, expected_out: &str, expected_err: &str) {
    let cli = prpl_bin();
    let path = fixture(file);
    let backends: &[&[&str]] = &[
        &["run", "--vm"],
        &["run", "--backend", "c11"],
        &["run", "--backend", "llvm"],
    ];
    for args in backends {
        let out = Command::new(&cli)
            .args(*args)
            .arg(&path)
            .output()
            .expect("invoke prpl");
        assert_eq!(
            out.status.code(),
            Some(expected_code),
            "{file} on {args:?}: stdout={:?} stderr={:?}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            expected_out,
            "{file} stdout mismatch on {args:?}"
        );
        if !expected_err.is_empty() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.contains(expected_err),
                "{file} stderr on {args:?} missing {expected_err:?}: {stderr:?}"
            );
        }
    }
}

#[test]
fn task_3_1_wide_literals_and_text_casts_match_across_vm_c11_and_llvm() {
    let u512_max = "13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084095";
    let i512_min = "-6703903964971298549787012499102923063739682910296196688861780721860882015036773488400937149083451713845015929093243025426876941405973284973216824503042048";

    run_on_all_backends(
        "alpha88_wide_max_decimal.prpl",
        0,
        &format!("{u512_max}\n"),
        "",
    );
    run_on_all_backends("alpha88_wide_max_hex.prpl", 0, &format!("{u512_max}\n"), "");
    run_on_all_backends(
        "alpha88_wide_negative.prpl",
        0,
        &format!("{i512_min}\n"),
        "",
    );
    run_on_all_backends(
        "alpha88_u512_literal.prpl",
        0,
        "340282366920938463463374607431768211457\n",
        "",
    );
    run_on_all_backends(
        "alpha88_wide_text_cast.prpl",
        0,
        &format!(
            "{u512_max}\n{i512_min}\n340282366920938463463374607431768211456\n-170141183460469231731687303715884105728\n18446744073709551615\n42\n"
        ),
        "",
    );
}

#[test]
fn task_3_2_shift_bounds_are_width_specific_across_vm_c11_and_llvm() {
    run_on_all_backends(
        "alpha88_wide_shift_oob.prpl",
        2,
        "",
        "F002: shift count must be between 0 and 511 (line 2)",
    );
    run_on_all_backends(
        "alpha88_wide_shift_oob_256.prpl",
        2,
        "",
        "F002: shift count must be between 0 and 255 (line 2)",
    );
    run_on_all_backends(
        "alpha88_wide_shift_oob_128.prpl",
        2,
        "",
        "F002: shift count must be between 0 and 127 (line 2)",
    );
}

#[test]
fn task_3_1_wide_literal_overflow_diagnostics() {
    let cases = [
        ("let x: u64 = 18446744073709551616", "E005"),
        (
            "let x: i512 = 6703903964971298549787012499102923063739682910296196688861780721860882015036773488400937149083451713845015929093243025426876941405973284973216824503042048",
            "E005",
        ),
        (
            "let x: i512 = -6703903964971298549787012499102923063739682910296196688861780721860882015036773488400937149083451713845015929093243025426876941405973284973216824503042049",
            "E005",
        ),
        ("let x = 0x1_0000_0000_0000_0000", "E001"),
        (
            "let x: u512 = 13407807929942597099574024998205846127479365820592393377723561443721764030073546976801874298166903427690031858186486050853753882811946569946433649006084096",
            "E001",
        ),
    ];
    for (src, code) in cases {
        let parsed = prpl_syntax::parse(src, "wide_overflow.prpl");
        let checked = prpl_check::check_program(&parsed.program, "wide_overflow.prpl");
        let all_codes: Vec<&str> = parsed
            .diags
            .iter()
            .chain(checked.diags.iter())
            .map(|d| d.code.as_str())
            .collect();
        assert!(
            all_codes.contains(&code),
            "expected {code} for `{src}`, got {all_codes:?}"
        );
    }
}
