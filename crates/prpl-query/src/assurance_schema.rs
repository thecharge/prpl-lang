//! Opt-in hypergraph & `HyperVec` pre-handoff assurance schema (`Task 9.6`).
//!
//! Adds four opt-in domain namespaces (`hw:*`, `emb:*`, `ui:*`, `ext:*`), typed assurance
//! receipts (`HwRtlAssurance`, `EmbBudgetAssurance`, `UiDesignAssurance`,
//! `ExtHandoffProvenance`), and 64-dim SQ8 `HyperVec` families (`hw_rtl_v1`,
//! `emb_target_v1`, `ui_design_v1`, `ext_handoff_v1`).
//!
//! Pure-software repositories pay `0 ms` overhead: [`evaluate_assurance_opt_in`] checks
//! whether any `hw:*`, `emb:*`, `ui:*`, or `ext:*` node is present before doing any work.

use crate::packed_csr::PackedCsrGraph;
use crate::repo_index::GateViolation;
use crate::sqlite_store::SqliteHyperGraph;
use crate::vector_embed::{NodeVectorRecord, quantize_sq8};
use prpl_constants::graph::HYPERVEC_DIM;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io;

/// Edge kind for hardware RTL assurance (`hw:*`).
pub const EDGE_HW_RTL_ASSURANCE: &str = "hw:rtl_assurance";
/// Edge kind for hardware clock-domain crossing verification (`hw:*`).
pub const EDGE_HW_CLOCK_DOMAIN: &str = "hw:clock_domain";
/// Edge kind for embedded memory/stack budget assurance (`emb:*`).
pub const EDGE_EMB_BUDGET_ASSURANCE: &str = "emb:budget_assurance";
/// Edge kind for UI design-system formal assurance (`ui:*`).
pub const EDGE_UI_DESIGN_ASSURANCE: &str = "ui:design_assurance";
/// Edge kind for external tool/artifact handoff provenance (`ext:*`).
pub const EDGE_EXT_HANDOFF_PROVENANCE: &str = "ext:handoff_provenance";

/// 64-dim SQ8 `HyperVec` family for hardware RTL assurance receipts.
pub const VEC_KIND_HW_RTL: &str = "hw_rtl_v1";
/// 64-dim SQ8 `HyperVec` family for embedded target budget receipts.
pub const VEC_KIND_EMB_TARGET: &str = "emb_target_v1";
/// 64-dim SQ8 `HyperVec` family for UI design-system formal receipts.
pub const VEC_KIND_UI_DESIGN: &str = "ui_design_v1";
/// 64-dim SQ8 `HyperVec` family for external handoff provenance receipts.
pub const VEC_KIND_EXT_HANDOFF: &str = "ext_handoff_v1";

/// Hardware RTL pre-handoff assurance record (`hw:*`, `hw_rtl_v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HwRtlAssurance {
    /// Top-level `SystemVerilog` module name.
    pub module_name: String,
    /// Target FPGA/ASIC board or PDK identifier.
    pub target_board: String,
    /// Declared clock domains (deterministic set).
    pub clock_domains: BTreeSet<String>,
    /// Number of CDC crossings verified with synchronizers.
    pub cdc_crossings_verified: u32,
    /// True when static latch-free check passed.
    pub latch_free: bool,
    /// True when Tarjan combinational-loop check passed.
    pub comb_loop_free: bool,
    /// 64-hex SHA-256 of emitted deterministic `SystemVerilog`.
    pub sv_sha256: String,
    /// Honest evidence level (`PROVED`, `BOUNDED`, `TESTED`, `FAILED`).
    pub evidence: String,
}

/// Embedded MCU budget assurance record (`emb:*`, `emb_target_v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbBudgetAssurance {
    /// Board selector or name (e.g. `st/stm32f4`).
    pub board: String,
    /// Bare-metal target triple (e.g. `thumb-freestanding-eabi`).
    pub target: String,
    /// 64-hex SHA-256 of compiled ELF object.
    pub object_sha256: String,
    /// Static `fixed_slab` allocation in bytes.
    pub slab_bytes: u64,
    /// Total board SRAM capacity in bytes.
    pub ram_bytes: u64,
    /// Worst-case stack usage in bytes.
    pub worst_case_stack_bytes: u64,
    /// Board stack reservation budget in bytes.
    pub stack_budget_bytes: u64,
    /// True when `nm -u` confirmed zero OS syscalls.
    pub zero_syscalls: bool,
    /// Honest evidence level (`PROVED`, `BOUNDED`, `TESTED`, `FAILED`).
    pub evidence: String,
}

