//! Off-codebase Hypergraph Policy Engine CLI (`prpl graph policy`).
//!
//! Subcommands:
//! - `prpl graph policy list [--policy-dir <dir>] [--overlay <path>] [--lang <lang>] [--json]`
//! - `prpl graph policy check [--policy-dir <dir>] [--overlay <path>] [--lang <lang>] [--stage all|commit|release] [--strict] [--json]`
//! - `prpl graph policy test [<dir-or-file>] [--json]`
//! - `prpl graph policy explain <policy-id> [--policy-dir <dir>] [--overlay <path>] [--json]`
//! - `prpl graph policy enable|disable <policy-id> --overlay <path> [--policy-dir <dir>]`

use prpl_constants::graph::{EXIT_COMPILE, EXIT_FAIL, EXIT_OK};
use prpl_diag::cli_message;
use prpl_query::policy::schema::ENV_POLICY_DIR;
use prpl_query::policy::{
    PolicyContext, PolicyDecision, PolicyDiscoveryConfig, PolicyEngine, PolicyStage,
    PrplPolicyRunner, run_policy_tests, update_overlay_rule_mode,
};
use prpl_query::repo_index::GateViolation;
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path};
use prpl_vm::{VmConfig, run_bundle_to};
use std::path::{Path, PathBuf};
use std::str::FromStr;

fn emit_policy_err(detail: &str) {
    eprintln!(cli_message!(graph_failed), "policy", detail);
}

/// Sandboxed `prpl-vm` (`sandbox_fs = true`) runner for `evaluator = "prpl"` rules.
pub struct VmPrplPolicyRunner;

impl PrplPolicyRunner for VmPrplPolicyRunner {
    fn run_prpl_policy(
        &self,
        script_path: &Path,
        workspace_root: &Path,
        input_json: &str,
        max_steps: u64,
    ) -> Result<String, String> {
        let (bundled, memory) =
            crate::package_check::check_package_with_cache(script_path, 0, false, None)
                .and_then(crate::package_check::CheckedPackage::into_vm)
                .map_err(|diags| {
                    diags
                        .iter()
                        .map(|d| format!("{}:{}: {}", d.code, d.line, d.message))
                        .collect::<Vec<_>>()
                        .join("; ")
                })?;
        let mut stdout_buf = Vec::new();
        let out = run_bundle_to(
            bundled,
            &VmConfig {
                base_dir: workspace_root.to_path_buf(),
                cli_args: vec![input_json.to_owned()],
                global_mem_budget: Some(64 * 1024 * 1024),
                memory: Some(memory),
                sandbox_fs: true,
                max_steps,
                ..VmConfig::default()
            },
            &mut stdout_buf,
        );
        if let Some(f) = &out.fault {
            let msg = format!("VM fault {}: {} (line {})", f.code, f.message, f.line);
            return Err(msg);
        }
        if out.exit_code != 0 {
            let detail = out
                .exit_message
                .unwrap_or_else(|| out.stderr.trim().to_owned());
            let msg = format!("policy script exited with code {}: {detail}", out.exit_code);
            return Err(msg);
        }
        Ok(String::from_utf8_lossy(&stdout_buf).into_owned())
    }
}

/// Unified policy receipt embedded in `prpl graph gates --strict` output so
/// `prpl graph gates --strict` and `prpl graph policy check` report identical
/// success criteria and exit semantics.
#[derive(Debug, Clone)]
pub struct PolicyGateReceipt {
    pub decision: String,
    pub passed: bool,
    pub stage: String,
    pub packs: usize,
    pub rules_evaluated: usize,
    pub halted_by: Vec<String>,
    pub warnings: Vec<String>,
}

impl PolicyGateReceipt {
    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "decision": self.decision,
            "passed": self.passed,
            "stage": self.stage,
            "packs": self.packs,
            "rules_evaluated": self.rules_evaluated,
            "halted_by": self.halted_by,
            "warnings": self.warnings,
        })
    }
}

fn parse_gate_stage(raw: Option<&str>) -> Result<Option<PolicyStage>, String> {
    match raw.map(str::trim) {
        None | Some("" | "all") => Ok(None),
        Some(other) => PolicyStage::from_str(other).map(Some),
    }
}

