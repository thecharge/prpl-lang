//! Mutation-killing unit tests for `prpl_opt::pco_cost`.

use prpl_opt::cost_model::{SpecializationPlan, TargetCostModel, TargetKind, WorkloadShape};
use prpl_opt::pco::{OptCertificate, OptEvidence, OptKind};
use prpl_opt::pco_cost::{
    CalibratedTargetCost, FunctionOptReceipt, GateId, RewriteCategory, RewriteFallbackReason,
    evaluate_rewrite_with_pco,
};

fn proved_cert(kind: OptKind, selected: bool) -> OptCertificate {
    OptCertificate {
        kind,
        function: "f".to_string(),
        site: "s0".to_string(),
        evidence: OptEvidence::Proved,
        selected,
        reason: "proved".to_string(),
    }
}

fn avx2_cost() -> CalibratedTargetCost {
    CalibratedTargetCost::from_target(TargetCostModel::for_target(TargetKind::CpuAvx2))
}

fn workload(elements: usize, semantics_proved: bool) -> WorkloadShape {
    WorkloadShape {
        elements,
        elem_bytes: 4,
        semantics_proved,
        strict_float_order: false,
    }
}

#[test]
fn receipt_initializes_all_seven_gates_and_formats_exact_json() {
    let mut receipt = FunctionOptReceipt::new("kernel");
    assert_eq!(receipt.gate_evidence.len(), 7);
    for gate in [
        GateId::GateAViewBounds,
        GateId::GateBOwnershipLease,
        GateId::GateCRegionFusion,
        GateId::GateDNumericGpu,
        GateId::GateEIoFraming,
        GateId::GateFAbiChecked,
        GateId::GateGWorkBudget,
    ] {
        assert_eq!(
            receipt.gate_evidence.get(&gate),
            Some(&OptEvidence::Unknown)
        );
    }

    receipt.set_gate(GateId::GateAViewBounds, OptEvidence::Proved);
    let cert_ok = proved_cert(OptKind::PureStreamFusion, true);
    let d1 = evaluate_rewrite_with_pco(
        "s1",
        RewriteCategory::StreamFusion,
        Some(&cert_ok),
        workload(64, true),
        avx2_cost(),
    );
    let d2 = evaluate_rewrite_with_pco(
        "s2",
        RewriteCategory::StreamFusion,
        None,
        workload(64, true),
        avx2_cost(),
    );
    receipt.decisions.push(d1);
    receipt.decisions.push(d2);

    assert_eq!(receipt.applied_count(), 1);
    assert_eq!(receipt.fallback_count(), 1);

    let json = receipt.to_json();
    let expected = concat!(
        "{\n",
        "  \"function\": \"kernel\",\n",
        "  \"applied_count\": 1,\n",
        "  \"fallback_count\": 1,\n",
        "  \"gates\": {\"GateA\": \"Proved\", \"GateB\": \"Unknown\", \"GateC\": \"Unknown\", ",
        "\"GateD\": \"Unknown\", \"GateE\": \"Unknown\", \"GateF\": \"Unknown\", \"GateG\": \"Unknown\"},\n",
        "  \"decisions\": [",
        "{\"site\":\"s1\",\"category\":\"StreamFusion\",\"applied\":true,\"scalar_cycles\":256,\"fast_cycles\":88},",
        "{\"site\":\"s2\",\"category\":\"StreamFusion\",\"applied\":false,\"scalar_cycles\":256,\"fast_cycles\":88}",
        "]\n",
        "}\n"
    );
    assert_eq!(json, expected);
}

