//! Signed, fail-closed OTA safety architecture (`Task 9.7`).
//!
//! Models OTA bundles in the hypergraph via three edge kinds (`ota:bundle`,
//! `ota:host_abi_version`, `ota:capability_diff`), provides [`OtaSafetyStrategy`]
//! implementing [`AnalysisStrategy`] to fail closed on capability escalation or
//! host ABI mismatch, and verifies Ed25519 + SLSA atomic A/B swap plans with
//! automatic rollback on any self-check or verification failure.

use crate::packed_csr::PackedCsrGraph;
use crate::sqlite_store::SqliteHyperGraph;
use crate::unified_analyzer::{
    AnalysisConfig, AnalysisContext, AnalysisDomain, AnalysisFinding, AnalysisStrategy, Severity,
};
use prpl_stdlib::pure_modules::jwt_paseto::{ed25519_sign, ed25519_verify};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

/// Edge kind recording a candidate OTA bundle (`ota:bundle`).
pub const EDGE_OTA_BUNDLE: &str = "ota:bundle";
/// Edge kind recording the active host ABI version (`ota:host_abi_version`).
pub const EDGE_OTA_HOST_ABI_VERSION: &str = "ota:host_abi_version";
/// Edge kind recording capability deltas for an OTA bundle (`ota:capability_diff`).
pub const EDGE_OTA_CAPABILITY_DIFF: &str = "ota:capability_diff";
/// Stable strategy identifier for [`OtaSafetyStrategy`].
pub const STRATEGY_OTA_SAFETY: &str = "ota_safety";

/// Active/staging firmware or binary partition slot for atomic A/B updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtaSlot {
    /// Primary slot A.
    SlotA,
    /// Secondary slot B.
    SlotB,
}

impl OtaSlot {
    /// Return the opposite inactive slot for atomic A/B staging.
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::SlotA => Self::SlotB,
            Self::SlotB => Self::SlotA,
        }
    }
}

/// Fail-closed action decided by the atomic A/B OTA planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtaSwapAction {
    /// Signature, ABI, capability diff, and self-check all passed; commit atomic swap.
    CommitAtomicSwap,
    /// At least one invariant failed; keep active slot and roll back staging slot.
    RollbackFailClosed,
}

/// Signed candidate OTA bundle descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtaBundleManifest {
    /// Unique bundle identifier.
    pub bundle_id: String,
    /// Target release version string.
    pub version: String,
    /// Host ABI version required by this bundle.
    pub target_abi_version: u32,
    /// Capabilities requested by the bundle.
    pub required_capabilities: BTreeSet<String>,
    /// 64-hex SHA-256 digest of the update payload.
    pub payload_sha256: String,
    /// 64-hex SHA-256 digest of the SLSA provenance attestation.
    pub slsa_provenance_sha256: String,
    /// 64-hex Ed25519 public key (32 bytes).
    pub ed25519_pubkey_hex: String,
    /// 128-hex Ed25519 signature over canonical bundle signing bytes (64 bytes).
    pub ed25519_sig_hex: String,
}

/// Current host runtime ABI and granted capability policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtaHostState {
    /// Active host ABI version.
    pub host_abi_version: u32,
    /// Capabilities granted to the currently running deployment.
    pub granted_capabilities: BTreeSet<String>,
    /// Currently booted slot.
    pub active_slot: OtaSlot,
    /// Currently running version (preserved on rollback).
    pub active_version: String,
}

/// Deterministic capability difference between host policy and OTA bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtaCapabilityDiff {
    /// Capabilities newly requested by the bundle (not granted on host).
    pub added: BTreeSet<String>,
    /// Capabilities previously granted that the bundle drops.
    pub removed: BTreeSet<String>,
    /// True when `added` is non-empty (fail-closed escalation).
    pub escalated: bool,
}

