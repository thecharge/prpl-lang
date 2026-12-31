//! Tests verifying `PcoLedger` (`RegionRewind`, `BoundsCheckElision`, `StorageReuse`)
//! consumption and fail-closed gating in `prpl-backend-llvm`.

use prpl_backend_llvm::{emit_llvm_ir_with_ledger, emit_llvm_ir_with_pco};
use prpl_opt::{OptCertificate, OptEvidence, OptKind, PcoLedger};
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

fn tampered_non_proved_ledger(fn_name: &str, evidence: OptEvidence) -> PcoLedger {
    let mut ledger = PcoLedger::new();
    for (kind, site) in [
        (OptKind::BoundsCheckElision, "idx#0"),
        (OptKind::RegionRewind, "loop#0"),
    ] {
        ledger.certificates.push(OptCertificate {
            kind,
            function: fn_name.into(),
            site: site.into(),
            evidence,
            selected: true,
            reason: "tampered non-proved cert".into(),
        });
    }
    ledger
}

#[test]
fn llvm_backend_pco_gates_purity_alignment_and_bounds_fail_closed() {
    let src = concat!(
        "fn sum_aligned(arr: int[], n: int): int {\n",
        "    let mut acc = 0\n",
        "    for i in 0..n {\n",
        "        acc += i\n",
        "    }\n",
        "    return acc\n",
        "}\n",
    );
    let mut pir = lower_pir(src, "pco_attrs_gate.prpl");
    let f = &mut pir.functions[0];
    f.markers.is_pure = true;
    f.markers.is_noalias = true;
    f.markers.align_bytes = Some(64);
    f.markers.readonly_params = vec![true, false];

    // Positive control: PROVED ledger enables purity, alignment, noalias, and loop rewind.
    let mut proved = PcoLedger::new();
    assert!(proved.select_if_proved(
        OptKind::RegionRewind,
        "sum_aligned",
        "loop#0",
        OptEvidence::Proved,
        "proved rewind",
    ));
    assert!(proved.select_if_proved(
        OptKind::BoundsCheckElision,
        "sum_aligned",
        "idx#0",
        OptEvidence::Proved,
        "proved bounds",
    ));
    let ok_ir =
        emit_llvm_ir_with_ledger(&pir, "x86_64-unknown-linux-gnu", &proved).expect("proved IR");
    assert!(ok_ir.contains("define i64 @prpl_llvm_sum_aligned"));
    assert!(ok_ir.contains("memory(none)"), "expected purity:\n{ok_ir}");
    assert!(ok_ir.contains("align 64"), "expected alignment:\n{ok_ir}");
    assert!(ok_ir.contains("noalias"), "expected noalias:\n{ok_ir}");
    assert!(ok_ir.contains("!llvm.loop !0 ; pco.region_rewind=proved"));

    // Every non-PROVED evidence level (even tampered `selected: true`) MUST fail closed!
    for evidence in [
        OptEvidence::Bounded,
        OptEvidence::Tested,
        OptEvidence::Unknown,
        OptEvidence::Failed,
    ] {
        let tampered = tampered_non_proved_ledger("sum_aligned", evidence);
        let ir = emit_llvm_ir_with_ledger(&pir, "x86_64-unknown-linux-gnu", &tampered)
            .expect("fail-closed IR");
        assert!(ir.contains("define i64 @prpl_llvm_sum_aligned"));
        assert!(!ir.contains("memory(none)"), "{evidence:?} leaked purity");
        assert!(
            !ir.contains("align 64") && !ir.contains("align 32"),
            "{evidence:?} leaked alignment"
        );
        assert!(!ir.contains("noalias"), "{evidence:?} leaked noalias");
        assert!(!ir.contains("getelementptr inbounds"));
        assert!(!ir.contains("!llvm.loop !0"));
    }
}
