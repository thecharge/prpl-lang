//! Core `PolicyEvaluator` trait, `PolicyContext`, and fail-closed `MetricRatchetEvaluator`.

use super::evaluator_prpl::PrplPolicyRunner;
use super::schema::{EvaluatorKind, PolicyRule, PolicyStage, PolicyVerdict};
use crate::SqliteHyperGraph;
use crate::sqlite_store::DEFAULT_HQL_MAX_STEPS;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Evaluation context passed to every `PolicyEvaluator`.
pub struct PolicyContext<'a> {
    /// Repository or project workspace root.
    pub workspace_root: &'a Path,
    /// Optional open `SQLite` hypergraph store.
    pub store: Option<&'a SqliteHyperGraph>,
    /// Optional target language filter (e.g. `Some("rust")`).
    pub language_filter: Option<&'a str>,
    /// Optional execution stage filter (`All`, `Commit`, `Release`).
    pub stage_filter: Option<PolicyStage>,
    /// Optional baseline JSON path override (defaults to `security/release_baseline.json`).
    pub baseline_file: Option<PathBuf>,
    /// Forces `tolerance_bps = 0` for all `metric_ratchet` rules.
    pub strict_ratchet: bool,
    /// Optional live metric overrides for `metric_ratchet` evaluation.
    pub metrics_override: BTreeMap<String, u64>,
    /// Optional sandboxed PRPL VM runner for `evaluator = "prpl"` rules.
    pub prpl_runner: Option<&'a dyn PrplPolicyRunner>,
    /// Explicit opt-in required to execute `evaluator = "external_plugin"` commands (default `false`).
    pub allow_external_plugins: bool,
}

impl<'a> PolicyContext<'a> {
    /// Create a default context rooted at `workspace_root`.
    #[must_use]
    pub fn new(workspace_root: &'a Path) -> Self {
        Self {
            workspace_root,
            store: None,
            language_filter: None,
            stage_filter: None,
            baseline_file: None,
            strict_ratchet: false,
            metrics_override: BTreeMap::new(),
            prpl_runner: None,
            allow_external_plugins: false,
        }
    }
}

