//! Certificate-bound PCO & calibrated cost model (`P10`, `Gate A-G`).
//!
//! Binds bounds-elision, stream fusion, storage-reuse, and vectorization rewrites to
//! machine-readable [`OptCertificate`]s and a calibrated target cost model, emitting
//! per-function optimization/fallback receipts with `Gate A-G` evidence and failing
//! closed whenever certificates are missing, invalid, or unprofitable.

use crate::cost_model::{
    SpecializationPlan, TargetCostModel, WorkloadShape, select_specialization,
};
use crate::pco::{OptCertificate, OptEvidence, OptKind};
use std::collections::BTreeMap;

/// Calibrated hardware cost model parameters bound to a [`TargetCostModel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalibratedTargetCost {
    /// Underlying target cost model.
    pub model: TargetCostModel,
    /// Fixed dispatch/setup overhead in abstract cycles.
    pub setup_cycles: u64,
    /// Cost per scalar element in abstract cycles.
    pub scalar_cycles_per_elem: u64,
    /// Cost per vectorized/fused element in abstract cycles.
    pub fast_cycles_per_elem: u64,
}

impl CalibratedTargetCost {
    /// Construct a calibrated cost model for `model`.
    #[must_use]
    pub const fn from_target(model: TargetCostModel) -> Self {
        let (setup, scalar, fast) = match model.target {
            crate::cost_model::TargetKind::CpuScalar => (0, 4, 4),
            crate::cost_model::TargetKind::CpuAvx2 => (24, 4, 1),
            crate::cost_model::TargetKind::CpuAvx512 => (32, 4, 1),
            crate::cost_model::TargetKind::CpuNeon => (20, 4, 1),
            crate::cost_model::TargetKind::GpuCompute => (2_500, 4, 1),
            crate::cost_model::TargetKind::McuStatic => (4, 6, 3),
            crate::cost_model::TargetKind::WasmEdge => (16, 5, 2),
        };
        Self {
            model,
            setup_cycles: setup,
            scalar_cycles_per_elem: scalar,
            fast_cycles_per_elem: fast,
        }
    }

    /// Estimate scalar execution cycles for `elements`.
    #[must_use]
    pub const fn estimate_scalar_cycles(&self, elements: usize) -> u64 {
        (elements as u64).saturating_mul(self.scalar_cycles_per_elem)
    }

    /// Estimate specialized execution cycles for `elements`.
    #[must_use]
    pub const fn estimate_fast_cycles(&self, elements: usize) -> u64 {
        self.setup_cycles
            .saturating_add((elements as u64).saturating_mul(self.fast_cycles_per_elem))
    }
}

/// Rewrite category gated by PCO certificate + calibrated cost model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewriteCategory {
    /// Array/slice bounds-check elision.
    BoundsElision,
    /// Pure stream / loop pipeline fusion.
    StreamFusion,
    /// Uniquely-owned buffer storage reuse.
    StorageReuse,
    /// SIMD / GPU / MCU target vectorization & specialization.
    Vectorization,
}

impl RewriteCategory {
    /// Required [`OptKind`] for non-vectorization PCO certificate binding.
    #[must_use]
    pub const fn required_opt_kind(self) -> Option<OptKind> {
        match self {
            Self::BoundsElision => Some(OptKind::BoundsCheckElision),
            Self::StreamFusion => Some(OptKind::PureStreamFusion),
            Self::StorageReuse => Some(OptKind::StorageReuse),
            Self::Vectorization => None,
        }
    }

    /// Canonical string label for JSON receipts.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BoundsElision => "BoundsElision",
            Self::StreamFusion => "StreamFusion",
            Self::StorageReuse => "StorageReuse",
            Self::Vectorization => "Vectorization",
        }
    }
}

/// Gate A–G evidence summary attached to every per-function optimization receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GateId {
    /// Gate A: view bounds, stride, alignment.
    GateAViewBounds,
    /// Gate B: ownership, lease, pin lifetimes.
    GateBOwnershipLease,
    /// Gate C: region quota & stream fusion.
    GateCRegionFusion,
    /// Gate D: exact numeric algebra & GPU grid bounds.
    GateDNumericGpu,
    /// Gate E: durable I/O & framing quotas.
    GateEIoFraming,
    /// Gate F: ABI wire/checked-arith & strict FP.
    GateFAbiChecked,
    /// Gate G: work/memory budget & cost model.
    GateGWorkBudget,
}

impl GateId {
    /// Canonical identifier string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GateAViewBounds => "GateA",
            Self::GateBOwnershipLease => "GateB",
            Self::GateCRegionFusion => "GateC",
            Self::GateDNumericGpu => "GateD",
            Self::GateEIoFraming => "GateE",
            Self::GateFAbiChecked => "GateF",
            Self::GateGWorkBudget => "GateG",
        }
    }
}

/// Fail-closed reason a rewrite was rejected and fell back to validated baseline IR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewriteFallbackReason {
    /// No PCO certificate was supplied.
    MissingCertificate,
    /// Certificate was not `OptEvidence::Proved` or `selected == false`.
    UnprovedCertificate,
    /// Certificate kind did not match the requested rewrite category.
    MismatchedCertificateKind,
    /// Calibrated cost model determined scalar fallback is faster or required.
    CostModelRejected,
}

/// Decision for a single candidate rewrite site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RewriteDecision {
    /// Site identifier.
    pub site: String,
    /// Requested rewrite category.
    pub category: RewriteCategory,
    /// True only when both PCO certificate and calibrated cost model approved the rewrite.
    pub applied: bool,
    /// Selected specialization plan when `applied == true`.
    pub plan: SpecializationPlan,
    /// Estimated baseline scalar cycles.
    pub scalar_cycles: u64,
    /// Estimated rewritten cycles.
    pub fast_cycles: u64,
    /// Fallback reason when `applied == false`.
    pub fallback_reason: Option<RewriteFallbackReason>,
}

