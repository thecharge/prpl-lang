//! Signed OTA update verification and atomic A/B swap planning (`prpl update`, Task 9.7).

use prpl_query::SqliteHyperGraph;
use prpl_query::ota_safety::{
    OtaBundleManifest, OtaHostState, OtaSafetyStrategy, OtaSlot, OtaSwapAction,
    OtaVerificationOptions, OtaVerifiedSwapPlan, parse_ed25519_pubkey_hex,
    plan_verified_atomic_ab_update, record_ota_bundle_edges_with_key,
};
use prpl_query::unified_analyzer::{AnalysisConfig, AnalysisContext, AnalysisStrategy};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

/// Default runtime OTA ABI version reported by host probing when `--host` is omitted.
const HOST_OTA_ABI_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateMode {
    Inspect,
    Verify,
    Install,
}

impl UpdateMode {
    const fn label(self) -> &'static str {
        match self {
            Self::Inspect => "inspect",
            Self::Verify => "verify_plan",
            Self::Install => "install_plan",
        }
    }
}

#[derive(Debug, Default)]
struct UpdateCliArgs<'a> {
    mode: Option<UpdateMode>,
    manifest: Option<&'a str>,
    host: Option<&'a str>,
    trust_key: Option<&'a str>,
    payload: Option<&'a str>,
    provenance: Option<&'a str>,
    health_cmd: Option<&'a str>,
    json: bool,
}

struct HostContext {
    state: OtaHostState,
    os: &'static str,
    arch: &'static str,
    source: &'static str,
}

fn read_text_file(path: &Path, label: &str) -> Result<String, u8> {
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
    let raw = read_text_file(path, "OTA manifest")?;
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

fn load_host(path: &Path) -> Result<HostContext, u8> {
    let raw = read_text_file(path, "OTA host state")?;
    let state = serde_json::from_str(&raw).map_err(|err| {
        eprintln!(
            prpl_diag::cli_message!(ota_json_error),
            "OTA host state",
            path.display(),
            err
        );
        3u8
    })?;
    Ok(HostContext {
        state,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        source: "host_file",
    })
}

/// Probe local host identity with a fail-closed, least-privilege default policy.
/// Never mirrors an untrusted bundle's requested ABI version or capabilities.
fn probe_host_state() -> HostContext {
    HostContext {
        state: OtaHostState {
            host_abi_version: HOST_OTA_ABI_VERSION,
            granted_capabilities: BTreeSet::new(),
            active_slot: OtaSlot::SlotA,
            active_version: env!("CARGO_PKG_VERSION").to_owned(),
        },
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        source: "host_probe",
    }
}

fn emit_update_err(msg: &str) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "error: {msg}");
}

fn load_trust_key(spec: &str) -> Result<[u8; 32], u8> {
    if let Some(pk) = parse_ed25519_pubkey_hex(spec) {
        return Ok(pk);
    }
    let path = Path::new(spec);
    let raw = read_text_file(path, "OTA trust key")?;
    parse_ed25519_pubkey_hex(&raw).ok_or_else(|| {
        emit_update_err(&format!(
            "invalid Ed25519 trust key in `{}` (expected 64 hex chars)",
            path.display()
        ));
        3u8
    })
}

fn run_health_command(cmd_line: &str) -> bool {
    let mut parts = cmd_line.split_whitespace();
    let Some(program) = parts.next() else {
        emit_update_err("--health-cmd requires a non-empty command");
        return false;
    };
    match Command::new(program).args(parts).status() {
        Ok(status) => status.success(),
        Err(err) => {
            emit_update_err(&format!(
                "failed to execute health command `{program}`: {err}"
            ));
            false
        }
    }
}

fn next_flag_value<'a>(args: &'a [String], idx: &mut usize, flag: &str) -> Result<&'a str, u8> {
    *idx += 1;
    match args.get(*idx).map(String::as_str) {
        Some(val) if !val.is_empty() && !val.starts_with('-') => Ok(val),
        _ => {
            emit_update_err(&format!("`{flag}` requires a value"));
            Err(3)
        }
    }
}