/// UI design-system formal verification record (`ui:*`, `ui_design_v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiDesignAssurance {
    /// Design system or surface identifier.
    pub design_system: String,
    /// WCAG conformance target (`AA` or `AAA`).
    pub wcag_level: String,
    /// Minimum proved contrast ratio scaled by 100 (e.g. `450` = `4.50:1`).
    pub min_contrast_ratio_x100: u32,
    /// True when D-pad/keyboard focus graph is proved trap-free.
    pub focus_trap_free: bool,
    /// True when all viewports stay within safe-area insets.
    pub safe_area_verified: bool,
    /// 64-hex SHA-256 of verified `tokens.json`.
    pub tokens_sha256: String,
    /// Honest evidence level (`PROVED`, `BOUNDED`, `TESTED`, `FAILED`).
    pub evidence: String,
}

/// External artifact handoff provenance record (`ext:*`, `ext_handoff_v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtHandoffProvenance {
    /// Logical artifact identifier.
    pub artifact_id: String,
    /// External producer tool name (e.g. `oss-cad-suite`, `qemu`, `renode`).
    pub producer_tool: String,
    /// Producer version string.
    pub producer_version: String,
    /// 64-hex SHA-256 of the produced artifact.
    pub artifact_sha256: String,
    /// 64-hex SHA-256 of the accompanying verification receipt.
    pub receipt_sha256: String,
    /// Handoff domain (`hw`, `emb`, `ui`, `gpu`, `mobile`).
    pub domain: String,
    /// Honest evidence level (`PROVED`, `BOUNDED`, `TESTED`, `FAILED`).
    pub evidence: String,
}

/// Tagged union of all four pre-handoff assurance receipt families.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AssuranceReceipt {
    /// Hardware RTL assurance (`hw:*`).
    HwRtl(HwRtlAssurance),
    /// Embedded target budget assurance (`emb:*`).
    EmbBudget(EmbBudgetAssurance),
    /// UI design-system formal assurance (`ui:*`).
    UiDesign(UiDesignAssurance),
    /// External handoff provenance (`ext:*`).
    ExtHandoff(ExtHandoffProvenance),
}

/// Summary returned after ingesting a receipt into `SqliteHyperGraph`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestReceiptSummary {
    /// Receipt family kind (`hw_rtl`, `emb_budget`, `ui_design`, `ext_handoff`).
    pub kind: String,
    /// Primary hypergraph node key written.
    pub node_key: String,
    /// 64-dim SQ8 `HyperVec` family written.
    pub vec_kind: String,
    /// Number of hyperedges recorded.
    pub edges_written: usize,
    /// Number of 64-dim SQ8 vectors written.
    pub vectors_written: usize,
    /// Whether all fail-closed assurance invariants passed.
    pub passed: bool,
    /// Evidence string recorded on the edge.
    pub evidence: String,
}

/// Parse JSON (either tagged [`AssuranceReceipt`] or raw `prpl.chip-assurance.v1`) and ingest
/// its edges and 64-dim SQ8 `HyperVec` embedding into `store`.
pub fn ingest_assurance_receipt_json(
    store: &mut SqliteHyperGraph,
    raw_json: &str,
) -> io::Result<IngestReceiptSummary> {
    let receipt = parse_assurance_receipt_json(raw_json)?;
    ingest_assurance_receipt(store, &receipt)
}

/// Parse a JSON string into an [`AssuranceReceipt`], also accepting `prpl.chip-assurance.v1`.
pub fn parse_assurance_receipt_json(raw_json: &str) -> io::Result<AssuranceReceipt> {
    if let Ok(parsed) = serde_json::from_str::<AssuranceReceipt>(raw_json) {
        return Ok(parsed);
    }
    let val: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if val.get("schema").and_then(serde_json::Value::as_str) == Some("prpl.chip-assurance.v1") {
        let slab = val
            .get("slab_bytes")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let stack = val
            .get("worst_case_stack_bytes")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let budget = val
            .get("stack_budget_bytes")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(stack);
        let emb = EmbBudgetAssurance {
            board: val
                .get("object_file")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("embedded")
                .to_owned(),
            target: val
                .get("target")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown")
                .to_owned(),
            object_sha256: val
                .get("object_sha256")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned(),
            slab_bytes: slab,
            ram_bytes: slab.saturating_add(budget),
            worst_case_stack_bytes: stack,
            stack_budget_bytes: budget,
            zero_syscalls: val
                .pointer("/checks/zero_syscalls")
                .and_then(serde_json::Value::as_str)
                == Some("PROVED"),
            evidence: val
                .get("evidence")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("FAILED")
                .to_owned(),
        };
        return Ok(AssuranceReceipt::EmbBudget(emb));
    }
    Err(io::Error::from(io::ErrorKind::InvalidData))
}