/// Canonicalize and jail a relative path strictly inside `root`.
///
/// Rejects absolute paths, `..` traversal components, and symlinks escaping `root`.
pub(super) fn jail_path_in_dir(root: &Path, rel: &str, label: &str) -> Result<PathBuf, String> {
    let raw = Path::new(rel);
    if raw.is_absolute()
        || raw
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        let msg = format!("{label} path '{rel}' rejected: traversal or absolute path forbidden");
        return Err(msg);
    }
    let canon_root = match fs::canonicalize(root) {
        Ok(p) => p,
        Err(e) => {
            let msg = format!("failed to canonicalize root '{}': {e}", root.display());
            return Err(msg);
        }
    };
    let joined = root.join(raw);
    let canon_target = match fs::canonicalize(&joined) {
        Ok(p) => p,
        Err(e) => {
            let msg = format!("missing or unreadable {label} '{}': {e}", joined.display());
            return Err(msg);
        }
    };
    if !canon_target.starts_with(&canon_root) {
        let msg = format!(
            "{label} path '{rel}' escapes allowed root '{}'",
            canon_root.display()
        );
        return Err(msg);
    }
    Ok(canon_target)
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

    /// Convenience constructor for a warning result.
    #[must_use]
    pub fn warn(summary: impl Into<String>, findings: Vec<String>) -> Self {
        Self {
            verdict: PolicyVerdict::Warn,
            summary: summary.into(),
            findings,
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

/// Generic fail-closed evaluator for `evaluator = "metric_ratchet"` rules.
///
/// Reads LIVE current values from `ctx.metrics_override`, `receipt_file` + `json_pointer`,
/// or a live `hql` scalar query. Never falls back to comparing `base` against itself.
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
        let baseline_path = match resolve_baseline_path(ctx) {
            Ok(p) => p,
            Err(msg) => return PolicyEvalResult::error(msg),
        };
        let base = match read_baseline_metric(&baseline_path, metric_key) {
            Ok(v) => v,
            Err(msg) => return PolicyEvalResult::error(msg),
        };
        let cur = match resolve_live_metric(rule, ctx, metric_key) {
            Ok(v) => v,
            Err(msg) => return PolicyEvalResult::error(msg),
        };
        let direction = param_str(rule, "direction").unwrap_or("higher_is_better");
        let tol_bps = if ctx.strict_ratchet {
            0
        } else {
            param_u64(rule, "tolerance_bps").unwrap_or(0)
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

/// Fixed-point micro-unit scale (`1.0 == 1_000_000`) for sub-millisecond float ratchets.
const METRIC_MICRO_SCALE: u64 = 1_000_000;

fn resolve_live_metric(
    rule: &PolicyRule,
    ctx: &PolicyContext<'_>,
    metric_key: &str,
) -> Result<u64, String> {
    if let Some(&v) = ctx.metrics_override.get(metric_key) {
        return Ok(v.saturating_mul(METRIC_MICRO_SCALE));
    }
    if let Some(rel) = param_str(rule, "receipt_file") {
        return read_receipt_metric(rule, ctx.workspace_root, rel, metric_key);
    }
    if let Some(sql) = param_str(rule, "hql") {
        return read_hql_scalar_metric(ctx, sql, metric_key);
    }
    let msg = format!(
        "metric_ratchet rule '{}' has no live metric source (provide metrics_override, receipt_file+json_pointer, or hql)",
        rule.id
    );
    Err(msg)
}

fn resolve_baseline_path(ctx: &PolicyContext<'_>) -> Result<PathBuf, String> {
    let Some(explicit) = &ctx.baseline_file else {
        return jail_path_in_dir(
            ctx.workspace_root,
            "security/release_baseline.json",
            "baseline_file",
        );
    };
    let rel_str = explicit.to_string_lossy();
    if !explicit.is_absolute() {
        return jail_path_in_dir(ctx.workspace_root, &rel_str, "baseline_file");
    }
    let canon_root = match fs::canonicalize(ctx.workspace_root) {
        Ok(p) => p,
        Err(e) => {
            let msg = format!("failed to canonicalize workspace_root: {e}");
            return Err(msg);
        }
    };
    let canon_target = match fs::canonicalize(explicit) {
        Ok(p) => p,
        Err(e) => {
            let msg = format!("missing baseline file '{}': {e}", explicit.display());
            return Err(msg);
        }
    };
    if !canon_target.starts_with(&canon_root) {
        let msg = format!(
            "baseline_file '{}' escapes workspace root '{}'",
            explicit.display(),
            canon_root.display()
        );
        return Err(msg);
    }
    Ok(canon_target)
}

fn read_receipt_metric(
    rule: &PolicyRule,
    workspace_root: &Path,
    rel: &str,
    metric_key: &str,
) -> Result<u64, String> {
    let path = jail_path_in_dir(workspace_root, rel, "receipt_file")?;
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            let msg = format!("missing receipt file '{}': {e}", path.display());
            return Err(msg);
        }
    };
    let doc: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            let msg = format!("invalid receipt JSON '{}': {e}", path.display());
            return Err(msg);
        }
    };
    let Some(pointer) = param_str(rule, "json_pointer") else {
        let msg = format!(
            "metric_ratchet rule '{}' with receipt_file requires json_pointer",
            rule.id
        );
        return Err(msg);
    };
    let Some(target) = doc.pointer(pointer) else {
        let msg = format!("receipt '{}' missing pointer '{pointer}'", path.display());
        return Err(msg);
    };
    if let Some(arr) = target.as_array() {
        return aggregate_json_array(rule, arr, metric_key);
    }
    json_number_to_u64(target, metric_key)
}

