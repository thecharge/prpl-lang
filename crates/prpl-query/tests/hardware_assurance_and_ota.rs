//! Integration tests for opt-in hardware/embedded/UI/external assurance schema (`Task 9.6`)
//! and signed fail-closed OTA safety architecture (`Task 9.7`).

use prpl_query::SqliteHyperGraph;
use prpl_query::assurance_schema::{
    AssuranceReceipt, EmbBudgetAssurance, ExtHandoffProvenance, HwRtlAssurance, UiDesignAssurance,
    VEC_KIND_EMB_TARGET, VEC_KIND_EXT_HANDOFF, VEC_KIND_HW_RTL, VEC_KIND_UI_DESIGN,
    evaluate_assurance_opt_in, ingest_assurance_receipt, ingest_assurance_receipt_json,
};
use prpl_query::ota_safety::{
    OtaBundleManifest, OtaHostState, OtaSafetyStrategy, OtaSlot, OtaSwapAction, evaluate_ota_csr,
    plan_atomic_ab_update, record_ota_bundle_edges, sign_ota_bundle_ed25519,
    verify_ota_ed25519_bundle,
};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::unified_analyzer::{AnalysisConfig, AnalysisPipeline, AnalysisRegistry};
use prpl_stdlib::pure_modules::jwt_paseto::ed25519_pubkey;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_{tag}_{}", prpl_query::uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hex64(ch: char) -> String {
    std::iter::repeat_n(ch, 64).collect()
}

fn hex_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

#[test]
fn hw_rtl_emb_budget_ui_design_ext_handoff_ingest_and_zero_overhead() {
    let dir = TempDir::new("hw_assurance");
    let mut store = SqliteHyperGraph::open(&dir.path().join("pure_sw.sqlite")).unwrap();
    store
        .record_edge(&["idx:file", "file:src/main.prpl", "crate:app"], 1, 0)
        .unwrap();
    let sw_csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    assert!(
        evaluate_assurance_opt_in(&sw_csr).is_empty(),
        "pure-software repo must incur 0 findings / 0 overhead"
    );

    let hw = HwRtlAssurance {
        module_name: "uart_tx".into(),
        target_board: "ice40_hx8k".into(),
        clock_domains: BTreeSet::from(["clk_sys".into(), "clk_uart".into()]),
        cdc_crossings_verified: 2,
        latch_free: true,
        comb_loop_free: true,
        sv_sha256: hex64('a'),
        evidence: "PROVED".into(),
    };
    let s_hw = ingest_assurance_receipt(&mut store, &AssuranceReceipt::HwRtl(hw)).unwrap();
    assert!(s_hw.passed);
    assert_eq!(s_hw.vec_kind, VEC_KIND_HW_RTL);
    assert_eq!(s_hw.edges_written, 3);

    let emb = EmbBudgetAssurance {
        board: "st/stm32f4".into(),
        target: "thumb-freestanding-eabi".into(),
        object_sha256: hex64('b'),
        slab_bytes: 32_768,
        ram_bytes: 131_072,
        worst_case_stack_bytes: 1024,
        stack_budget_bytes: 4096,
        zero_syscalls: true,
        evidence: "PROVED".into(),
    };
    let s_emb = ingest_assurance_receipt(&mut store, &AssuranceReceipt::EmbBudget(emb)).unwrap();
    assert!(s_emb.passed);
    assert_eq!(s_emb.vec_kind, VEC_KIND_EMB_TARGET);

    let ui = UiDesignAssurance {
        design_system: "prpl_design".into(),
        wcag_level: "AAA".into(),
        min_contrast_ratio_x100: 740,
        focus_trap_free: true,
        safe_area_verified: true,
        tokens_sha256: hex64('c'),
        evidence: "PROVED".into(),
    };
    let s_ui = ingest_assurance_receipt(&mut store, &AssuranceReceipt::UiDesign(ui)).unwrap();
    assert!(s_ui.passed);
    assert_eq!(s_ui.vec_kind, VEC_KIND_UI_DESIGN);

    let ext = ExtHandoffProvenance {
        artifact_id: "uart_tx.sv".into(),
        producer_tool: "oss-cad-suite".into(),
        producer_version: "2026-01-01".into(),
        artifact_sha256: hex64('d'),
        receipt_sha256: hex64('e'),
        domain: "hw".into(),
        evidence: "BOUNDED".into(),
    };
    let s_ext = ingest_assurance_receipt(&mut store, &AssuranceReceipt::ExtHandoff(ext)).unwrap();
    assert!(s_ext.passed);
    assert_eq!(s_ext.vec_kind, VEC_KIND_EXT_HANDOFF);

    let csr_ok = PackedCsrGraph::from_sqlite(&store).unwrap();
    assert!(evaluate_assurance_opt_in(&csr_ok).is_empty());

    // Negative control: chip-assurance.json with stack overflow fails closed.
    let bad_chip = format!(
        "{{\"schema\":\"prpl.chip-assurance.v1\",\"evidence\":\"FAILED\",\"target\":\"thumb-freestanding-eabi\",\"object_file\":\"bad.o\",\"object_sha256\":\"{}\",\"slab_bytes\":8192,\"worst_case_stack_bytes\":5000,\"stack_budget_bytes\":4096,\"checks\":{{\"zero_syscalls\":\"PROVED\"}}}}",
        hex64('f')
    );
    let s_bad = ingest_assurance_receipt_json(&mut store, &bad_chip).unwrap();
    assert!(!s_bad.passed);
    let csr_bad = PackedCsrGraph::from_sqlite(&store).unwrap();
    let violations = evaluate_assurance_opt_in(&csr_bad);
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].rule, "assurance_emb_budget_assurance");
}