/// Atomic A/B swap + rollback decision receipt.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtaAtomicSwapPlan {
    /// Candidate staging slot (`host.active_slot.other()`).
    pub target_slot: OtaSlot,
    /// Fallback slot preserved on failure (`host.active_slot`).
    pub rollback_slot: OtaSlot,
    /// Whether Ed25519 signature + SLSA digest verified.
    pub signature_verified: bool,
    /// Whether `bundle.target_abi_version == host.host_abi_version`.
    pub abi_compatible: bool,
    /// Whether the bundle attempted capability escalation.
    pub capability_escalation: bool,
    /// Result of pre-commit atomic A/B self-check.
    pub self_check_passed: bool,
    /// Final fail-closed decision.
    pub action: OtaSwapAction,
    /// Human-readable reason for the decision.
    pub reason: String,
}

/// Build the canonical signing message for an [`OtaBundleManifest`].
#[must_use]
pub fn canonical_ota_signing_bytes(bundle: &OtaBundleManifest) -> Vec<u8> {
    let caps: Vec<&str> = bundle
        .required_capabilities
        .iter()
        .map(String::as_str)
        .collect();
    format!(
        "prpl-ota-v1\n{}\n{}\nabi:{}\ncaps:{}\npayload:{}\nslsa:{}\n",
        bundle.bundle_id,
        bundle.version,
        bundle.target_abi_version,
        caps.join(","),
        bundle.payload_sha256,
        bundle.slsa_provenance_sha256,
    )
    .into_bytes()
}

/// Sign an [`OtaBundleManifest`] with a 32-byte Ed25519 seed, populating `ed25519_sig_hex`.
#[must_use]
pub fn sign_ota_bundle_ed25519(seed: &[u8; 32], bundle: &OtaBundleManifest) -> String {
    let msg = canonical_ota_signing_bytes(bundle);
    let sig = ed25519_sign(seed, &msg);
    hex_encode(&sig)
}

/// Verify Ed25519 signature and SLSA/payload SHA-256 format on an [`OtaBundleManifest`].
#[must_use]
pub fn verify_ota_ed25519_bundle(bundle: &OtaBundleManifest) -> bool {
    if !is_sha256_hex(&bundle.payload_sha256) || !is_sha256_hex(&bundle.slsa_provenance_sha256) {
        return false;
    }
    let Some(pk) = decode_fixed_hex::<32>(&bundle.ed25519_pubkey_hex) else {
        return false;
    };
    let Some(sig) = decode_fixed_hex::<64>(&bundle.ed25519_sig_hex) else {
        return false;
    };
    let msg = canonical_ota_signing_bytes(bundle);
    ed25519_verify(&pk, &msg, &sig)
}

/// Compute the deterministic capability diff between `host` and `bundle`.
#[must_use]
pub fn compute_capability_diff(
    host: &OtaHostState,
    bundle: &OtaBundleManifest,
) -> OtaCapabilityDiff {
    let added: BTreeSet<String> = bundle
        .required_capabilities
        .difference(&host.granted_capabilities)
        .cloned()
        .collect();
    let removed: BTreeSet<String> = host
        .granted_capabilities
        .difference(&bundle.required_capabilities)
        .cloned()
        .collect();
    let escalated = !added.is_empty();
    OtaCapabilityDiff {
        added,
        removed,
        escalated,
    }
}