/// Ingest a typed [`AssuranceReceipt`] into `store` with its hyperedges and 64-dim SQ8 vector.
pub fn ingest_assurance_receipt(
    store: &mut SqliteHyperGraph,
    receipt: &AssuranceReceipt,
) -> io::Result<IngestReceiptSummary> {
    match receipt {
        AssuranceReceipt::HwRtl(hw) => ingest_hw_rtl(store, hw),
        AssuranceReceipt::EmbBudget(emb) => ingest_emb_budget(store, emb),
        AssuranceReceipt::UiDesign(ui) => ingest_ui_design(store, ui),
        AssuranceReceipt::ExtHandoff(ext) => ingest_ext_handoff(store, ext),
    }
}

fn ingest_hw_rtl(
    store: &mut SqliteHyperGraph,
    hw: &HwRtlAssurance,
) -> io::Result<IngestReceiptSummary> {
    let passed = hw.latch_free && hw.comb_loop_free && is_sha256_hex(&hw.sv_sha256);
    let status = if passed { "pass" } else { "fail" };
    let node_key = format!("hw:module:{}", hw.module_name);
    let board_key = format!("hw:board:{}", hw.target_board);
    let sha_key = format!("sha256:{}", hw.sv_sha256);
    let status_key = format!("status:{status}");
    let ev_key = format!("evidence:{}", hw.evidence);

    store
        .record_edge(
            &[
                EDGE_HW_RTL_ASSURANCE,
                &node_key,
                &board_key,
                &sha_key,
                &status_key,
                &ev_key,
            ],
            1,
            0,
        )
        .map_err(sqlite_io)?;
    let mut edges_written = 1usize;
    for domain in &hw.clock_domains {
        let dom_key = format!("hw:clk:{domain}");
        store
            .record_edge(&[EDGE_HW_CLOCK_DOMAIN, &node_key, &dom_key], 1, 0)
            .map_err(sqlite_io)?;
        edges_written += 1;
    }
    let vec = embed_hw_rtl(hw);
    store.flush_vectors(&[vec])?;
    Ok(IngestReceiptSummary {
        kind: "hw_rtl".to_owned(),
        node_key,
        vec_kind: VEC_KIND_HW_RTL.to_owned(),
        edges_written,
        vectors_written: 1,
        passed,
        evidence: hw.evidence.clone(),
    })
}

fn ingest_emb_budget(
    store: &mut SqliteHyperGraph,
    emb: &EmbBudgetAssurance,
) -> io::Result<IngestReceiptSummary> {
    let passed = emb.zero_syscalls
        && emb.worst_case_stack_bytes <= emb.stack_budget_bytes
        && emb.slab_bytes.saturating_add(emb.stack_budget_bytes) <= emb.ram_bytes
        && is_sha256_hex(&emb.object_sha256);
    let status = if passed { "pass" } else { "fail" };
    let node_key = format!("emb:board:{}", emb.board);
    let target_key = format!("emb:target:{}", emb.target);
    let sha_key = format!("sha256:{}", emb.object_sha256);
    let status_key = format!("status:{status}");
    let ev_key = format!("evidence:{}", emb.evidence);

    store
        .record_edge(
            &[
                EDGE_EMB_BUDGET_ASSURANCE,
                &node_key,
                &target_key,
                &sha_key,
                &status_key,
                &ev_key,
            ],
            1,
            0,
        )
        .map_err(sqlite_io)?;
    let vec = embed_emb_budget(emb);
    store.flush_vectors(&[vec])?;
    Ok(IngestReceiptSummary {
        kind: "emb_budget".to_owned(),
        node_key,
        vec_kind: VEC_KIND_EMB_TARGET.to_owned(),
        edges_written: 1,
        vectors_written: 1,
        passed,
        evidence: emb.evidence.clone(),
    })
}

