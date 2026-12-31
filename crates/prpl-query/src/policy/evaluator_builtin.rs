//! Built-in `StaticInvariantEvaluator` and `ExternalPluginEvaluator`.

use super::evaluator::{
    PolicyContext, PolicyEvalResult, PolicyEvaluator, param_str, param_str_list, param_u64,
};
use super::schema::{EvaluatorKind, PolicyRule, PolicyVerdict};
use crate::gates::gate_anti_regression_invariants;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Built-in evaluator for `evaluator = "static_invariant"` rules.
#[derive(Debug, Default)]
pub struct StaticInvariantEvaluator;

impl PolicyEvaluator for StaticInvariantEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::StaticInvariant
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let Some(check) = param_str(rule, "check") else {
            return PolicyEvalResult::error(format!(
                "static_invariant rule '{}' missing string param 'check'",
                rule.id
            ));
        };
        match check {
            "c11_portable_guards" => eval_gate10_prefix(ctx.workspace_root, "c11_unguarded_"),
            "hdl_non_vacuous_sva" => eval_gate10_prefix(ctx.workspace_root, "hdl_vacuous_"),
            "pkg_trust_root_pinning" => {
                eval_gate10_prefix(ctx.workspace_root, "signature_missing_trusted_pubkeys")
            }
            "build_pages_fail_closed" => {
                eval_gate10_prefix(ctx.workspace_root, "pages_silent_value_error")
            }
            "release_baseline_present" => {
                eval_gate10_prefix(ctx.workspace_root, "release_baseline_")
            }
            "threat_model_present" => eval_threat_model(rule, ctx.workspace_root),
            "require_file" => eval_require_file(rule, ctx.workspace_root),
            "forbid_pattern" => eval_forbid_pattern(rule, ctx.workspace_root),
            other => PolicyEvalResult::error(format!("unknown static_invariant check '{other}'")),
        }
    }
}

fn eval_gate10_prefix(root: &Path, prefix: &str) -> PolicyEvalResult {
    let mut violations = Vec::new();
    gate_anti_regression_invariants(root, &mut violations);
    let matched: Vec<String> = violations
        .into_iter()
        .filter(|v| v.rule.starts_with(prefix))
        .map(|v| format!("{} [{}]: {}", v.subject, v.rule, v.detail))
        .collect();
    if matched.is_empty() {
        PolicyEvalResult::pass(format!("invariant '{prefix}' satisfied"))
    } else {
        PolicyEvalResult::fail(
            format!("{} violation(s) for invariant '{prefix}'", matched.len()),
            matched,
        )
    }
}

fn eval_threat_model(rule: &PolicyRule, root: &Path) -> PolicyEvalResult {
    let rel = param_str(rule, "path").unwrap_or("security/THREAT_MODEL.md");
    let path = root.join(rel);
    let Ok(text) = fs::read_to_string(&path) else {
        return PolicyEvalResult::fail(
            format!("missing threat model '{rel}'"),
            vec![rel.to_owned()],
        );
    };
    let missing: Vec<String> = rule
        .threat_ids
        .iter()
        .filter(|tid| !text.contains(tid.as_str()))
        .cloned()
        .collect();
    if missing.is_empty() {
        PolicyEvalResult::pass(format!("threat model '{rel}' covers all mapped threat IDs"))
    } else {
        PolicyEvalResult::fail(
            format!(
                "threat model '{rel}' missing {} threat ID(s)",
                missing.len()
            ),
            missing,
        )
    }
}

fn eval_require_file(rule: &PolicyRule, root: &Path) -> PolicyEvalResult {
    let Some(rel) = param_str(rule, "path") else {
        return PolicyEvalResult::error("require_file missing string param 'path'");
    };
    let path = root.join(rel);
    let Ok(text) = fs::read_to_string(&path) else {
        return PolicyEvalResult::fail(
            format!("required file '{rel}' missing"),
            vec![rel.to_owned()],
        );
    };
    if let Some(needle) = param_str(rule, "contains")
        && !text.contains(needle)
    {
        return PolicyEvalResult::fail(
            format!("required file '{rel}' missing expected marker '{needle}'"),
            vec![rel.to_owned()],
        );
    }
    PolicyEvalResult::pass(format!("required file '{rel}' verified"))
}