/// Evaluate an atomic A/B update with Ed25519/SLSA verification, ABI lock, capability-diff
/// enforcement, and self-check rollback.
#[must_use]
pub fn plan_atomic_ab_update(
    host: &OtaHostState,
    bundle: &OtaBundleManifest,
    self_check_passed: bool,
) -> OtaAtomicSwapPlan {
    let sig_ok = verify_ota_ed25519_bundle(bundle);
    let abi_ok = bundle.target_abi_version == host.host_abi_version;
    let diff = compute_capability_diff(host, bundle);
    let (action, reason) = if !sig_ok {
        (
            OtaSwapAction::RollbackFailClosed,
            "Ed25519 signature or SLSA digest verification failed".to_owned(),
        )
    } else if !abi_ok {
        (
            OtaSwapAction::RollbackFailClosed,
            format!(
                "host ABI mismatch: host={} bundle={}",
                host.host_abi_version, bundle.target_abi_version
            ),
        )
    } else if diff.escalated {
        (
            OtaSwapAction::RollbackFailClosed,
            format!(
                "capability escalation rejected: {:?}",
                diff.added.iter().collect::<Vec<_>>()
            ),
        )
    } else if !self_check_passed {
        (
            OtaSwapAction::RollbackFailClosed,
            "staging slot self-check failed; rolled back to active slot".to_owned(),
        )
    } else {
        (
            OtaSwapAction::CommitAtomicSwap,
            format!(
                "verified Ed25519+SLSA swap to {:?}",
                host.active_slot.other()
            ),
        )
    };
    OtaAtomicSwapPlan {
        target_slot: host.active_slot.other(),
        rollback_slot: host.active_slot,
        signature_verified: sig_ok,
        abi_compatible: abi_ok,
        capability_escalation: diff.escalated,
        self_check_passed,
        action,
        reason,
    }
}

/// Record `ota:host_abi_version`, `ota:bundle`, and `ota:capability_diff` edges into `store`.
pub fn record_ota_bundle_edges(
    store: &SqliteHyperGraph,
    host: &OtaHostState,
    bundle: &OtaBundleManifest,
) -> io::Result<OtaCapabilityDiff> {
    let diff = compute_capability_diff(host, bundle);
    let sig_ok = verify_ota_ed25519_bundle(bundle);
    let host_abi_key = format!("host_abi:{}", host.host_abi_version);
    let bundle_key = format!("bundle:{}", bundle.bundle_id);
    let bundle_abi_key = format!("abi:{}", bundle.target_abi_version);
    let sig_key = if sig_ok {
        "sig:verified"
    } else {
        "sig:invalid"
    };
    let esc_key = if diff.escalated {
        "escalated:true"
    } else {
        "escalated:false"
    };
    let added_csv = diff.added.iter().cloned().collect::<Vec<_>>().join(",");
    let added_key = format!("added:{added_csv}");

    store
        .record_edge(&[EDGE_OTA_HOST_ABI_VERSION, &host_abi_key], 1, 0)
        .map_err(sqlite_io)?;
    store
        .record_edge(
            &[EDGE_OTA_BUNDLE, &bundle_key, &bundle_abi_key, sig_key],
            1,
            0,
        )
        .map_err(sqlite_io)?;
    store
        .record_edge(
            &[EDGE_OTA_CAPABILITY_DIFF, &bundle_key, esc_key, &added_key],
            1,
            0,
        )
        .map_err(sqlite_io)?;
    Ok(diff)
}

/// Fail-closed unified-analyzer strategy checking `ota:bundle`, `ota:host_abi_version`,
/// and `ota:capability_diff` edges in [`PackedCsrGraph`].
pub struct OtaSafetyStrategy;

impl AnalysisStrategy for OtaSafetyStrategy {
    fn id(&self) -> &'static str {
        STRATEGY_OTA_SAFETY
    }

    fn domain(&self) -> AnalysisDomain {
        AnalysisDomain::SastCxast
    }

    fn evaluate(
        &self,
        ctx: &AnalysisContext,
        _cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>> {
        Ok(evaluate_ota_csr(&ctx.csr))
    }
}

/// Evaluate OTA safety invariants directly over a [`PackedCsrGraph`].
///
/// Zero overhead on repositories without `ota:*` edges.
#[must_use]
pub fn evaluate_ota_csr(csr: &PackedCsrGraph) -> Vec<AnalysisFinding> {
    let mut findings = Vec::new();
    let host_abi = resolve_host_abi(csr);
    check_ota_bundles(csr, host_abi.as_deref(), &mut findings);
    check_ota_capability_diffs(csr, &mut findings);
    findings
}

