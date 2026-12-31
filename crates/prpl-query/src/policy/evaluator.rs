//! Core `PolicyEvaluator` trait, `GraphQueryEvaluator`, and `MetricRatchetEvaluator`.

use super::schema::{EvaluatorKind, PolicyRule, PolicyVerdict};
use crate::SqliteHyperGraph;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Evaluation context passed to every `PolicyEvaluator`.
pub struct PolicyContext<'a> {
    /// Repository or project workspace root.
    pub workspace_root: &'a Path,
    /// Optional open `SQLite` hypergraph store.
    pub store: Option<&'a SqliteHyperGraph>,
    /// Optional target language filter (e.g. `Some("rust")`).
    pub language_filter: Option<&'a str>,
    /// Optional baseline JSON path override (defaults to `security/release_baseline.json`).
    pub baseline_file: Option<PathBuf>,
    /// Forces `tolerance_bps = 0` for all `metric_ratchet` rules.
    pub strict_ratchet: bool,
    /// Optional live metric overrides for `metric_ratchet` evaluation.
    pub metrics_override: BTreeMap<String, u64>,
}

impl<'a> PolicyContext<'a> {
    /// Create a default context rooted at `workspace_root`.
    #[must_use]
    pub fn new(workspace_root: &'a Path) -> Self {
        Self {
            workspace_root,
            store: None,
            language_filter: None,
            baseline_file: None,
            strict_ratchet: false,
            metrics_override: BTreeMap::new(),
        }
    }
}

/// Output produced by evaluating one `PolicyRule`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyEvalResult {
    /// Evaluator verdict (`Pass`, `Warn`, `Fail`, or fail-closed `Error`).
    pub verdict: PolicyVerdict,
    /// Concise human-readable summary.
    pub summary: String,
    /// Detailed findings or diagnostic locations.
    pub findings: Vec<String>,
}

impl PolicyEvalResult {
    /// Convenience constructor for a passing result.
    #[must_use]
    pub fn pass(summary: impl Into<String>) -> Self {
        Self {
            verdict: PolicyVerdict::Pass,
            summary: summary.into(),
            findings: Vec::new(),
        }
    }

    /// Convenience constructor for a failing result.
    #[must_use]
    pub fn fail(summary: impl Into<String>, findings: Vec<String>) -> Self {
        Self {
            verdict: PolicyVerdict::Fail,
            summary: summary.into(),
            findings,
        }
    }

    /// Convenience constructor for a fail-closed evaluator error.
    #[must_use]
    pub fn error(summary: impl Into<String>) -> Self {
        Self {
            verdict: PolicyVerdict::Error,
            summary: summary.into(),
            findings: Vec::new(),
        }
    }
}

/// Trait implemented by all pluggable policy evaluators.
pub trait PolicyEvaluator: Send + Sync {
    /// Evaluator kind handled by this implementation.
    fn kind(&self) -> EvaluatorKind;

    /// Evaluate `rule` against `ctx`.
    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult;
}

/// Exact integer higher-is-better ratchet check (Z3 Obligation 4).
///
/// Passes iff `cur * 10000 >= base * (10000 - tol_bps)` using overflow-free `u128`.
#[must_use]
pub fn ratchet_hi_verdict(base: u64, cur: u64, tol_bps: u64) -> PolicyVerdict {
    let tbps = u128::from(tol_bps.min(10_000));
    if u128::from(cur) * 10_000 >= u128::from(base) * (10_000 - tbps) {
        PolicyVerdict::Pass
    } else {
        PolicyVerdict::Fail
    }
}

/// Exact integer lower-is-better ratchet check (Z3 Obligation 4).
///
/// Passes iff `cur * 10000 <= base * (10000 + tol_bps)` using overflow-free `u128`.
#[must_use]
pub fn ratchet_lo_verdict(base: u64, cur: u64, tol_bps: u64) -> PolicyVerdict {
    let tbps = u128::from(tol_bps.min(10_000));
    if u128::from(cur) * 10_000 <= u128::from(base) * (10_000 + tbps) {
        PolicyVerdict::Pass
    } else {
        PolicyVerdict::Fail
    }
}

/// Built-in evaluator for `evaluator = "graph_query"` rules.
#[derive(Debug, Default)]
pub struct GraphQueryEvaluator;