fn parse_update_flag<'a>(
    out: &mut UpdateCliArgs<'a>,
    args: &'a [String],
    i: &mut usize,
    arg: &'a str,
) -> Result<(), u8> {
    match arg {
        "--json" => out.json = true,
        "--verify" => {
            out.mode.get_or_insert(UpdateMode::Verify);
            out.manifest = Some(next_flag_value(args, i, "--verify")?);
        }
        "--host" => out.host = Some(next_flag_value(args, i, "--host")?),
        "--trust-key" => out.trust_key = Some(next_flag_value(args, i, "--trust-key")?),
        "--payload" => out.payload = Some(next_flag_value(args, i, "--payload")?),
        "--provenance" => out.provenance = Some(next_flag_value(args, i, "--provenance")?),
        "--health-cmd" => out.health_cmd = Some(next_flag_value(args, i, "--health-cmd")?),
        _ => {
            emit_update_err(&format!("unknown option `{arg}` for `prpl update`"));
            return Err(3);
        }
    }
    Ok(())
}

fn parse_update_args(args: &[String]) -> Result<UpdateCliArgs<'_>, u8> {
    let mut out = UpdateCliArgs::default();
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg.starts_with('-') {
            parse_update_flag(&mut out, args, &mut i, arg)?;
        } else {
            parse_positional(&mut out, arg)?;
        }
        i += 1;
    }
    Ok(out)
}

fn parse_positional<'a>(out: &mut UpdateCliArgs<'a>, pos: &'a str) -> Result<(), u8> {
    if out.mode.is_none() && out.manifest.is_none() {
        match pos {
            "inspect" => {
                out.mode = Some(UpdateMode::Inspect);
                return Ok(());
            }
            "verify" => {
                out.mode = Some(UpdateMode::Verify);
                return Ok(());
            }
            "install" => {
                out.mode = Some(UpdateMode::Install);
                return Ok(());
            }
            _ => {}
        }
    }
    if out.manifest.is_none() {
        out.manifest = Some(pos);
        return Ok(());
    }
    emit_update_err(&format!(
        "unexpected positional argument `{pos}` for `prpl update`"
    ));
    Err(3)
}

fn fail_ota_strategy(stage: &str, err: impl std::fmt::Display) -> u8 {
    eprintln!(prpl_diag::cli_message!(ota_strategy_error), stage, err);
    3u8
}

fn run_ota_strategy_check(
    host: &OtaHostState,
    bundle: &OtaBundleManifest,
    trusted_pubkey: Option<&[u8; 32]>,
) -> Result<usize, u8> {
    let dir = tempfile::tempdir().map_err(|err| fail_ota_strategy("tempdir", err))?;
    let db_path = dir.path().join("ota.sqlite");
    let store = SqliteHyperGraph::open(&db_path)
        .map_err(|err| fail_ota_strategy("hypergraph open", err))?;
    record_ota_bundle_edges_with_key(&store, host, bundle, trusted_pubkey)
        .map_err(|err| fail_ota_strategy("hypergraph edges", err))?;
    let ctx = AnalysisContext::build(&store, dir.path())
        .map_err(|err| fail_ota_strategy("analysis context", err))?;
    let findings = OtaSafetyStrategy
        .evaluate(&ctx, &AnalysisConfig::default())
        .map_err(|err| fail_ota_strategy("strategy evaluate", err))?;
    Ok(findings.len())
}