fn resolve_host_abi(csr: &PackedCsrGraph) -> Option<String> {
    let kind_ord = *csr.key_to_node_ord.get(EDGE_OTA_HOST_ABI_VERSION)?;
    for &(edge_ord, pos) in csr.edges_for_node(kind_ord) {
        if pos == 0
            && let Some(raw) = edge_slot(csr, edge_ord, 1)
            && let Some(ver) = raw.strip_prefix("host_abi:")
        {
            return Some(ver.to_owned());
        }
    }
    None
}

fn check_ota_bundles(
    csr: &PackedCsrGraph,
    host_abi: Option<&str>,
    findings: &mut Vec<AnalysisFinding>,
) {
    let Some(&kind_ord) = csr.key_to_node_ord.get(EDGE_OTA_BUNDLE) else {
        return;
    };
    let mut seen: BTreeMap<String, (String, String)> = BTreeMap::new();
    for &(edge_ord, pos) in csr.edges_for_node(kind_ord) {
        if pos != 0 {
            continue;
        }
        let bundle = edge_slot(csr, edge_ord, 1).unwrap_or("bundle:unknown");
        let abi = edge_slot(csr, edge_ord, 2)
            .and_then(|s| s.strip_prefix("abi:"))
            .unwrap_or("unknown");
        let sig = edge_slot(csr, edge_ord, 3).unwrap_or("sig:invalid");
        seen.insert(bundle.to_owned(), (abi.to_owned(), sig.to_owned()));
    }
    for (bundle, (abi, sig)) in seen {
        if sig != "sig:verified" {
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::SastCxast,
                severity: Severity::Critical,
                rule: "ota_signature_invalid".to_owned(),
                subject: bundle.clone(),
                detail: format!(
                    "OTA bundle `{bundle}` failed Ed25519/SLSA signature verification ({sig})"
                ),
            });
        }
        if let Some(expected_abi) = host_abi
            && abi != expected_abi
        {
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::SastCxast,
                severity: Severity::Critical,
                rule: "ota_abi_break".to_owned(),
                subject: bundle,
                detail: format!(
                    "OTA bundle ABI `{abi}` does not match host ABI `{expected_abi}` (fail-closed)"
                ),
            });
        }
    }
}

fn check_ota_capability_diffs(csr: &PackedCsrGraph, findings: &mut Vec<AnalysisFinding>) {
    let Some(&kind_ord) = csr.key_to_node_ord.get(EDGE_OTA_CAPABILITY_DIFF) else {
        return;
    };
    for &(edge_ord, pos) in csr.edges_for_node(kind_ord) {
        if pos != 0 {
            continue;
        }
        let bundle = edge_slot(csr, edge_ord, 1).unwrap_or("bundle:unknown");
        let esc = edge_slot(csr, edge_ord, 2).unwrap_or("escalated:true");
        let added = edge_slot(csr, edge_ord, 3).unwrap_or("added:");
        if esc == "escalated:true" {
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::SastCxast,
                severity: Severity::Critical,
                rule: "ota_capability_escalation".to_owned(),
                subject: bundle.to_owned(),
                detail: format!(
                    "OTA bundle `{bundle}` requests ungranted capabilities ({added}); rejected fail-closed"
                ),
            });
        }
    }
}

fn edge_slot(csr: &PackedCsrGraph, edge_ord: u32, slot: u16) -> Option<&str> {
    csr.nodes_for_edge(edge_ord)
        .iter()
        .find(|&&(_, p)| p == slot)
        .and_then(|&(n_ord, _)| csr.node_keys.get(n_ord as usize))
        .map(String::as_str)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn decode_fixed_hex<const N: usize>(hex: &str) -> Option<[u8; N]> {
    if hex.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for (i, dst) in out.iter_mut().enumerate() {
        *dst = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn hex_encode(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn sqlite_io(err: rusqlite::Error) -> io::Error {
    io::Error::other(err)
}