fn stage_label(stage: Option<PolicyStage>) -> &'static str {
    match stage {
        None => "all",
        Some(s) => s.as_str(),
    }
}

/// Run off-codebase Policy Engine rules inside `prpl graph gates --strict` using
/// the same stage scope (default: `all`) and halt semantics as `prpl graph policy check`.
pub fn apply_policy_engine_gate(
    root: &Path,
    store: &SqliteHyperGraph,
    stage_raw: Option<&str>,
    violations: &mut Vec<GateViolation>,
) -> Option<PolicyGateReceipt> {
    if !root.join("policies").is_dir() && std::env::var_os(ENV_POLICY_DIR).is_none() {
        return None;
    }
    let stage = match parse_gate_stage(stage_raw) {
        Ok(s) => s,
        Err(err) => {
            violations.push(GateViolation {
                rule: "policy_engine_stage".to_owned(),
                subject: "policies/".to_owned(),
                detail: err,
            });
            return Some(PolicyGateReceipt {
                decision: "halt".to_owned(),
                passed: false,
                stage: stage_raw.unwrap_or("invalid").to_owned(),
                packs: 0,
                rules_evaluated: 0,
                halted_by: vec!["policy_engine_stage".to_owned()],
                warnings: Vec::new(),
            });
        }
    };
    let cfg = PolicyDiscoveryConfig::from_env(root);
    let engine = match PolicyEngine::load_from_discovery(&cfg) {
        Ok(e) => e,
        Err(err) => {
            violations.push(GateViolation {
                rule: "policy_engine_load".to_owned(),
                subject: "policies/".to_owned(),
                detail: err,
            });
            return Some(PolicyGateReceipt {
                decision: "halt".to_owned(),
                passed: false,
                stage: stage_label(stage).to_owned(),
                packs: 0,
                rules_evaluated: 0,
                halted_by: vec!["policy_engine_load".to_owned()],
                warnings: Vec::new(),
            });
        }
    };
    let vm_runner = VmPrplPolicyRunner;
    let mut ctx = PolicyContext::new(root);
    ctx.store = Some(store);
    ctx.stage_filter = stage;
    ctx.prpl_runner = Some(&vm_runner);
    let report = engine.evaluate(&ctx);
    for outcome in &report.rules {
        if outcome.decision == PolicyDecision::Halt {
            violations.push(GateViolation {
                rule: format!("policy:{}", outcome.id),
                subject: outcome.pack_id.clone(),
                detail: outcome.summary.clone(),
            });
        }
    }
    Some(PolicyGateReceipt {
        decision: report.decision.as_str().to_owned(),
        passed: report.passed,
        stage: stage_label(stage).to_owned(),
        packs: report.packs.len(),
        rules_evaluated: report.rules.len(),
        halted_by: report.halted_by,
        warnings: report.warnings,
    })
}

/// Emit the unified JSON or text report for `prpl graph gates`.
pub fn emit_gates_output(
    report: &prpl_query::repo_index::QualityGateReport,
    strict: bool,
    json: bool,
    unified_advisories: &[GateViolation],
    policy_receipt: Option<&PolicyGateReceipt>,
) {
    let (level, label) = match (report.passed, strict) {
        (false, _) => (prpl_query::evidence::EvidenceLevel::Failed, "FAILED"),
        (true, true) => (prpl_query::evidence::EvidenceLevel::Bounded, "BOUNDED"),
        (true, false) => (prpl_query::evidence::EvidenceLevel::Tested, "TESTED"),
    };
    if json {
        let mut val = serde_json::to_value(report).unwrap_or_default();
        if let Some(obj) = val.as_object_mut() {
            obj.insert("evidence".into(), serde_json::Value::String(label.into()));
            obj.insert(
                "evidence_level".into(),
                serde_json::to_value(level).unwrap_or_default(),
            );
            obj.insert("strict".into(), serde_json::Value::Bool(strict));
            obj.insert(
                "unified_advisories".into(),
                serde_json::to_value(unified_advisories).unwrap_or_default(),
            );
            if let Some(receipt) = policy_receipt {
                obj.insert("policy".into(), receipt.to_json());
            }
        }
        println!("{}", serde_json::to_string_pretty(&val).unwrap_or_default());
        return;
    }
    println!(
        cli_message!(graph_gates_summary),
        report.passed,
        report.files_checked,
        report.stride_controls,
        report.formal_artifacts,
        report.mutable_sites,
        report.violations.len(),
        report.elapsed_ms
    );
    if let Some(receipt) = policy_receipt {
        println!(
            "policy gate: decision={} passed={} stage={} packs={} rules={} halted={} warnings={}",
            receipt.decision,
            receipt.passed,
            receipt.stage,
            receipt.packs,
            receipt.rules_evaluated,
            receipt.halted_by.len(),
            receipt.warnings.len()
        );
    }
    for v in &report.violations {
        eprintln!(cli_message!(graph_violation), v.rule, v.subject, v.detail);
    }
}

