//! Generic `PrplScriptEvaluator` (`evaluator = "prpl"`) executing user-authored
//! `.prpl` policy scripts inside the sandboxed PRPL VM via a pluggable runner trait.
//!
//! Strictly jails `script` inside the pack directory and `receipt_file` inside
//! `workspace_root` (rejecting `..`, absolute paths, and symlink escapes).

use super::evaluator::{
    PolicyContext, PolicyEvalResult, PolicyEvaluator, jail_path_in_dir, param_str, param_u64,
};
use super::schema::{EvaluatorKind, PolicyRule};
use crate::sqlite_store::{DEFAULT_HQL_MAX_ROWS, DEFAULT_HQL_MAX_STEPS};
use std::fs;
use std::path::{Path, PathBuf};

/// Default VM step limit for sandboxed `.prpl` policy scripts.
pub const DEFAULT_PRPL_POLICY_MAX_STEPS: u64 = 5_000_000;

/// Pluggable runner trait keeping `prpl-query` decoupled from `prpl-vm`.
///
/// `prpl-cli` injects a real sandboxed `prpl-vm` (`sandbox_fs = true`) implementation.
pub trait PrplPolicyRunner: Send + Sync {
    /// Run a `.prpl` policy script with JSON `input_json` and return its stdout.
    fn run_prpl_policy(
        &self,
        script_path: &Path,
        workspace_root: &Path,
        input_json: &str,
        max_steps: u64,
    ) -> Result<String, String>;
}

/// Generic evaluator executing user-authored `.prpl` policy scripts fail-closed.
#[derive(Debug, Default)]
pub struct PrplScriptEvaluator;

impl PolicyEvaluator for PrplScriptEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::Prpl
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let Some(script_rel) = param_str(rule, "script") else {
            return PolicyEvalResult::error(format!(
                "prpl rule '{}' missing required string param 'script'",
                rule.id
            ));
        };
        let Some(runner) = ctx.prpl_runner else {
            return PolicyEvalResult::error(format!(
                "prpl rule '{}' requires a mounted sandboxed PRPL VM runner",
                rule.id
            ));
        };
        let script_path = match resolve_script_path(rule, ctx.workspace_root, script_rel) {
            Ok(p) => p,
            Err(err) => return PolicyEvalResult::error(err),
        };
        if !script_path.is_file() {
            return PolicyEvalResult::error(format!(
                "prpl policy script '{}' not found",
                script_path.display()
            ));
        }
        let input_json = match build_script_input(rule, ctx) {
            Ok(s) => s,
            Err(err) => return PolicyEvalResult::error(err),
        };
        let max_steps = param_u64(rule, "max_steps").unwrap_or(DEFAULT_PRPL_POLICY_MAX_STEPS);
        match runner.run_prpl_policy(&script_path, ctx.workspace_root, &input_json, max_steps) {
            Ok(stdout) => parse_prpl_verdict_json(stdout.trim(), script_rel),
            Err(err) => {
                PolicyEvalResult::error(format!("prpl script '{script_rel}' failed: {err}"))
            }
        }
    }
}

fn resolve_script_path(
    rule: &PolicyRule,
    workspace_root: &Path,
    script_rel: &str,
) -> Result<PathBuf, String> {
    let jail_root = rule.pack_dir.as_deref().unwrap_or(workspace_root);
    jail_path_in_dir(jail_root, script_rel, "prpl script")
}

fn build_script_input(rule: &PolicyRule, ctx: &PolicyContext<'_>) -> Result<String, String> {
    let mut payload = serde_json::Map::new();
    payload.insert(
        "rule_id".to_owned(),
        serde_json::Value::String(rule.id.clone()),
    );
    if let Some(sql) = param_str(rule, "hql") {
        let Some(store) = ctx.store else {
            let msg = "prpl rule with 'hql' param requires a mounted hypergraph store".to_owned();
            return Err(msg);
        };
        let rows = store.execute_readonly_hql(sql, DEFAULT_HQL_MAX_ROWS, DEFAULT_HQL_MAX_STEPS)?;
        let rows_val = serde_json::to_value(rows).unwrap_or(serde_json::Value::Array(Vec::new()));
        payload.insert("rows".to_owned(), rows_val);
    }
    if let Some(rel) = param_str(rule, "receipt_file") {
        let path = jail_path_in_dir(ctx.workspace_root, rel, "receipt_file")?;
        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                let msg = format!("failed to read receipt_file '{}': {e}", path.display());
                return Err(msg);
            }
        };
        let val: serde_json::Value = match serde_json::from_str(&raw) {
            Ok(v) => v,
            Err(e) => {
                let msg = format!("invalid JSON in receipt_file '{}': {e}", path.display());
                return Err(msg);
            }
        };
        payload.insert("receipt".to_owned(), val);
    }
    Ok(serde_json::Value::Object(payload).to_string())
}

/// Parse standardized JSON verdict output `{"verdict","summary","findings"}` from a policy script.
pub fn parse_prpl_verdict_json(stdout: &str, label: &str) -> PolicyEvalResult {
    let line = stdout
        .lines()
        .rev()
        .find(|l| l.trim().starts_with('{'))
        .unwrap_or(stdout);
    let Ok(val) = serde_json::from_str::<serde_json::Value>(line) else {
        return PolicyEvalResult::error(format!(
            "prpl script '{label}' did not emit valid JSON verdict"
        ));
    };
    let Some(v) = val.get("verdict").and_then(serde_json::Value::as_str) else {
        return PolicyEvalResult::error(format!(
            "prpl script '{label}' JSON output missing 'verdict' field"
        ));
    };
    let summary = val
        .get("summary")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("prpl policy verdict")
        .to_owned();
    let findings = val
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default();
    match v {
        "pass" => PolicyEvalResult::pass(summary),
        "warn" => PolicyEvalResult::warn(summary, findings),
        "fail" => PolicyEvalResult::fail(summary, findings),
        "error" => PolicyEvalResult::error(summary),
        other => PolicyEvalResult::error(format!(
            "prpl script '{label}' returned unknown verdict '{other}'"
        )),
    }
}