fn make_signed_ota_fixture() -> ([u8; 32], OtaHostState, OtaBundleManifest) {
    let seed = [0x42u8; 32];
    let pubkey = ed25519_pubkey(&seed);
    let host = OtaHostState {
        host_abi_version: 2,
        granted_capabilities: BTreeSet::from(["net.https".into(), "fs.read".into()]),
        active_slot: OtaSlot::SlotA,
        active_version: "1.0.0".into(),
    };
    let mut good = OtaBundleManifest {
        bundle_id: "rel-1.0.1".into(),
        version: "1.0.1".into(),
        target_abi_version: 2,
        required_capabilities: BTreeSet::from(["net.https".into()]),
        payload_sha256: hex64('1'),
        slsa_provenance_sha256: hex64('2'),
        ed25519_pubkey_hex: hex_bytes(&pubkey),
        ed25519_sig_hex: String::new(),
    };
    good.ed25519_sig_hex = sign_ota_bundle_ed25519(&seed, &good);
    (seed, host, good)
}

#[test]
fn ota_atomic_ab_swap_and_tamper_rollback() {
    let (_seed, host, good) = make_signed_ota_fixture();
    assert!(verify_ota_ed25519_bundle(&good));

    let swap_ok = plan_atomic_ab_update(&host, &good, true);
    assert_eq!(swap_ok.action, OtaSwapAction::CommitAtomicSwap);
    assert_eq!(swap_ok.target_slot, OtaSlot::SlotB);
    assert_eq!(swap_ok.rollback_slot, OtaSlot::SlotA);

    let swap_selfcheck_fail = plan_atomic_ab_update(&host, &good, false);
    assert_eq!(
        swap_selfcheck_fail.action,
        OtaSwapAction::RollbackFailClosed
    );

    let mut tampered = good;
    tampered.payload_sha256 = hex64('9');
    assert!(!verify_ota_ed25519_bundle(&tampered));
    assert_eq!(
        plan_atomic_ab_update(&host, &tampered, true).action,
        OtaSwapAction::RollbackFailClosed
    );
}

#[test]
fn ota_safety_rejects_capability_escalation_and_abi_break() {
    let (seed, host, mut bad) = make_signed_ota_fixture();
    bad.bundle_id = "rel-bad-2.0.0".into();
    bad.target_abi_version = 3;
    bad.required_capabilities.insert("os.exec".into());
    bad.ed25519_sig_hex = sign_ota_bundle_ed25519(&seed, &bad);

    let plan_bad = plan_atomic_ab_update(&host, &bad, true);
    assert_eq!(plan_bad.action, OtaSwapAction::RollbackFailClosed);
    assert!(!plan_bad.abi_compatible);
    assert!(plan_bad.capability_escalation);

    let dir = TempDir::new("hw_assurance");
    let store = SqliteHyperGraph::open(&dir.path().join("ota.sqlite")).unwrap();
    let diff = record_ota_bundle_edges(&store, &host, &bad).unwrap();
    assert!(diff.escalated);
    assert!(diff.added.contains("os.exec"));

    let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    let findings = evaluate_ota_csr(&csr);
    assert!(findings.iter().any(|f| f.rule == "ota_abi_break"));
    assert!(
        findings
            .iter()
            .any(|f| f.rule == "ota_capability_escalation")
    );

    let mut reg = AnalysisRegistry::new();
    reg.register(Box::new(OtaSafetyStrategy));
    let report = AnalysisPipeline::new(reg, AnalysisConfig::default())
        .run(&store, dir.path())
        .unwrap();
    assert!(report.findings.iter().any(|f| f.rule == "ota_abi_break"));
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "ota_capability_escalation")
    );
}