struct PolicyCliOpts {
    db_path: PathBuf,
    root_policy_dir: Option<PathBuf>,
    policy_dir: Option<PathBuf>,
    overlays: Vec<PathBuf>,
    lang: Option<String>,
    stage: Option<PolicyStage>,
    strict: bool,
    allow_plugins: bool,
    json: bool,
    positional: Vec<String>,
}

/// Entry point for `prpl graph policy <list|check|test|explain|enable|disable> ...`.
pub fn cmd_graph_policy(root: &Path, args: &[String]) -> u8 {
    let Some((action, rest)) = args.split_first() else {
        emit_policy_err("expected action: list, check, test, explain, enable, or disable");
        return EXIT_COMPILE;
    };
    let opts = match parse_policy_opts(root, rest) {
        Ok(o) => o,
        Err(msg) => {
            emit_policy_err(&msg);
            return EXIT_COMPILE;
        }
    };
    match action.as_str() {
        "list" => run_list(root, &opts),
        "check" => run_check(root, &opts),
        "test" => run_test(root, &opts),
        "explain" => run_explain(root, &opts),
        "enable" => run_toggle(root, &opts, true),
        "disable" => run_toggle(root, &opts, false),
        other => {
            let msg = format!(
                "unknown action '{other}' (expected list, check, test, explain, enable, or disable)"
            );
            emit_policy_err(&msg);
            EXIT_COMPILE
        }
    }
}

fn parse_policy_opts(root: &Path, args: &[String]) -> Result<PolicyCliOpts, String> {
    let mut opts = PolicyCliOpts {
        db_path: default_repo_hypergraph_path(root),
        root_policy_dir: None,
        policy_dir: None,
        overlays: Vec::new(),
        lang: None,
        stage: None,
        strict: false,
        allow_plugins: false,
        json: false,
        positional: Vec::new(),
    };
    let mut i = 0;
    while i < args.len() {
        i += apply_policy_arg(&mut opts, args[i].as_str(), args.get(i + 1))?;
    }
    Ok(opts)
}

fn apply_policy_arg(
    opts: &mut PolicyCliOpts,
    arg: &str,
    next: Option<&String>,
) -> Result<usize, String> {
    if let Some(step) = apply_policy_toggle_flag(opts, arg) {
        return Ok(step);
    }
    if let Some(step) = apply_policy_value_flag(opts, arg, next)? {
        return Ok(step);
    }
    if arg.starts_with("--") {
        let msg = format!("unknown flag '{arg}'");
        return Err(msg);
    }
    opts.positional.push(arg.to_owned());
    Ok(1)
}

fn apply_policy_toggle_flag(opts: &mut PolicyCliOpts, arg: &str) -> Option<usize> {
    match arg {
        "--strict" => opts.strict = true,
        "--allow-plugins" => opts.allow_plugins = true,
        "--json" => opts.json = true,
        _ => return None,
    }
    Some(1)
}

