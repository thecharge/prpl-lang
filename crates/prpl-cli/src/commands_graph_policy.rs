//! Off-codebase Hypergraph Policy Engine CLI (`prpl graph policy`).
//!
//! Subcommands:
//! - `prpl graph policy list [--policy-dir <dir>] [--overlay <path>] [--lang <lang>] [--json]`
//! - `prpl graph policy check [--policy-dir <dir>] [--overlay <path>] [--lang <lang>] [--strict] [--json]`
//! - `prpl graph policy explain <policy-id> [--policy-dir <dir>] [--overlay <path>] [--json]`
//! - `prpl graph policy enable|disable <policy-id> --overlay <path> [--policy-dir <dir>]`

use prpl_constants::graph::{EXIT_COMPILE, EXIT_FAIL, EXIT_OK};
use prpl_diag::cli_message;
use prpl_query::policy::schema::ENV_POLICY_DIR;
use prpl_query::policy::{
    PolicyContext, PolicyDecision, PolicyDiscoveryConfig, PolicyEngine, update_overlay_rule_mode,
};
use prpl_query::repo_index::GateViolation;
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path};
use std::path::{Path, PathBuf};

fn emit_policy_err(detail: &str) {
    eprintln!(cli_message!(graph_failed), "policy", detail);
}

/// Run the off-codebase Policy Engine inside `prpl graph gates --strict` when `policies/` exists.
pub fn apply_policy_engine_gate(
    root: &Path,
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) {
    if !root.join("policies").is_dir() && std::env::var_os(ENV_POLICY_DIR).is_none() {
        return;
    }
    let cfg = PolicyDiscoveryConfig::from_env(root);
    let engine = match PolicyEngine::load_from_discovery(&cfg) {
        Ok(e) => e,
        Err(err) => {
            violations.push(GateViolation {
                rule: "policy_engine_load".to_owned(),
                subject: "policies/".to_owned(),
                detail: err,
            });
            return;
        }
    };
    let mut ctx = PolicyContext::new(root);
    ctx.store = Some(store);
    let report = engine.evaluate(&ctx);
    for outcome in report.rules {
        if outcome.decision == PolicyDecision::Halt {
            violations.push(GateViolation {
                rule: format!("policy:{}", outcome.id),
                subject: outcome.pack_id,
                detail: outcome.summary,
            });
        }
    }
}

struct PolicyCliOpts {
    db_path: PathBuf,
    root_policy_dir: Option<PathBuf>,
    policy_dir: Option<PathBuf>,
    overlays: Vec<PathBuf>,
    lang: Option<String>,
    strict: bool,
    json: bool,
    positional: Vec<String>,
}

/// Entry point for `prpl graph policy <list|check|explain|enable|disable> ...`.
pub fn cmd_graph_policy(root: &Path, args: &[String]) -> u8 {
    let Some((action, rest)) = args.split_first() else {
        emit_policy_err("expected action: list, check, explain, enable, or disable");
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
        "explain" => run_explain(root, &opts),
        "enable" => run_toggle(root, &opts, true),
        "disable" => run_toggle(root, &opts, false),
        other => {
            let msg = format!(
                "unknown action '{other}' (expected list, check, explain, enable, or disable)"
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
        strict: false,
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
    match arg {
        "--db" => {
            opts.db_path = PathBuf::from(req_val("--db", next)?);
            Ok(2)
        }
        "--root-policy-dir" => {
            opts.root_policy_dir = Some(PathBuf::from(req_val("--root-policy-dir", next)?));
            Ok(2)
        }
        "--policy-dir" => {
            opts.policy_dir = Some(PathBuf::from(req_val("--policy-dir", next)?));
            Ok(2)
        }
        "--overlay" | "--policy-overlay" => {
            opts.overlays.push(PathBuf::from(req_val(arg, next)?));
            Ok(2)
        }
        "--lang" => {
            opts.lang = Some(req_val("--lang", next)?.to_owned());
            Ok(2)
        }
        "--strict" => {
            opts.strict = true;
            Ok(1)
        }
        "--json" => {
            opts.json = true;
            Ok(1)
        }
        other if other.starts_with("--") => {
            let msg = format!("unknown flag '{other}'");
            Err(msg)
        }
        pos => {
            opts.positional.push(pos.to_owned());
            Ok(1)
        }
    }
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
        .filter(|eff| eff.active && eff.rule.matches_language(opts.lang.as_deref()))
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
            "  {:<12} mode={:<7} stoppable={:<5} locked={:<5} eval={:<16} langs=[{}] pack={}",
            r.id,
            r.mode.as_str(),
            r.stoppable,
            r.locked,
            r.evaluator.as_str(),
            r.languages.join(","),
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
    let mut ctx = PolicyContext::new(root);
    ctx.store = store.as_ref();
    ctx.language_filter = opts.lang.as_deref();
    ctx.strict_ratchet = opts.strict;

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
