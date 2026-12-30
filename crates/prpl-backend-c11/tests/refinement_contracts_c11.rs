//! End-to-end C11 (-O0 and -O3) parity for `check(...)` contracts across typed
//! let, call, return, record fields, lists, optionals, unions, lambdas, and mutations.

use prpl_backend_c11::{BuildOptions, compile_c11_with_options, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn refinement_contracts_pass_on_c11_o0_and_o3() {
    let source = include_str!("../../../tests/language/refinement_contracts.prpl");
    let parsed = parse(source, "refinement_contracts.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "refinement_contracts.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);

    for (idx, test) in pir.tests.iter().enumerate() {
        let c_src = emit_c11(&pir, Some(idx)).expect("emit C11");
        let dir = tempdir().unwrap();
        for (label, opt) in [("O0", 0u8), ("O3", 3u8)] {
            let bin = dir.path().join(format!("test_{idx}_{label}"));
            let opts = BuildOptions {
                opt_level: opt,
                ..BuildOptions::default()
            };
            compile_c11_with_options(&c_src, &bin, &opts).expect("compile C11");
            let output = Command::new(&bin).output().expect("run C11 binary");
            assert!(
                output.status.success(),
                "C11 {label} test '{}' failed: {}",
                test.name,
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