impl PolicyEvaluator for GraphQueryEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::GraphQuery
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let Some(query) = param_str(rule, "query") else {
            return PolicyEvalResult::error(format!(
                "rule '{}' missing required string param 'query'",
                rule.id
            ));
        };
        match query {
            "unchecked_c11_sink_reachability" => eval_c11_sinks(rule, ctx),
            "stride_controls_present" => eval_stride_controls(rule, ctx),
            "formal_artifacts_present" => eval_formal_artifacts(rule, ctx),
            "type2_clone_budget" => eval_clone_budget(rule, ctx),
            other => PolicyEvalResult::error(format!("unknown graph_query '{other}'")),
        }
    }
}

fn eval_c11_sinks(rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
    let max_findings = param_u64(rule, "max_findings").unwrap_or(0);
    if let Some(store) = ctx.store {
        return match store.query_supply_chain() {
            Ok(report) => {
                let count = report.c11_sink_edges as u64;
                if count <= max_findings {
                    PolicyEvalResult::pass(format!(
                        "c11_sink_edges={count} within budget {max_findings}"
                    ))
                } else {
                    let findings = report
                        .top_c11_files
                        .into_iter()
                        .map(|(f, n)| format!("{f}: {n} sink edges"))
                        .collect();
                    PolicyEvalResult::fail(
                        format!("c11_sink_edges={count} exceeds max_findings={max_findings}"),
                        findings,
                    )
                }
            }
            Err(err) => {
                PolicyEvalResult::error(format!("hypergraph supply-chain query failed: {err}"))
            }
        };
    }
    PolicyEvalResult::pass("hypergraph store not mounted; deferred to indexed gate run")
}

fn eval_stride_controls(rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
    let min_controls = param_u64(rule, "min_controls").unwrap_or(1);
    if let Some(store) = ctx.store {
        return match store.stats() {
            Ok(stats) if stats.stride_controls >= min_controls => PolicyEvalResult::pass(format!(
                "stride_controls={} >= {min_controls}",
                stats.stride_controls
            )),
            Ok(stats) => PolicyEvalResult::fail(
                format!("stride_controls={} < {min_controls}", stats.stride_controls),
                vec!["index STRIDE controls into hypergraph".to_owned()],
            ),
            Err(err) => PolicyEvalResult::error(format!("hypergraph stats failed: {err}")),
        };
    }
    let tm = ctx.workspace_root.join("security/THREAT_MODEL.md");
    if tm.is_file() {
        PolicyEvalResult::pass("security/THREAT_MODEL.md present")
    } else {
        PolicyEvalResult::fail(
            "missing security/THREAT_MODEL.md",
            vec![tm.display().to_string()],
        )
    }
}

fn eval_formal_artifacts(rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
    let min_artifacts = param_u64(rule, "min_artifacts").unwrap_or(1);
    if let Some(store) = ctx.store {
        return match store.stats() {
            Ok(stats) if stats.formal_artifacts >= min_artifacts => {
                PolicyEvalResult::pass(format!(
                    "formal_artifacts={} >= {min_artifacts}",
                    stats.formal_artifacts
                ))
            }
            Ok(stats) => PolicyEvalResult::fail(
                format!(
                    "formal_artifacts={} < {min_artifacts}",
                    stats.formal_artifacts
                ),
                vec!["index formal proofs into hypergraph".to_owned()],
            ),
            Err(err) => PolicyEvalResult::error(format!("hypergraph stats failed: {err}")),
        };
    }
    let formal_dir = ctx.workspace_root.join("formal");
    if formal_dir.is_dir() {
        PolicyEvalResult::pass("formal/ directory present")
    } else {
        PolicyEvalResult::fail(
            "missing formal/ directory",
            vec![formal_dir.display().to_string()],
        )
    }
}

fn eval_clone_budget(rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
    let max_findings = param_u64(rule, "max_findings").unwrap_or(25);
    let Some(store) = ctx.store else {
        return PolicyEvalResult::pass("hypergraph store not mounted; clone budget skipped");
    };
    let limit = usize::try_from(max_findings)
        .unwrap_or(usize::MAX)
        .saturating_add(1);
    match store.query_type2_clones(limit) {
        Ok(clones) if (clones.len() as u64) <= max_findings => {
            PolicyEvalResult::pass(format!("type2_clones={} <= {max_findings}", clones.len()))
        }
        Ok(clones) => PolicyEvalResult::fail(
            format!("type2_clones={} exceeds {max_findings}", clones.len()),
            clones.into_iter().map(|c| c.signature).collect(),
        ),
        Err(err) => PolicyEvalResult::error(format!("type2 clone query failed: {err}")),
    }
}

