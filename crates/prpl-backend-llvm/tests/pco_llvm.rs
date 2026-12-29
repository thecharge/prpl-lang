//! Tests verifying `PcoLedger` (`RegionRewind`, `BoundsCheckElision`, `StorageReuse`)
//! consumption and fail-closed gating in `prpl-backend-llvm`.

use prpl_backend_llvm::emit_llvm_ir_with_pco;
use prpl_opt::{OptEvidence, OptKind};
use prpl_pir::lower_program;
use prpl_syntax::parse;

fn lower_pir(src: &str, name: &str) -> prpl_pir::PirModule {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "parse errors: {:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, name);
    let errs: Vec<_> = checked
        .diags
        .iter()
        .filter(|d| d.code.starts_with('E'))
        .collect();
    assert!(errs.is_empty(), "check errors: {errs:?}");
    lower_program(&parsed.program, &checked)
}

#[test]
fn llvm_backend_consumes_pco_ledger_for_region_rewind_and_bounds_elision() {
    let src = concat!(
        "fn sum_range(n: int): int {\n",
        "    let mut acc = 0\n",
        "    for i in 0..n {\n",
        "        acc += i\n",
        "    }\n",
        "    return acc\n",
        "}\n",
        "fn sum_bounds(arr: int[]): int {\n",
        "    let mut acc = 0\n",
        "    for i in 0..len(arr) {\n",
        "        acc += arr[i]\n",
        "    }\n",
        "    return acc\n",
        "}\n",
    );
    let pir = lower_pir(src, "pco_llvm_test.prpl");
    let (ir, ledger) =
        emit_llvm_ir_with_pco(&pir, "x86_64-unknown-linux-gnu").expect("emit LLVM IR with PCO");

    assert!(
        ir.contains("; pco.ledger:"),
        "expected PCO header in IR:\n{ir}"
    );
    assert!(
        ledger.certificates.iter().any(|c| {
            c.function == "sum_range"
                && c.kind == OptKind::RegionRewind
                && c.selected
                && c.evidence == OptEvidence::Proved
        }),
        "expected proved RegionRewind for sum_range: {:?}",
        ledger.certificates
    );
    assert!(
        ledger.certificates.iter().any(|c| {
            c.function == "sum_bounds"
                && c.kind == OptKind::BoundsCheckElision
                && c.selected
                && c.evidence == OptEvidence::Proved
        }),
        "expected proved BoundsCheckElision for sum_bounds: {:?}",
        ledger.certificates
    );
    assert!(
        ir.contains("!llvm.loop !0 ; pco.region_rewind=proved"),
        "expected PCO-gated loop rewind hint in LLVM IR:\n{ir}"
    );
    assert!(
        ir.contains("; pco.fn `sum_range`: region_rewind=true"),
        "expected PCO function summary comment:\n{ir}"
    );

    // Verify emitted LLVM IR compiles cleanly with embedded LLVM 19 (`zig cc -c -O3`).
    let dir = tempfile::tempdir().expect("tempdir");
    let ll = dir.path().join("pco_llvm.ll");
    let obj = dir.path().join("pco_llvm.o");
    std::fs::write(&ll, &ir).expect("write ll");
    if let Ok(mut cmd) = prpl_backend::toolchain::command("zig") {
        let status = cmd
            .args(["cc", "-c", "-O3", "-Wno-override-module"])
            .arg(&ll)
            .arg("-o")
            .arg(&obj)
            .status()
            .expect("invoke zig cc");
        assert!(status.success(), "zig cc rejected PCO LLVM IR:\n{ir}");
    }
}

#[test]
fn llvm_backend_fails_closed_when_bounds_check_elision_is_unproved() {
    let src = concat!(
        "fn unchecked_read(arr: int[], idx: int): int {\n",
        "    return arr[idx]\n",
        "}\n",
    );
    let pir = lower_pir(src, "pco_unproved.prpl");
    let (ir, ledger) =
        emit_llvm_ir_with_pco(&pir, "x86_64-unknown-linux-gnu").expect("emit LLVM IR with PCO");
    assert!(
        ledger.certificates.iter().any(|c| {
            c.function == "unchecked_read"
                && c.kind == OptKind::BoundsCheckElision
                && !c.selected
                && c.evidence == OptEvidence::Unknown
        }),
        "unproved indexing must fail closed: {:?}",
        ledger.certificates
    );
    assert!(
        !ir.contains("getelementptr inbounds"),
        "unproved indexing must not emit unchecked GEP:\n{ir}"
    );
}