fn print_ready_status(json: bool) {
    let ver = env!("CARGO_PKG_VERSION");
    if json {
        let payload = serde_json::json!({
            "version": ver,
            "mode": "ready",
            "ota_strategy": "ota_safety",
            "verification": "ed25519-pinned+sha256-artifacts+atomic-ab",
            "status": "ready",
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
    } else {
        println!(
            "prpl {ver}: OTA safety verifier ready (pinned Ed25519 + on-disk SHA-256 + atomic A/B). \
             Run `prpl update inspect <manifest.json>` or \
             `prpl update verify <manifest.json> --trust-key <path|hex> --payload <file>`."
        );
    }
}

fn evaluate_passed(
    mode: UpdateMode,
    plan: &OtaVerifiedSwapPlan,
    provenance_supplied: bool,
    strategy_findings: usize,
) -> bool {
    match mode {
        UpdateMode::Inspect => true,
        UpdateMode::Verify => {
            plan.trust_key_supplied
                && plan.signature_verified
                && plan.payload_verified
                && (!provenance_supplied || plan.provenance_verified)
                && plan.abi_compatible
                && !plan.capability_escalation
                && (!plan.self_check_measured || plan.self_check_passed)
                && strategy_findings == 0
        }
        UpdateMode::Install => {
            plan.action == OtaSwapAction::CommitAtomicSwap && strategy_findings == 0
        }
    }
}

fn emit_update_output(
    mode: UpdateMode,
    bundle: &OtaBundleManifest,
    host_ctx: &HostContext,
    plan: &OtaVerifiedSwapPlan,
    strategy_findings: usize,
    passed: bool,
    json: bool,
) {
    if json {
        let payload = serde_json::json!({
            "mode": mode.label(),
            "installed": false,
            "bundle_id": bundle.bundle_id,
            "version": bundle.version,
            "host": {
                "os": host_ctx.os,
                "arch": host_ctx.arch,
                "abi_version": host_ctx.state.host_abi_version,
                "granted_capabilities": host_ctx.state.granted_capabilities,
                "active_slot": host_ctx.state.active_slot,
                "source": host_ctx.source,
            },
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
            "OTA {} {} ({}): {:?} — {} (installed=false, self_check_measured={}, self_check_passed={}, strategy_findings={strategy_findings})",
            mode.label(),
            bundle.bundle_id,
            bundle.version,
            plan.action,
            plan.reason,
            plan.self_check_measured,
            plan.self_check_passed,
        );
    }
}

/// Entry point for `prpl update [inspect|verify|install] <manifest.json> [options]`.
pub(crate) fn cmd_update(args: &[String]) -> u8 {
    let cli_args = match parse_update_args(args) {
        Ok(p) => p,
        Err(code) => return code,
    };

    let Some(manifest_path) = cli_args.manifest else {
        if let Some(sub) = cli_args.mode {
            emit_update_err(&format!(
                "`prpl update {}` requires a manifest path",
                sub.label()
            ));
            return 3;
        }
        print_ready_status(cli_args.json);
        return 0;
    };

    let mode = cli_args.mode.unwrap_or(UpdateMode::Verify);
    let bundle = match load_bundle(Path::new(manifest_path)) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let host_ctx = match cli_args.host {
        Some(host_path) => match load_host(Path::new(host_path)) {
            Ok(h) => h,
            Err(code) => return code,
        },
        None => probe_host_state(),
    };
    let trusted_pubkey = match cli_args.trust_key {
        Some(spec) => match load_trust_key(spec) {
            Ok(pk) => Some(pk),
            Err(code) => return code,
        },
        None => None,
    };
    let self_check_passed = cli_args.health_cmd.map(run_health_command);
    let require_payload = mode != UpdateMode::Inspect;

    let plan = plan_verified_atomic_ab_update(
        &host_ctx.state,
        &bundle,
        &OtaVerificationOptions {
            trusted_pubkey: trusted_pubkey.as_ref(),
            payload_path: cli_args.payload.map(Path::new),
            provenance_path: cli_args.provenance.map(Path::new),
            require_payload,
            require_provenance: false,
            self_check_passed,
        },
    );
    let strategy_findings =
        match run_ota_strategy_check(&host_ctx.state, &bundle, trusted_pubkey.as_ref()) {
            Ok(count) => count,
            Err(code) => return code,
        };
    let passed = evaluate_passed(
        mode,
        &plan,
        cli_args.provenance.is_some(),
        strategy_findings,
    );

    emit_update_output(
        mode,
        &bundle,
        &host_ctx,
        &plan,
        strategy_findings,
        passed,
        cli_args.json,
    );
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

#[cfg(test)]
#[path = "commands_update_tests.rs"]
mod tests;
