//! Signed OTA update verification and atomic A/B swap planning (`prpl update`, Task 9.7).

use crate::commands_core::find_flag_value;
use prpl_query::SqliteHyperGraph;
use prpl_query::ota_safety::{
    OtaBundleManifest, OtaHostState, OtaSafetyStrategy, OtaSlot, OtaSwapAction,
    plan_atomic_ab_update, record_ota_bundle_edges,
};
use prpl_query::unified_analyzer::{AnalysisConfig, AnalysisContext, AnalysisStrategy};
use std::collections::BTreeSet;
use std::path::Path;

fn read_json_file(path: &Path, label: &str) -> Result<String, u8> {
    std::fs::read_to_string(path).map_err(|err| {
        eprintln!(
            prpl_diag::cli_message!(ota_read_error),
            label,
            path.display(),
            err
        );
        3u8
    })
}

fn load_bundle(path: &Path) -> Result<OtaBundleManifest, u8> {
    let raw = read_json_file(path, "OTA manifest")?;
    serde_json::from_str(&raw).map_err(|err| {
        eprintln!(
            prpl_diag::cli_message!(ota_json_error),
            "OTA manifest",
            path.display(),
            err
        );
        3u8
    })
}

fn load_host(path: &Path) -> Result<OtaHostState, u8> {
    let raw = read_json_file(path, "OTA host state")?;
    serde_json::from_str(&raw).map_err(|err| {
        eprintln!(
            prpl_diag::cli_message!(ota_json_error),
            "OTA host state",
            path.display(),
            err
        );
        3u8
    })
}

fn default_host_state(bundle: &OtaBundleManifest) -> OtaHostState {
    OtaHostState {
        host_abi_version: bundle.target_abi_version,
        granted_capabilities: bundle.required_capabilities.clone(),
        active_slot: OtaSlot::SlotA,
        active_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

fn fail_ota_strategy(stage: &str, err: impl std::fmt::Display) -> u8 {
    eprintln!(prpl_diag::cli_message!(ota_strategy_error), stage, err);
    3u8
}

fn run_ota_strategy_check(host: &OtaHostState, bundle: &OtaBundleManifest) -> Result<usize, u8> {
    let dir = tempfile::tempdir().map_err(|err| fail_ota_strategy("tempdir", err))?;
    let db_path = dir.path().join("ota.sqlite");
    let store = SqliteHyperGraph::open(&db_path)
        .map_err(|err| fail_ota_strategy("hypergraph open", err))?;
    record_ota_bundle_edges(&store, host, bundle)
        .map_err(|err| fail_ota_strategy("hypergraph edges", err))?;
    let ctx = AnalysisContext::build(&store, dir.path())
        .map_err(|err| fail_ota_strategy("analysis context", err))?;
    let findings = OtaSafetyStrategy
        .evaluate(&ctx, &AnalysisConfig::default())
        .map_err(|err| fail_ota_strategy("strategy evaluate", err))?;
    Ok(findings.len())
}

/// Entry point for `prpl update [--verify <manifest.json>] [--host <host.json>] [--json]`.
pub(crate) fn cmd_update(args: &[String]) -> u8 {
    let json = args.iter().any(|a| a == "--json");
    let manifest_arg = find_flag_value(args, "--verify").or_else(|| {
        args.iter()
            .find(|a| !a.starts_with('-'))
            .map(String::as_str)
    });

    let Some(manifest_path) = manifest_arg else {
        let ver = env!("CARGO_PKG_VERSION");
        if json {
            let payload = serde_json::json!({
                "version": ver,
                "ota_strategy": "ota_safety",
                "verification": "ed25519+slsa+atomic-ab",
                "status": "ready",
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&payload).unwrap_or_default()
            );
        } else {
            println!(
                "prpl {ver}: OTA safety verifier ready (Ed25519 + SLSA atomic A/B). \
                 Pass `--verify <manifest.json>` to verify an update bundle."
            );
        }
        return 0;
    };

    let bundle = match load_bundle(Path::new(manifest_path)) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let host = if let Some(host_path) = find_flag_value(args, "--host") {
        match load_host(Path::new(host_path)) {
            Ok(h) => h,
            Err(code) => return code,
        }
    } else {
        default_host_state(&bundle)
    };

    let plan = plan_atomic_ab_update(&host, &bundle, true);
    let strategy_findings = match run_ota_strategy_check(&host, &bundle) {
        Ok(count) => count,
        Err(code) => return code,
    };
    let passed = plan.action == OtaSwapAction::CommitAtomicSwap && strategy_findings == 0;

    if json {
        let payload = serde_json::json!({
            "bundle_id": bundle.bundle_id,
            "version": bundle.version,
            "plan": plan,
            "strategy_findings": strategy_findings,
            "passed": passed,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else {
        println!(
            "OTA update {} ({}): {:?} — {} (strategy_findings={strategy_findings})",
            bundle.bundle_id, bundle.version, plan.action, plan.reason
        );
    }
    u8::from(!passed)
}

/// Construct a minimal host state with explicit granted capabilities (used by tests/helpers).
#[allow(dead_code)]
pub(crate) fn host_state_with_caps(abi: u32, caps: &[&str]) -> OtaHostState {
    OtaHostState {
        host_abi_version: abi,
        granted_capabilities: caps
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
        active_slot: OtaSlot::SlotA,
        active_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}