fn eval_forbid_pattern(rule: &PolicyRule, root: &Path) -> PolicyEvalResult {
    let Some(needle) = param_str(rule, "forbid") else {
        return PolicyEvalResult::error("forbid_pattern missing string param 'forbid'");
    };
    let rel_paths = param_str_list(rule, "paths");
    let exts = param_str_list(rule, "extensions");
    let mut files = BTreeSet::new();
    for rel in &rel_paths {
        let p = root.join(rel);
        collect_matching_files(&p, &exts, &mut files);
    }
    let mut hits = Vec::new();
    for file in files {
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let label = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        for (idx, line) in content.lines().enumerate() {
            if line.contains(needle) {
                hits.push(format!("{label}:{}: forbidden pattern '{needle}'", idx + 1));
            }
        }
    }
    if hits.is_empty() {
        PolicyEvalResult::pass(format!("no occurrences of forbidden pattern '{needle}'"))
    } else {
        PolicyEvalResult::fail(format!("{} forbidden pattern hit(s)", hits.len()), hits)
    }
}

fn collect_matching_files(path: &Path, exts: &[String], out: &mut BTreeSet<PathBuf>) {
    if path.is_file() {
        if exts.is_empty()
            || path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| exts.iter().any(|want| want == ext))
        {
            out.insert(path.to_path_buf());
        }
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        collect_matching_files(&entry.path(), exts, out);
    }
}

/// Built-in fail-closed evaluator for `evaluator = "external_plugin"` rules.
#[derive(Debug, Default)]
pub struct ExternalPluginEvaluator;

impl PolicyEvaluator for ExternalPluginEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::ExternalPlugin
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let Some(cmd_name) = param_str(rule, "command") else {
            return PolicyEvalResult::error(format!(
                "external_plugin rule '{}' missing string param 'command'",
                rule.id
            ));
        };
        let args = param_str_list(rule, "args");
        let timeout_ms = param_u64(rule, "timeout_ms").unwrap_or(5_000).max(1);
        let mut child = match Command::new(cmd_name)
            .args(&args)
            .current_dir(ctx.workspace_root)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(err) => {
                return PolicyEvalResult::error(format!(
                    "failed to spawn plugin '{cmd_name}': {err}"
                ));
            }
        };
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let output = child.wait_with_output().ok();
                    let stdout = output
                        .as_ref()
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                        .unwrap_or_default();
                    if status.success() {
                        return parse_plugin_stdout(&stdout, cmd_name);
                    }
                    let stderr = output
                        .as_ref()
                        .map(|o| String::from_utf8_lossy(&o.stderr).trim().to_owned())
                        .unwrap_or_default();
                    return PolicyEvalResult::error(format!(
                        "plugin '{cmd_name}' exited with status {status}: {stderr}"
                    ));
                }
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return PolicyEvalResult::error(format!(
                        "plugin '{cmd_name}' timed out after {timeout_ms}ms"
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(err) => {
                    let _ = child.kill();
                    return PolicyEvalResult::error(format!(
                        "failed waiting on plugin '{cmd_name}': {err}"
                    ));
                }
            }
        }
    }
}

fn parse_plugin_stdout(stdout: &str, cmd_name: &str) -> PolicyEvalResult {
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(stdout)
        && let Some(v) = val.get("verdict").and_then(serde_json::Value::as_str)
    {
        let summary = val
            .get("summary")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("plugin verdict")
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
        return match v {
            "pass" => PolicyEvalResult::pass(summary),
            "warn" => PolicyEvalResult {
                verdict: PolicyVerdict::Warn,
                summary,
                findings,
            },
            "fail" => PolicyEvalResult::fail(summary, findings),
            _ => PolicyEvalResult::error(summary),
        };
    }
    PolicyEvalResult::pass(format!("plugin '{cmd_name}' succeeded"))
}