fn apply_policy_value_flag(
    opts: &mut PolicyCliOpts,
    arg: &str,
    next: Option<&String>,
) -> Result<Option<usize>, String> {
    match arg {
        "--db" => opts.db_path = PathBuf::from(req_val("--db", next)?),
        "--root-policy-dir" => {
            opts.root_policy_dir = Some(PathBuf::from(req_val("--root-policy-dir", next)?));
        }
        "--policy-dir" => {
            opts.policy_dir = Some(PathBuf::from(req_val("--policy-dir", next)?));
        }
        "--overlay" | "--policy-overlay" => {
            opts.overlays.push(PathBuf::from(req_val(arg, next)?));
        }
        "--lang" => opts.lang = Some(req_val("--lang", next)?.to_owned()),
        "--stage" => opts.stage = Some(PolicyStage::from_str(req_val("--stage", next)?)?),
        _ => return Ok(None),
    }
    Ok(Some(2))
}

fn req_val<'a>(flag: &str, raw: Option<&'a String>) -> Result<&'a str, String> {
    match raw {
        Some(v) if !v.is_empty() && !v.starts_with("--") => Ok(v.as_str()),
        _ => {
            let msg = format!("missing value for {flag}");
            Err(msg)
        }
    }
}

fn build_discovery(root: &Path, opts: &PolicyCliOpts) -> PolicyDiscoveryConfig {
    let mut cfg = PolicyDiscoveryConfig::from_env(root);
    if let Some(dir) = &opts.root_policy_dir {
        cfg.root_policy_dir = Some(dir.clone());
    }
    if let Some(dir) = &opts.policy_dir {
        cfg.policy_dir = Some(dir.clone());
    }
    cfg.overlays.extend(opts.overlays.iter().cloned());
    cfg
}

fn load_engine(root: &Path, opts: &PolicyCliOpts) -> Result<PolicyEngine, u8> {
    let cfg = build_discovery(root, opts);
    PolicyEngine::load_from_discovery(&cfg).map_err(|err| {
        emit_policy_err(&err);
        EXIT_FAIL
    })
}

fn run_list(root: &Path, opts: &PolicyCliOpts) -> u8 {
    let Ok(engine) = load_engine(root, opts) else {
        return EXIT_FAIL;
    };
    let filtered: Vec<_> = engine
        .rules()
        .values()
        .filter(|eff| {
            eff.active
                && eff.rule.matches_language(opts.lang.as_deref())
                && eff.rule.matches_stage(opts.stage)
        })
        .collect();
    if opts.json {
        let payload = serde_json::json!({
            "packs": engine.packs(),
            "rules": filtered,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).unwrap_or_default()
        );
        return EXIT_OK;
    }
    println!(
        "policy packs: {}, active rules: {}",
        engine.packs().len(),
        filtered.len()
    );
    for eff in filtered {
        let r = &eff.rule;
        println!(
            "  {:<12} mode={:<7} stage={:<7} stoppable={:<5} locked={:<5} eval={:<15} pack={}",
            r.id,
            r.mode.as_str(),
            r.stage.as_str(),
            r.stoppable,
            r.locked,
            r.evaluator.as_str(),
            eff.source_pack_id
        );
    }
    EXIT_OK
}

fn run_check(root: &Path, opts: &PolicyCliOpts) -> u8 {
    let Ok(engine) = load_engine(root, opts) else {
        return EXIT_FAIL;
    };
    let store = if opts.db_path.is_file() {
        SqliteHyperGraph::open(&opts.db_path).ok()
    } else {
        None
    };
    let vm_runner = VmPrplPolicyRunner;
    let mut ctx = PolicyContext::new(root);
    ctx.store = store.as_ref();
    ctx.language_filter = opts.lang.as_deref();
    ctx.stage_filter = opts.stage;
    ctx.strict_ratchet = opts.strict;
    ctx.prpl_runner = Some(&vm_runner);
    ctx.allow_external_plugins = opts.allow_plugins;

    let report = engine.evaluate(&ctx);
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        println!(
            "policy check: decision={} passed={} packs={} rules={} halted={} warnings={}",
            report.decision.as_str(),
            report.passed,
            report.packs.len(),
            report.rules.len(),
            report.halted_by.len(),
            report.warnings.len()
        );
        for outcome in &report.rules {
            if outcome.decision != PolicyDecision::Allow {
                eprintln!(
                    cli_message!(graph_violation),
                    outcome.id,
                    outcome.verdict.as_str(),
                    outcome.summary
                );
            }
        }
    }
    if report.passed { EXIT_OK } else { EXIT_FAIL }
}