fn ingest_ui_design(
    store: &mut SqliteHyperGraph,
    ui: &UiDesignAssurance,
) -> io::Result<IngestReceiptSummary> {
    let min_req = if ui.wcag_level.eq_ignore_ascii_case("AAA") {
        700
    } else {
        450
    };
    let passed = ui.focus_trap_free
        && ui.safe_area_verified
        && ui.min_contrast_ratio_x100 >= min_req
        && is_sha256_hex(&ui.tokens_sha256);
    let status = if passed { "pass" } else { "fail" };
    let node_key = format!("ui:system:{}", ui.design_system);
    let wcag_key = format!("ui:wcag:{}", ui.wcag_level);
    let sha_key = format!("sha256:{}", ui.tokens_sha256);
    let status_key = format!("status:{status}");
    let ev_key = format!("evidence:{}", ui.evidence);

    store
        .record_edge(
            &[
                EDGE_UI_DESIGN_ASSURANCE,
                &node_key,
                &wcag_key,
                &sha_key,
                &status_key,
                &ev_key,
            ],
            1,
            0,
        )
        .map_err(sqlite_io)?;
    let vec = embed_ui_design(ui);
    store.flush_vectors(&[vec])?;
    Ok(IngestReceiptSummary {
        kind: "ui_design".to_owned(),
        node_key,
        vec_kind: VEC_KIND_UI_DESIGN.to_owned(),
        edges_written: 1,
        vectors_written: 1,
        passed,
        evidence: ui.evidence.clone(),
    })
}

fn ingest_ext_handoff(
    store: &mut SqliteHyperGraph,
    ext: &ExtHandoffProvenance,
) -> io::Result<IngestReceiptSummary> {
    let passed = !ext.producer_tool.is_empty()
        && is_sha256_hex(&ext.artifact_sha256)
        && is_sha256_hex(&ext.receipt_sha256);
    let status = if passed { "pass" } else { "fail" };
    let node_key = format!("ext:artifact:{}", ext.artifact_id);
    let tool_key = format!("ext:tool:{}@{}", ext.producer_tool, ext.producer_version);
    let sha_key = format!("sha256:{}", ext.artifact_sha256);
    let status_key = format!("status:{status}");
    let ev_key = format!("evidence:{}", ext.evidence);

    store
        .record_edge(
            &[
                EDGE_EXT_HANDOFF_PROVENANCE,
                &node_key,
                &tool_key,
                &sha_key,
                &status_key,
                &ev_key,
            ],
            1,
            0,
        )
        .map_err(sqlite_io)?;
    let vec = embed_ext_handoff(ext);
    store.flush_vectors(&[vec])?;
    Ok(IngestReceiptSummary {
        kind: "ext_handoff".to_owned(),
        node_key,
        vec_kind: VEC_KIND_EXT_HANDOFF.to_owned(),
        edges_written: 1,
        vectors_written: 1,
        passed,
        evidence: ext.evidence.clone(),
    })
}

/// Deterministically embed [`HwRtlAssurance`] into a 64-dim SQ8 `hw_rtl_v1` record.
#[must_use]
pub fn embed_hw_rtl(hw: &HwRtlAssurance) -> NodeVectorRecord {
    let mut raw = hash_seed_features(&format!("hw:{}:{}", hw.module_name, hw.target_board));
    #[allow(clippy::cast_precision_loss)]
    {
        raw[56] = hw.clock_domains.len() as f32;
        raw[57] = f32::from(u8::from(hw.latch_free));
        raw[58] = f32::from(u8::from(hw.comb_loop_free));
        raw[59] = (hw.cdc_crossings_verified as f32).ln_1p();
    }
    NodeVectorRecord {
        node_key: format!("hw:module:{}", hw.module_name),
        vec_kind: VEC_KIND_HW_RTL.to_owned(),
        qvec: quantize_sq8(&raw),
        body_t2_hash: hw.sv_sha256.clone(),
    }
}

/// Deterministically embed [`EmbBudgetAssurance`] into a 64-dim SQ8 `emb_target_v1` record.
#[must_use]
pub fn embed_emb_budget(emb: &EmbBudgetAssurance) -> NodeVectorRecord {
    let mut raw = hash_seed_features(&format!("emb:{}:{}", emb.board, emb.target));
    #[allow(clippy::cast_precision_loss)]
    {
        raw[56] = (emb.slab_bytes as f32).ln_1p();
        raw[57] = (emb.ram_bytes as f32).ln_1p();
        raw[58] = (emb.worst_case_stack_bytes as f32).ln_1p();
        raw[59] = f32::from(u8::from(emb.zero_syscalls));
    }
    NodeVectorRecord {
        node_key: format!("emb:board:{}", emb.board),
        vec_kind: VEC_KIND_EMB_TARGET.to_owned(),
        qvec: quantize_sq8(&raw),
        body_t2_hash: emb.object_sha256.clone(),
    }
}