#[test]
fn certificate_proof_and_selection_gates_fail_closed() {
    let cost = avx2_cost();
    let wl = workload(64, true);

    let unselected = proved_cert(OptKind::StorageReuse, false);
    let d_unsel = evaluate_rewrite_with_pco(
        "s0",
        RewriteCategory::StorageReuse,
        Some(&unselected),
        wl,
        cost,
    );
    assert!(!d_unsel.applied);
    assert_eq!(
        d_unsel.fallback_reason,
        Some(RewriteFallbackReason::UnprovedCertificate)
    );

    let mut unproved = proved_cert(OptKind::StorageReuse, true);
    unproved.evidence = OptEvidence::Unknown;
    let d_unproved = evaluate_rewrite_with_pco(
        "s1",
        RewriteCategory::StorageReuse,
        Some(&unproved),
        wl,
        cost,
    );
    assert!(!d_unproved.applied);
    assert_eq!(
        d_unproved.fallback_reason,
        Some(RewriteFallbackReason::UnprovedCertificate)
    );

    let valid = proved_cert(OptKind::StorageReuse, true);
    let d_ok =
        evaluate_rewrite_with_pco("s2", RewriteCategory::StorageReuse, Some(&valid), wl, cost);
    assert!(d_ok.applied);
    assert_eq!(d_ok.fallback_reason, None);
}

#[test]
fn profitability_boundary_and_vectorization_and_bounds_elision_rules() {
    let cost = avx2_cost();
    // For CpuAvx2: setup=24, scalar=4/elem, fast=1/elem.
    // At elements=8: scalar=32, fast=32 -> NOT profitable (strict `<`).
    // At elements=9: scalar=36, fast=33 -> profitable.
    let stream_cert = proved_cert(OptKind::PureStreamFusion, true);
    let at_tie = evaluate_rewrite_with_pco(
        "tie",
        RewriteCategory::StreamFusion,
        Some(&stream_cert),
        workload(8, true),
        cost,
    );
    assert_eq!(at_tie.scalar_cycles, 32);
    assert_eq!(at_tie.fast_cycles, 32);
    assert!(!at_tie.applied);
    assert_eq!(
        at_tie.fallback_reason,
        Some(RewriteFallbackReason::CostModelRejected)
    );

    let above_tie = evaluate_rewrite_with_pco(
        "above",
        RewriteCategory::StreamFusion,
        Some(&stream_cert),
        workload(9, true),
        cost,
    );
    assert!(above_tie.applied);

    // Zero elements: `!profitable && workload.elements > 0` must NOT reject.
    let zero_elems = evaluate_rewrite_with_pco(
        "zero",
        RewriteCategory::StreamFusion,
        Some(&stream_cert),
        workload(0, true),
        cost,
    );
    assert!(zero_elems.applied);

    // BoundsElision is allowed even when `!profitable` and `elements > 0`.
    let bce_cert = proved_cert(OptKind::BoundsCheckElision, true);
    let bce = evaluate_rewrite_with_pco(
        "bce",
        RewriteCategory::BoundsElision,
        Some(&bce_cert),
        workload(8, false),
        cost,
    );
    assert!(bce.applied);
    assert_eq!(bce.plan, SpecializationPlan::ScalarFallback);

    // Vectorization: rejects when plan is ScalarFallback even if profitable.
    let vec_noncontig = evaluate_rewrite_with_pco(
        "v_nc",
        RewriteCategory::Vectorization,
        Some(&bce_cert),
        workload(64, false),
        cost,
    );
    assert!(!vec_noncontig.applied);
    assert_eq!(
        vec_noncontig.fallback_reason,
        Some(RewriteFallbackReason::CostModelRejected)
    );

    // Vectorization: rejects when unprofitable even if contiguous.
    let vec_unprof = evaluate_rewrite_with_pco(
        "v_small",
        RewriteCategory::Vectorization,
        Some(&bce_cert),
        workload(8, true),
        cost,
    );
    assert!(!vec_unprof.applied);
    assert_eq!(
        vec_unprof.fallback_reason,
        Some(RewriteFallbackReason::CostModelRejected)
    );

    // Vectorization: applies when profitable and plan != ScalarFallback.
    let vec_ok = evaluate_rewrite_with_pco(
        "v_ok",
        RewriteCategory::Vectorization,
        Some(&bce_cert),
        workload(64, true),
        cost,
    );
    assert!(vec_ok.applied);
    assert_ne!(vec_ok.plan, SpecializationPlan::ScalarFallback);
}