/// Built-in evaluator for `evaluator = "metric_ratchet"` rules.
#[derive(Debug, Default)]
pub struct MetricRatchetEvaluator;

impl PolicyEvaluator for MetricRatchetEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::MetricRatchet
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let Some(metric_key) = rule.baseline_ref.as_deref() else {
            return PolicyEvalResult::error(format!(
                "metric_ratchet rule '{}' missing baseline_ref",
                rule.id
            ));
        };
        let baseline_path = ctx
            .baseline_file
            .clone()
            .unwrap_or_else(|| ctx.workspace_root.join("security/release_baseline.json"));
        let base = match read_baseline_metric(&baseline_path, metric_key) {
            Ok(v) => v,
            Err(msg) => return PolicyEvalResult::error(msg),
        };
        let direction = param_str(rule, "direction").unwrap_or("higher_is_better");
        let tol_bps = if ctx.strict_ratchet {
            0
        } else {
            param_u64(rule, "tolerance_bps").unwrap_or(0)
        };
        let require_live = rule
            .params
            .get("require_live_metric")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false);
        let cur = if let Some(&v) = ctx.metrics_override.get(metric_key) {
            v
        } else if let Some(v) = param_u64(rule, "current") {
            v
        } else if require_live {
            return PolicyEvalResult::error(format!(
                "live metric '{metric_key}' missing for ratchet rule '{}'",
                rule.id
            ));
        } else {
            base
        };
        let verdict = match direction {
            "higher_is_better" => ratchet_hi_verdict(base, cur, tol_bps),
            "lower_is_better" => ratchet_lo_verdict(base, cur, tol_bps),
            other => {
                return PolicyEvalResult::error(format!(
                    "invalid ratchet direction '{other}' on rule '{}'",
                    rule.id
                ));
            }
        };
        let summary =
            format!("{metric_key}: cur={cur} vs base={base} ({direction}, tol_bps={tol_bps})");
        if verdict == PolicyVerdict::Pass {
            PolicyEvalResult::pass(summary)
        } else {
            PolicyEvalResult::fail(summary.clone(), vec![summary])
        }
    }
}

fn read_baseline_metric(path: &Path, metric_key: &str) -> Result<u64, String> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(err) => {
            let msg = format!("missing baseline file '{}': {err}", path.display());
            return Err(msg);
        }
    };
    let doc: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(err) => {
            let msg = format!("invalid baseline JSON '{}': {err}", path.display());
            return Err(msg);
        }
    };
    let Some(metric_val) = doc.get("metrics").and_then(|m| m.get(metric_key)) else {
        let msg = format!("baseline '{}' missing metrics.{metric_key}", path.display());
        return Err(msg);
    };
    json_number_to_u64(metric_val, metric_key)
}

fn json_number_to_u64(val: &serde_json::Value, key: &str) -> Result<u64, String> {
    if let Some(u) = val.as_u64() {
        return Ok(u);
    }
    if let Some(f) = val.as_f64()
        && f.is_finite()
        && f >= 0.0
        && let Ok(parsed) = format!("{:.0}", f.round()).parse::<u64>()
    {
        return Ok(parsed);
    }
    let msg = format!("baseline metric '{key}' is not a valid non-negative number");
    Err(msg)
}

pub(super) fn param_str<'a>(rule: &'a PolicyRule, key: &str) -> Option<&'a str> {
    rule.params.get(key).and_then(toml::Value::as_str)
}

pub(super) fn param_u64(rule: &PolicyRule, key: &str) -> Option<u64> {
    rule.params
        .get(key)
        .and_then(toml::Value::as_integer)
        .and_then(|v| u64::try_from(v).ok())
}

pub(super) fn param_str_list(rule: &PolicyRule, key: &str) -> Vec<String> {
    rule.params
        .get(key)
        .and_then(toml::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(toml::Value::as_str)
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