/// Deterministically embed [`UiDesignAssurance`] into a 64-dim SQ8 `ui_design_v1` record.
#[must_use]
pub fn embed_ui_design(ui: &UiDesignAssurance) -> NodeVectorRecord {
    let mut raw = hash_seed_features(&format!("ui:{}:{}", ui.design_system, ui.wcag_level));
    #[allow(clippy::cast_precision_loss)]
    {
        raw[56] = (ui.min_contrast_ratio_x100 as f32) / 100.0;
        raw[57] = f32::from(u8::from(ui.focus_trap_free));
        raw[58] = f32::from(u8::from(ui.safe_area_verified));
    }
    NodeVectorRecord {
        node_key: format!("ui:system:{}", ui.design_system),
        vec_kind: VEC_KIND_UI_DESIGN.to_owned(),
        qvec: quantize_sq8(&raw),
        body_t2_hash: ui.tokens_sha256.clone(),
    }
}

/// Deterministically embed [`ExtHandoffProvenance`] into a 64-dim SQ8 `ext_handoff_v1` record.
#[must_use]
pub fn embed_ext_handoff(ext: &ExtHandoffProvenance) -> NodeVectorRecord {
    let mut raw = hash_seed_features(&format!(
        "ext:{}:{}:{}",
        ext.domain, ext.producer_tool, ext.producer_version
    ));
    raw[56] = 1.0;
    NodeVectorRecord {
        node_key: format!("ext:artifact:{}", ext.artifact_id),
        vec_kind: VEC_KIND_EXT_HANDOFF.to_owned(),
        qvec: quantize_sq8(&raw),
        body_t2_hash: ext.artifact_sha256.clone(),
    }
}

/// Opt-in assurance gate over a [`PackedCsrGraph`].
///
/// Guarantees `0 ms` overhead on pure-software repositories by checking for the four
/// assurance edge-kind nodes via `O(1)` hash lookups before scanning any edges.
#[must_use]
pub fn evaluate_assurance_opt_in(csr: &PackedCsrGraph) -> Vec<GateViolation> {
    const KINDS: [&str; 4] = [
        EDGE_HW_RTL_ASSURANCE,
        EDGE_EMB_BUDGET_ASSURANCE,
        EDGE_UI_DESIGN_ASSURANCE,
        EDGE_EXT_HANDOFF_PROVENANCE,
    ];
    let mut violations = Vec::new();
    for kind in KINDS {
        let Some(&kind_ord) = csr.key_to_node_ord.get(kind) else {
            continue;
        };
        for &(edge_ord, pos) in csr.edges_for_node(kind_ord) {
            if pos != 0 {
                continue;
            }
            let subject = edge_slot(csr, edge_ord, 1).unwrap_or("unknown");
            let status = edge_slot(csr, edge_ord, 4).unwrap_or("status:fail");
            if status != "status:pass" {
                violations.push(GateViolation {
                    rule: format!("assurance_{}", kind.replace(':', "_")),
                    subject: subject.to_owned(),
                    detail: format!("pre-handoff assurance edge `{kind}` failed closed ({status})"),
                });
            }
        }
    }
    violations
}

fn edge_slot(csr: &PackedCsrGraph, edge_ord: u32, slot: u16) -> Option<&str> {
    csr.nodes_for_edge(edge_ord)
        .iter()
        .find(|&&(_, p)| p == slot)
        .and_then(|&(n_ord, _)| csr.node_keys.get(n_ord as usize))
        .map(String::as_str)
}

fn hash_seed_features(label: &str) -> [f32; HYPERVEC_DIM] {
    let digest = Sha256::digest(label.as_bytes());
    let mut raw = [0.0f32; HYPERVEC_DIM];
    for (i, &b) in digest.iter().enumerate() {
        raw[i] = f32::from(b) / 255.0;
        raw[i + 24] = f32::from(b ^ 0x5A) / 255.0;
    }
    raw
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn sqlite_io(err: rusqlite::Error) -> io::Error {
    io::Error::other(err)
}