/// Per-function PCO & cost-model receipt with `Gate A-G` evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionOptReceipt {
    /// PIR function name.
    pub function: String,
    /// Per-site rewrite decisions.
    pub decisions: Vec<RewriteDecision>,
    /// `Gate A-G` evidence status map (`BTreeMap` for deterministic serialization).
    pub gate_evidence: BTreeMap<GateId, OptEvidence>,
}

impl FunctionOptReceipt {
    /// Create a fresh receipt for `function` with all `Gate A-G` initialized to `Unknown`.
    #[must_use]
    pub fn new(function: impl Into<String>) -> Self {
        let mut gate_evidence = BTreeMap::new();
        for gate in [
            GateId::GateAViewBounds,
            GateId::GateBOwnershipLease,
            GateId::GateCRegionFusion,
            GateId::GateDNumericGpu,
            GateId::GateEIoFraming,
            GateId::GateFAbiChecked,
            GateId::GateGWorkBudget,
        ] {
            gate_evidence.insert(gate, OptEvidence::Unknown);
        }
        Self {
            function: function.into(),
            decisions: Vec::new(),
            gate_evidence,
        }
    }

    /// Record a `Gate A-G` evidence verdict.
    pub fn set_gate(&mut self, gate: GateId, evidence: OptEvidence) {
        self.gate_evidence.insert(gate, evidence);
    }

    /// Count applied rewrites.
    #[must_use]
    pub fn applied_count(&self) -> usize {
        self.decisions.iter().filter(|d| d.applied).count()
    }

    /// Count fallbacks.
    #[must_use]
    pub fn fallback_count(&self) -> usize {
        self.decisions.iter().filter(|d| !d.applied).count()
    }

    /// Deterministic JSON representation of this receipt.
    #[must_use]
    pub fn to_json(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::from("{\n");
        let _ = writeln!(out, "  \"function\": \"{}\",", self.function);
        let _ = writeln!(out, "  \"applied_count\": {},", self.applied_count());
        let _ = writeln!(out, "  \"fallback_count\": {},", self.fallback_count());
        out.push_str("  \"gates\": {");
        for (idx, (gate, ev)) in self.gate_evidence.iter().enumerate() {
            if idx > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "\"{}\": \"{}\"", gate.as_str(), ev.as_str());
        }
        out.push_str("},\n  \"decisions\": [");
        for (idx, dec) in self.decisions.iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "{{\"site\":\"{}\",\"category\":\"{}\",\"applied\":{},\"scalar_cycles\":{},\"fast_cycles\":{}}}",
                dec.site,
                dec.category.as_str(),
                dec.applied,
                dec.scalar_cycles,
                dec.fast_cycles
            );
        }
        out.push_str("]\n}\n");
        out
    }
}

/// Evaluate a candidate rewrite against its PCO [`OptCertificate`] and calibrated cost model.
///
/// Fails closed to [`SpecializationPlan::ScalarFallback`] whenever the certificate is
/// missing, unproved, mismatched, or the calibrated cost model rejects profitability.
#[must_use]
pub fn evaluate_rewrite_with_pco(
    site: impl Into<String>,
    category: RewriteCategory,
    cert: Option<&OptCertificate>,
    workload: WorkloadShape,
    cost: CalibratedTargetCost,
) -> RewriteDecision {
    let site = site.into();
    let scalar_cycles = cost.estimate_scalar_cycles(workload.elements);
    let fast_cycles = cost.estimate_fast_cycles(workload.elements);

    let Some(c) = cert else {
        return fallback_decision(
            site,
            category,
            scalar_cycles,
            fast_cycles,
            RewriteFallbackReason::MissingCertificate,
        );
    };
    if c.evidence != OptEvidence::Proved || !c.selected {
        return fallback_decision(
            site,
            category,
            scalar_cycles,
            fast_cycles,
            RewriteFallbackReason::UnprovedCertificate,
        );
    }
    if let Some(req_kind) = category.required_opt_kind()
        && c.kind != req_kind
    {
        return fallback_decision(
            site,
            category,
            scalar_cycles,
            fast_cycles,
            RewriteFallbackReason::MismatchedCertificateKind,
        );
    }

    let plan = select_specialization(cost.model, workload);
    let profitable = fast_cycles < scalar_cycles;
    if category == RewriteCategory::Vectorization
        && (plan == SpecializationPlan::ScalarFallback || !profitable)
    {
        return fallback_decision(
            site,
            category,
            scalar_cycles,
            fast_cycles,
            RewriteFallbackReason::CostModelRejected,
        );
    }
    if !profitable && workload.elements > 0 && category != RewriteCategory::BoundsElision {
        return fallback_decision(
            site,
            category,
            scalar_cycles,
            fast_cycles,
            RewriteFallbackReason::CostModelRejected,
        );
    }

    RewriteDecision {
        site,
        category,
        applied: true,
        plan,
        scalar_cycles,
        fast_cycles,
        fallback_reason: None,
    }
}

fn fallback_decision(
    site: String,
    category: RewriteCategory,
    scalar_cycles: u64,
    fast_cycles: u64,
    reason: RewriteFallbackReason,
) -> RewriteDecision {
    RewriteDecision {
        site,
        category,
        applied: false,
        plan: SpecializationPlan::ScalarFallback,
        scalar_cycles,
        fast_cycles,
        fallback_reason: Some(reason),
    }
}
