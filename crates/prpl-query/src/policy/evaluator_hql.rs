//! Generic `HqlEvaluator` (`evaluator = "hql"`) executing arbitrary read-only
//! SQL/CTE queries over the `SQLite` hypergraph views (`v_*`) and base tables.

use super::evaluator::{PolicyContext, PolicyEvalResult, PolicyEvaluator, param_str, param_u64};
use super::schema::{EvaluatorKind, PolicyRule};
use crate::sqlite_store::{DEFAULT_HQL_MAX_ROWS, DEFAULT_HQL_MAX_STEPS};
use std::collections::BTreeMap;

/// Generic evaluator executing user-authored read-only HQL (`SELECT`/`WITH`) rules.
#[derive(Debug, Default)]
pub struct HqlEvaluator;

impl PolicyEvaluator for HqlEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::Hql
    }

    fn evaluate(&self, rule: &PolicyRule, ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let Some(sql) = param_str(rule, "sql") else {
            return PolicyEvalResult::error(format!(
                "hql rule '{}' missing required string param 'sql'",
                rule.id
            ));
        };
        let Some(store) = ctx.store else {
            return PolicyEvalResult::error(format!(
                "hql rule '{}' requires a mounted SQLite hypergraph store",
                rule.id
            ));
        };
        let max_fetch = param_u64(rule, "max_fetch_rows")
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(DEFAULT_HQL_MAX_ROWS);
        let max_steps = param_u64(rule, "max_scan_steps")
            .and_then(|v| i32::try_from(v).ok())
            .unwrap_or(DEFAULT_HQL_MAX_STEPS);

        let rows = match store.execute_readonly_hql(sql, max_fetch, max_steps) {
            Ok(r) => r,
            Err(err) => return PolicyEvalResult::error(err),
        };
        evaluate_hql_rows(rule, &rows)
    }
}

fn evaluate_hql_rows(
    rule: &PolicyRule,
    rows: &[BTreeMap<String, serde_json::Value>],
) -> PolicyEvalResult {
    let count = rows.len() as u64;
    let expect = param_str(rule, "expect");
    let max_rows = param_u64(rule, "max_rows");
    let min_rows = param_u64(rule, "min_rows");

    let passed = if max_rows.is_some() || min_rows.is_some() {
        let ok_max = max_rows.is_none_or(|hi| count <= hi);
        let ok_min = min_rows.is_none_or(|lo| count >= lo);
        ok_max && ok_min
    } else {
        match expect.unwrap_or("empty") {
            "empty" => count == 0,
            "non_empty" => count > 0,
            other => {
                return PolicyEvalResult::error(format!(
                    "hql rule '{}' has invalid expect='{other}' (expected empty or non_empty)",
                    rule.id
                ));
            }
        }
    };

    if passed {
        PolicyEvalResult::pass(format!("hql matched {count} row(s)"))
    } else {
        let template = param_str(rule, "finding_template");
        let findings = rows
            .iter()
            .map(|row| format_row_finding(row, template))
            .collect();
        PolicyEvalResult::fail(
            format!("hql returned {count} row(s), violating expectation"),
            findings,
        )
    }
}

fn format_row_finding(row: &BTreeMap<String, serde_json::Value>, template: Option<&str>) -> String {
    if let Some(tpl) = template {
        let mut rendered = tpl.to_owned();
        for (k, v) in row {
            let placeholder = format!("{{{k}}}");
            let val_str = json_val_display(v);
            rendered = rendered.replace(&placeholder, &val_str);
        }
        return rendered;
    }
    serde_json::to_string(row).unwrap_or_default()
}

fn json_val_display(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "null".to_owned(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