fn run_test(root: &Path, opts: &PolicyCliOpts) -> u8 {
    let target = opts.positional.first().map_or_else(
        || root.join("policies"),
        |p| {
            let pb = PathBuf::from(p);
            if pb.is_absolute() { pb } else { root.join(pb) }
        },
    );
    let vm_runner = VmPrplPolicyRunner;
    let report = match run_policy_tests(&target, Some(&vm_runner)) {
        Ok(r) => r,
        Err(err) => {
            emit_policy_err(&err);
            return EXIT_FAIL;
        }
    };
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).unwrap_or_default()
        );
    } else {
        println!(
            "policy test: passed={} total={} ok={} failed={}",
            report.passed, report.total, report.passed_count, report.failed_count
        );
        for case in &report.cases {
            let tag = if case.passed { "PASS" } else { "FAIL" };
            println!(
                "  [{tag}] {}::{} ({}) -> {} ({})",
                case.pack_id,
                case.name,
                case.policy_id,
                case.actual_verdict.as_str(),
                case.detail
            );
        }
    }
    if report.passed { EXIT_OK } else { EXIT_FAIL }
}

fn run_explain(root: &Path, opts: &PolicyCliOpts) -> u8 {
    let Some(rule_id) = opts.positional.first() else {
        emit_policy_err("explain requires <policy-id>");
        return EXIT_COMPILE;
    };
    let Ok(engine) = load_engine(root, opts) else {
        return EXIT_FAIL;
    };
    let Some(eff) = engine.explain(rule_id) else {
        let msg = format!("unknown policy '{rule_id}'");
        emit_policy_err(&msg);
        return EXIT_FAIL;
    };
    if opts.json {
        println!("{}", serde_json::to_string_pretty(eff).unwrap_or_default());
        return EXIT_OK;
    }
    let r = &eff.rule;
    println!("policy:      {}", r.id);
    println!("pack:        {}", eff.source_pack_id);
    println!("domain:      {}", r.domain);
    println!("evaluator:   {}", r.evaluator.as_str());
    println!("mode:        {}", r.mode.as_str());
    println!("stage:       {}", r.stage.as_str());
    println!("stoppable:   {}", r.stoppable);
    println!("locked:      {}", r.locked);
    println!("active:      {}", eff.active);
    println!("languages:   {}", r.languages.join(", "));
    if !r.threat_ids.is_empty() {
        println!("threat_ids:  {}", r.threat_ids.join(", "));
    }
    if let Some(base) = &r.baseline_ref {
        println!("baseline:    {base}");
    }
    if !eff.overridden_by.is_empty() {
        println!("overlays:    {}", eff.overridden_by.join(", "));
    }
    EXIT_OK
}

fn run_toggle(root: &Path, opts: &PolicyCliOpts, enable: bool) -> u8 {
    let action = if enable { "enable" } else { "disable" };
    let Some(rule_id) = opts.positional.first() else {
        let msg = format!("{action} requires <policy-id> --overlay <path>");
        emit_policy_err(&msg);
        return EXIT_COMPILE;
    };
    let Some(overlay_path) = opts.overlays.last() else {
        let msg = format!("{action}: missing required --overlay <path>");
        emit_policy_err(&msg);
        return EXIT_COMPILE;
    };
    let Ok(engine) = load_engine(root, opts) else {
        return EXIT_FAIL;
    };
    let Some(eff) = engine.explain(rule_id) else {
        let msg = format!("{action}: unknown policy '{rule_id}'");
        emit_policy_err(&msg);
        return EXIT_FAIL;
    };
    let target_path = if overlay_path.is_absolute() {
        overlay_path.clone()
    } else {
        root.join(overlay_path)
    };
    match update_overlay_rule_mode(&target_path, &eff.rule, enable) {
        Ok(()) => {
            println!(
                "policy '{rule_id}' {}d in overlay '{}'",
                action,
                target_path.display()
            );
            EXIT_OK
        }
        Err(msg) => {
            emit_policy_err(&msg);
            EXIT_FAIL
        }
    }
}