fn aggregate_json_array(
    rule: &PolicyRule,
    arr: &[serde_json::Value],
    metric_key: &str,
) -> Result<u64, String> {
    let filter_field = param_str(rule, "filter_field");
    let filter_equals = param_str(rule, "filter_equals");
    let value_pointer = param_str(rule, "value_pointer");
    let mut vals = Vec::new();
    for item in arr {
        if let (Some(field), Some(want)) = (filter_field, filter_equals)
            && item.get(field).and_then(serde_json::Value::as_str) != Some(want)
        {
            continue;
        }
        let leaf = match value_pointer {
            Some(ptr) => item.pointer(ptr),
            None => Some(item),
        };
        if let Some(v) = leaf {
            vals.push(json_number_to_u64(v, metric_key)?);
        }
    }
    if vals.is_empty() {
        let msg = format!("receipt array for '{metric_key}' matched 0 numeric values");
        return Err(msg);
    }
    let agg = param_str(rule, "aggregate").unwrap_or("median");
    compute_aggregate(&mut vals, agg)
}

fn compute_aggregate(vals: &mut [u64], agg: &str) -> Result<u64, String> {
    vals.sort_unstable();
    match agg {
        "min" | "first" => Ok(vals[0]),
        "max" => Ok(vals[vals.len() - 1]),
        "median" => Ok(vals[vals.len() / 2]),
        "mean" => {
            let sum: u128 = vals.iter().map(|&v| u128::from(v)).sum();
            let avg = sum / (vals.len() as u128);
            Ok(u64::try_from(avg).unwrap_or(u64::MAX))
        }
        other => {
            let msg = format!("unsupported receipt aggregate '{other}'");
            Err(msg)
        }
    }
}

fn read_hql_scalar_metric(
    ctx: &PolicyContext<'_>,
    sql: &str,
    metric_key: &str,
) -> Result<u64, String> {
    let Some(store) = ctx.store else {
        let msg = "metric_ratchet HQL source requires a mounted hypergraph store".to_owned();
        return Err(msg);
    };
    let rows = store.execute_readonly_hql(sql, 1, DEFAULT_HQL_MAX_STEPS)?;
    let Some(first_row) = rows.first() else {
        let msg = format!("metric_ratchet HQL query for '{metric_key}' returned 0 rows");
        return Err(msg);
    };
    let Some(first_val) = first_row.values().next() else {
        let msg = format!("metric_ratchet HQL query for '{metric_key}' returned 0 columns");
        return Err(msg);
    };
    json_number_to_u64(first_val, metric_key)
}

fn read_baseline_metric(path: &Path, metric_key: &str) -> Result<u64, String> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            let msg = format!("missing baseline file '{}': {e}", path.display());
            return Err(msg);
        }
    };
    let doc: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => {
            let msg = format!("invalid baseline JSON '{}': {e}", path.display());
            return Err(msg);
        }
    };
    let Some(metric_val) = doc.get("metrics").and_then(|m| m.get(metric_key)) else {
        let msg = format!("baseline '{}' missing metrics.{metric_key}", path.display());
        return Err(msg);
    };
    json_number_to_u64(metric_val, metric_key)
}

pub(super) fn json_number_to_u64(val: &serde_json::Value, key: &str) -> Result<u64, String> {
    if let Some(u) = val.as_u64() {
        return Ok(u.saturating_mul(METRIC_MICRO_SCALE));
    }
    if let Some(f) = val.as_f64()
        && f.is_finite()
        && f >= 0.0
    {
        #[allow(clippy::cast_precision_loss)]
        let scaled = (f * (METRIC_MICRO_SCALE as f64)).round();
        if let Ok(parsed) = format!("{scaled:.0}").parse::<u64>() {
            return Ok(parsed);
        }
    }
    let msg = format!("metric '{key}' is not a valid non-negative number");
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

pub(super) fn param_bool(rule: &PolicyRule, key: &str) -> Option<bool> {
    rule.params.get(key).and_then(toml::Value::as_bool)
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
