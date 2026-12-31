//! Performance telemetry budget and static codegen guardrails for Gate #8 (`Task 3.10`).
//!
//! Emits `idx:codegen_guard` (`PRPL_INLINE` / `always_inline` bloat and non-`static` `.rodata`
//! vs `.text` const lookup tables) and indexes `benchmarks/perf_baselines.toml` into
//! `obs:perf_baseline` edges, failing closed on `> 10%` regression against `obs:perf_run`.

use super::{GateViolation, err_io};
use crate::graph::HyperGraph;
use crate::sqlite_store::{QueryFactory, SqliteHyperGraph};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

pub use prpl_constants::graph::{
    EDGE_IDX_CODEGEN_GUARD, EDGE_OBS_PERF_BASELINE, EDGE_OBS_PERF_RUN, PERF_BASELINES_TOML_REL,
};

/// Typed performance telemetry and codegen guardrail policy from `benchmarks/perf_baselines.toml`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct PerfBaselinesConfig {
    pub(super) budget: PerfBudget,
    pub(super) baselines: Vec<PerfBaselineEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
#[allow(clippy::struct_field_names)]
pub(super) struct PerfBudget {
    pub(super) max_regression_pct: f64,
    pub(super) max_inline_fn_lines: usize,
    pub(super) max_non_static_const_table_elems: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct PerfBaselineEntry {
    pub(super) benchmark: String,
    pub(super) metric: String,
    pub(super) baseline_value: u64,
}

impl Default for PerfBudget {
    fn default() -> Self {
        Self {
            max_regression_pct: 10.0,
            max_inline_fn_lines: 60,
            max_non_static_const_table_elems: 16,
        }
    }
}

impl PerfBaselinesConfig {
    pub(super) fn load(root: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(root.join(PERF_BASELINES_TOML_REL)) else {
            return Self::default();
        };
        toml::from_str::<Self>(&raw).unwrap_or_default()
    }
}

/// Index `benchmarks/perf_baselines.toml` into `obs:perf_baseline` hyperedges.
pub(super) fn index_perf_baselines(
    store: &mut SqliteHyperGraph,
    root: &Path,
    batch: &mut HyperGraph,
) -> io::Result<()> {
    store
        .delete_edges_by_kind(EDGE_OBS_PERF_BASELINE)
        .map_err(err_io)?;
    let cfg = PerfBaselinesConfig::load(root);
    for entry in &cfg.baselines {
        batch.add_edge(
            &[
                EDGE_OBS_PERF_BASELINE,
                &format!("bench:{}", entry.benchmark),
                &format!("metric:{}", entry.metric),
            ],
            entry.baseline_value,
            0,
        );
    }
    Ok(())
}

/// Scan a C11 or Rust production source file for `idx:codegen_guard` violations.
pub(super) fn index_file(
    graph: &mut HyperGraph,
    cfg: &PerfBaselinesConfig,
    rel: &str,
    file_key: &str,
    bytes: &[u8],
) {
    if is_ignored_path(rel) {
        return;
    }
    let ext = Path::new(rel).extension().and_then(|e| e.to_str());
    if !matches!(ext, Some("c" | "h" | "rs")) {
        return;
    }
    let src = String::from_utf8_lossy(bytes);
    scan_inline_bloat(graph, &cfg.budget, file_key, &src);
    if matches!(ext, Some("c" | "h")) {
        scan_non_static_const_tables(graph, &cfg.budget, file_key, &src);
    }
}

fn is_ignored_path(rel: &str) -> bool {
    rel.starts_with("tests/")
        || rel.contains("/tests/")
        || rel.ends_with("_test.rs")
        || rel.ends_with("_tests.rs")
        || rel.starts_with("examples/")
        || rel.starts_with("benchmarks/")
        || rel.contains("repo_index/")
}

fn scan_inline_bloat(graph: &mut HyperGraph, budget: &PerfBudget, file_key: &str, src: &str) {
    let lines: Vec<&str> = src.lines().collect();
    let mut idx = 0;
    while idx < lines.len() {
        let trimmed = lines[idx].trim();
        let is_forced_inline = (trimmed.starts_with("PRPL_INLINE ")
            || trimmed.contains("__attribute__((always_inline))")
            || trimmed.contains("#[inline(always)]"))
            && !trimmed.starts_with("#define")
            && !trimmed.starts_with("//");
        if !is_forced_inline {
            idx += 1;
            continue;
        }
        let start_line = idx + 1;
        if let Some(end_idx) = find_fn_body_end(&lines, idx) {
            let body_lines = end_idx.saturating_sub(idx) + 1;
            if body_lines > budget.max_inline_fn_lines {
                let tag = format!(
                    "codegen_violation:always_inline_bloat:line:{start_line}:lines={body_lines}>{}",
                    budget.max_inline_fn_lines
                );
                graph.add_edge(&[EDGE_IDX_CODEGEN_GUARD, file_key, &tag], 1, 0);
            }
            idx = end_idx + 1;
        } else {
            idx += 1;
        }
    }
}

fn find_fn_body_end(lines: &[&str], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut seen_open = false;
    for (i, raw) in lines.iter().enumerate().skip(start) {
        let line = raw.split("//").next().unwrap_or(raw);
        for b in line.bytes() {
            if b == b'{' {
                depth += 1;
                seen_open = true;
            } else if b == b'}' {
                depth = depth.saturating_sub(1);
                if seen_open && depth == 0 {
                    return Some(i);
                }
            }
        }
        if !seen_open && i > start + 6 {
            return None;
        }
    }
    None
}

fn scan_non_static_const_tables(
    graph: &mut HyperGraph,
    budget: &PerfBudget,
    file_key: &str,
    src: &str,
) {
    let lines: Vec<&str> = src.lines().collect();
    let mut brace_depth = 0usize;
    for (idx, raw) in lines.iter().enumerate() {
        let line = raw.split("//").next().unwrap_or(raw).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if brace_depth > 0
            && line.starts_with("const ")
            && !line.starts_with("static ")
            && line.contains('[')
            && line.contains('=')
            && line.contains('{')
        {
            let elems = count_initializer_elems(&lines, idx);
            if elems >= budget.max_non_static_const_table_elems {
                let tag = format!(
                    "codegen_violation:rodata_const_table:line:{}:elems={elems}",
                    idx + 1
                );
                graph.add_edge(&[EDGE_IDX_CODEGEN_GUARD, file_key, &tag], 1, 0);
            }
        }
        for b in line.bytes() {
            if b == b'{' {
                brace_depth += 1;
            } else if b == b'}' {
                brace_depth = brace_depth.saturating_sub(1);
            }
        }
    }
}

fn count_initializer_elems(lines: &[&str], start: usize) -> usize {
    let mut commas = 0usize;
    let mut depth = 0usize;
    let mut started = false;
    for raw in lines.iter().skip(start).take(32) {
        let line = raw.split("//").next().unwrap_or(raw);
        for b in line.bytes() {
            if b == b'{' {
                depth += 1;
                started = true;
            } else if b == b'}' {
                depth = depth.saturating_sub(1);
                if started && depth == 0 {
                    return commas + 1;
                }
            } else if started && b == b',' {
                commas += 1;
            }
        }
    }
    commas
}

/// Record a live performance telemetry run (`obs:perf_run`) into `store`.
pub fn record_perf_run(
    store: &SqliteHyperGraph,
    benchmark: &str,
    metric: &str,
    observed_value: u64,
) -> io::Result<String> {
    store
        .record_edge(
            &[
                EDGE_OBS_PERF_RUN,
                &format!("bench:{benchmark}"),
                &format!("metric:{metric}"),
            ],
            observed_value,
            0,
        )
        .map_err(err_io)
}

/// Gate #8: fail closed on `idx:codegen_guard` violations and `> max_regression_pct` regressions
/// between `obs:perf_baseline` and `obs:perf_run`.
pub fn gate_perf_telemetry_budget(
    store: &SqliteHyperGraph,
    root: &Path,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    check_codegen_guards(store, violations)?;
    let cfg = PerfBaselinesConfig::load(root);
    let baselines = load_perf_observations(store, EDGE_OBS_PERF_BASELINE)?;
    let runs = load_perf_observations(store, EDGE_OBS_PERF_RUN)?;

    for ((bench, metric), observed) in &runs {
        let Some(&baseline) = baselines.get(&(bench.clone(), metric.clone())) else {
            continue;
        };
        if baseline == 0 {
            continue;
        }
        #[allow(clippy::cast_precision_loss)]
        let pct = ((*observed as f64) - (baseline as f64)) * 100.0 / (baseline as f64);
        if pct > cfg.budget.max_regression_pct {
            violations.push(GateViolation {
                rule: "perf_telemetry_budget".to_string(),
                subject: format!("{bench}::{metric}"),
                detail: format!(
                    "observed={observed} exceeds baseline={baseline} by +{pct:.1}% (max +{:.1}%)",
                    cfg.budget.max_regression_pct
                ),
            });
        }
    }
    Ok(())
}

fn check_codegen_guards(
    store: &SqliteHyperGraph,
    violations: &mut Vec<GateViolation>,
) -> io::Result<()> {
    let mut stmt = QueryFactory::prepare(store.conn(), QueryFactory::SQL_TWO_SLOT_EDGES_BY_KIND)
        .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![EDGE_IDX_CODEGEN_GUARD.as_bytes()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err_io)?;
    for row in rows {
        let (fkey, tag) = row.map_err(err_io)?;
        if tag.starts_with("codegen_violation:") {
            let rel = fkey.strip_prefix("file:").unwrap_or(&fkey);
            violations.push(GateViolation {
                rule: "codegen_guard".to_string(),
                subject: rel.to_string(),
                detail: tag,
            });
        }
    }
    Ok(())
}

fn load_perf_observations(
    store: &SqliteHyperGraph,
    kind: &str,
) -> io::Result<BTreeMap<(String, String), u64>> {
    let mut stmt = QueryFactory::prepare(
        store.conn(),
        QueryFactory::SQL_TWO_SLOT_EDGE_SAMPLES_BY_KIND,
    )
    .map_err(err_io)?;
    let rows = stmt
        .query_map(rusqlite::params![kind.as_bytes()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(err_io)?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (bench_k, metric_k, val) = row.map_err(err_io)?;
        let bench = bench_k
            .strip_prefix("bench:")
            .unwrap_or(&bench_k)
            .to_string();
        let metric = metric_k
            .strip_prefix("metric:")
            .unwrap_or(&metric_k)
            .to_string();
        out.insert((bench, metric), u64::try_from(val).unwrap_or(0));
    }
    Ok(out)
}
