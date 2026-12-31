//! Integration tests for Task 16.7: certificate-bound PCO & calibrated cost model (`P10`, `Gate A-G`).

use prpl_opt::cost_model::{SpecializationPlan, TargetCostModel, TargetKind, WorkloadShape};
use prpl_opt::pco::{OptCertificate, OptEvidence, OptKind};
use prpl_opt::pco_cost::{
    CalibratedTargetCost, FunctionOptReceipt, GateId, RewriteCategory, RewriteFallbackReason,
    evaluate_rewrite_with_pco,
};

fn proved_cert(kind: OptKind) -> OptCertificate {
    OptCertificate {
        kind,
        function: "kernel".to_owned(),
        site: "site#0".to_owned(),
        evidence: OptEvidence::Proved,
        selected: true,
        reason: "proved".to_owned(),
    }
}

#[test]
fn proved_certificates_and_profitable_cost_model_select_rewrites_and_emit_receipt() {
    let avx2 = CalibratedTargetCost::from_target(TargetCostModel::for_target(TargetKind::CpuAvx2));
    let workload = WorkloadShape {
        elements: 1024,
        elem_bytes: 4,
        semantics_proved: true,
        strict_float_order: false,
    };

    let d_bounds = evaluate_rewrite_with_pco(
        "index#0",
        RewriteCategory::BoundsElision,
        Some(&proved_cert(OptKind::BoundsCheckElision)),
        workload,
        avx2,
    );
    assert!(d_bounds.applied);

    let d_fusion = evaluate_rewrite_with_pco(
        "stream#0",
        RewriteCategory::StreamFusion,
        Some(&proved_cert(OptKind::PureStreamFusion)),
        workload,
        avx2,
    );
    assert!(d_fusion.applied);

    let d_reuse = evaluate_rewrite_with_pco(
        "buf#0",
        RewriteCategory::StorageReuse,
        Some(&proved_cert(OptKind::StorageReuse)),
        workload,
        avx2,
    );
    assert!(d_reuse.applied);

    let d_vec = evaluate_rewrite_with_pco(
        "vec#0",
        RewriteCategory::Vectorization,
        Some(&proved_cert(OptKind::PureStreamFusion)),
        workload,
        avx2,
    );
    assert!(d_vec.applied);
    assert_eq!(
        d_vec.plan,
        SpecializationPlan::CpuSimd {
            lanes: 8,
            align_bytes: 32,
        }
    );

    let mut receipt = FunctionOptReceipt::new("kernel");
    receipt.set_gate(GateId::GateAViewBounds, OptEvidence::Proved);
    receipt.set_gate(GateId::GateBOwnershipLease, OptEvidence::Proved);
    receipt.set_gate(GateId::GateCRegionFusion, OptEvidence::Proved);
    receipt.set_gate(GateId::GateDNumericGpu, OptEvidence::Proved);
    receipt.set_gate(GateId::GateEIoFraming, OptEvidence::Proved);
    receipt.set_gate(GateId::GateFAbiChecked, OptEvidence::Proved);
    receipt.set_gate(GateId::GateGWorkBudget, OptEvidence::Proved);
    receipt.decisions = vec![d_bounds, d_fusion, d_reuse, d_vec];
    assert_eq!(receipt.applied_count(), 4);
    assert_eq!(receipt.fallback_count(), 0);
    let json = receipt.to_json();
    assert!(json.contains("\"GateA\": \"Proved\""));
    assert!(json.contains("\"GateG\": \"Proved\""));
}

#[test]
fn missing_unproved_mismatched_or_unprofitable_rewrites_fail_closed() {
    let avx2 = CalibratedTargetCost::from_target(TargetCostModel::for_target(TargetKind::CpuAvx2));
    let workload = WorkloadShape {
        elements: 1024,
        elem_bytes: 4,
        semantics_proved: true,
        strict_float_order: false,
    };

    // Missing certificate fails closed.
    let missing = evaluate_rewrite_with_pco(
        "index#0",
        RewriteCategory::BoundsElision,
        None,
        workload,
        avx2,
    );
    assert!(!missing.applied);
    assert_eq!(
        missing.fallback_reason,
        Some(RewriteFallbackReason::MissingCertificate)
    );

    // Bounded/Unknown certificate fails closed.
    let bounded_cert = OptCertificate {
        evidence: OptEvidence::Bounded,
        selected: false,
        ..proved_cert(OptKind::PureStreamFusion)
    };
    let unproved = evaluate_rewrite_with_pco(
        "stream#0",
        RewriteCategory::StreamFusion,
        Some(&bounded_cert),
        workload,
        avx2,
    );
    assert!(!unproved.applied);
    assert_eq!(
        unproved.fallback_reason,
        Some(RewriteFallbackReason::UnprovedCertificate)
    );

    // Mismatched certificate kind fails closed.
    let mismatched = evaluate_rewrite_with_pco(
        "reuse#0",
        RewriteCategory::StorageReuse,
        Some(&proved_cert(OptKind::BoundsCheckElision)),
        workload,
        avx2,
    );
    assert!(!mismatched.applied);
    assert_eq!(
        mismatched.fallback_reason,
        Some(RewriteFallbackReason::MismatchedCertificateKind)
    );

    // Too-small workload on GPU fails closed via calibrated cost model.
    let gpu =
        CalibratedTargetCost::from_target(TargetCostModel::for_target(TargetKind::GpuCompute));
    let tiny = WorkloadShape {
        elements: 64,
        elem_bytes: 4,
        semantics_proved: true,
        strict_float_order: false,
    };
    let rejected = evaluate_rewrite_with_pco(
        "vec#tiny",
        RewriteCategory::Vectorization,
        Some(&proved_cert(OptKind::PureStreamFusion)),
        tiny,
        gpu,
    );
    assert!(!rejected.applied);
    assert_eq!(
        rejected.fallback_reason,
        Some(RewriteFallbackReason::CostModelRejected)
    );
}
