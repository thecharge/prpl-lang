//! SAST / `CxAST` / STRIDE strategy borrowing the shared [`AnalysisContext`].

use super::{
    AnalysisConfig, AnalysisContext, AnalysisDomain, AnalysisFinding, AnalysisStrategy, Severity,
    edge_key_at,
};
use crate::bidir_search::{BidirSearchIndex, DirectedCsr};
use crate::packed_csr::{PackedCsrGraph, edge_kind};
use prpl_constants::graph::{EDGE_IDX_ENV_READ, EDGE_IDX_STRIDE};
#[cfg(test)]
use std::collections::VecDeque;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

/// Stable strategy identifier for SAST / `CxAST` / STRIDE analysis.
pub const STRATEGY_SAST_CXAST: &str = "sast_cxast";

/// Built-in strategy for SAST rules, cross-crate source-to-sink reachability,
/// `unsafe_code = "forbid"` verification, and STRIDE test traceability.
pub struct SastCxastStrategy;

impl AnalysisStrategy for SastCxastStrategy {
    fn id(&self) -> &'static str {
        STRATEGY_SAST_CXAST
    }

    fn domain(&self) -> AnalysisDomain {
        AnalysisDomain::SastCxast
    }

    fn evaluate(
        &self,
        ctx: &AnalysisContext,
        cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>> {
        let mut findings = Vec::new();
        collect_security_edges(&ctx.csr, cfg, &mut findings);
        collect_source_to_sink_reachability(ctx, cfg, &mut findings);
        check_crate_unsafe_policy(&ctx.root, &mut findings);
        check_stride_traceability(ctx, &mut findings);
        Ok(findings)
    }
}

fn collect_security_edges(
    csr: &PackedCsrGraph,
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let mut emitted = 0usize;
    for (idx, &kind) in csr.edge_kinds.iter().enumerate() {
        if kind != edge_kind::IDX_SECURITY || emitted >= cfg.max_findings_per_detector {
            continue;
        }
        let Ok(e_ord) = u32::try_from(idx) else {
            continue;
        };
        let file = edge_key_at(csr, e_ord, 1)
            .unwrap_or("file:unknown")
            .strip_prefix("file:")
            .unwrap_or("unknown");
        let rule_raw = edge_key_at(csr, e_ord, 2).unwrap_or("rule:unknown");
        let rule = rule_raw.strip_prefix("rule:").unwrap_or(rule_raw);
        let line = edge_key_at(csr, e_ord, 3).unwrap_or("line:0");
        let severity = if rule.starts_with("hardcoded_") {
            Severity::Critical
        } else {
            Severity::High
        };
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::SastCxast,
            severity,
            rule: format!("sast_{rule}"),
            subject: format!("{file}:{line}"),
            detail: format!("indexed security rule `{rule}` triggered at {file} ({line})"),
        });
        emitted += 1;
    }
}

fn collect_source_to_sink_reachability(
    ctx: &AnalysisContext,
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let env_sources = collect_unreviewed_env_sources(ctx, cfg);
    let sink_units = collect_sink_units(ctx);
    let (dep_csr, _dep_keys, dep_ord) = DirectedCsr::from_string_adj(&ctx.dep_adjacency);
    let bidir_idx = BidirSearchIndex::new(dep_csr);

    let mut emitted = 0usize;
    for (src_unit, src_files) in &env_sources {
        if emitted >= cfg.max_findings_per_detector {
            break;
        }
        for (dst_unit, sinks) in &sink_units {
            let reached = if src_unit == dst_unit {
                true
            } else if let (Some(&s_ord), Some(&d_ord)) =
                (dep_ord.get(src_unit), dep_ord.get(dst_unit))
            {
                bidir_idx.shortest_path_bidir(s_ord, d_ord).reachable
            } else {
                false
            };
            if !reached {
                continue;
            }
            let has_critical = sinks
                .iter()
                .any(|s| cfg.critical_c11_sinks.iter().any(|c| c == s));
            let severity = if has_critical {
                Severity::High
            } else {
                Severity::Medium
            };
            let sink_list: Vec<&str> = sinks.iter().take(4).map(String::as_str).collect();
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::SastCxast,
                severity,
                rule: "sast_source_to_sink_reachability".to_string(),
                subject: format!("{src_unit} -> {dst_unit}"),
                detail: format!(
                    "{} unreviewed env-read source file(s) reach {} sink kind(s): {}",
                    src_files.len(),
                    sinks.len(),
                    sink_list.join(", ")
                ),
            });
            emitted += 1;
            if emitted >= cfg.max_findings_per_detector {
                break;
            }
        }
    }
}

fn collect_unreviewed_env_sources(
    ctx: &AnalysisContext,
    cfg: &AnalysisConfig,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut sources: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Some(&env_ord) = ctx.csr.key_to_node_ord.get(EDGE_IDX_ENV_READ) else {
        return sources;
    };
    for &(e_ord, pos) in ctx.csr.edges_for_node(env_ord) {
        if pos != 0 {
            continue;
        }
        let Some(file_k) = edge_key_at(&ctx.csr, e_ord, 1) else {
            continue;
        };
        let rel = file_k.strip_prefix("file:").unwrap_or(file_k);
        if cfg
            .env_read_owner_prefixes
            .iter()
            .any(|p| rel.starts_with(p.as_str()))
        {
            continue;
        }
        let unit = ctx
            .file_to_unit
            .get(file_k)
            .cloned()
            .unwrap_or_else(|| format!("file:{rel}"));
        sources.entry(unit).or_default().insert(rel.to_string());
    }
    sources
}

fn collect_sink_units(ctx: &AnalysisContext) -> BTreeMap<String, BTreeSet<String>> {
    let mut sinks: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (idx, &kind) in ctx.csr.edge_kinds.iter().enumerate() {
        if kind != edge_kind::IDX_C11_SINK {
            continue;
        }
        let Ok(e_ord) = u32::try_from(idx) else {
            continue;
        };
        let Some(file_k) = edge_key_at(&ctx.csr, e_ord, 1) else {
            continue;
        };
        let sink_k = edge_key_at(&ctx.csr, e_ord, 2).unwrap_or("sink:unknown");
        let sink_name = sink_k.strip_prefix("sink:").unwrap_or(sink_k);
        let unit = ctx
            .file_to_unit
            .get(file_k)
            .cloned()
            .unwrap_or_else(|| file_k.to_string());
        sinks.entry(unit).or_default().insert(sink_name.to_string());
    }
    sinks
}

#[cfg(test)]
fn bfs_reachable_units(start: &str, adj: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited.insert(start.to_string());
    queue.push_back(start.to_string());
    while let Some(cur) = queue.pop_front() {
        if let Some(neighbors) = adj.get(&cur) {
            for next in neighbors {
                if visited.insert(next.clone()) {
                    queue.push_back(next.clone());
                }
            }
        }
    }
    visited
}

fn check_crate_unsafe_policy(root: &Path, findings: &mut Vec<AnalysisFinding>) {
    let crates_dir = root.join("crates");
    let Ok(entries) = std::fs::read_dir(&crates_dir) else {
        return;
    };
    let mut crate_paths: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    crate_paths.sort();

    for dir in crate_paths {
        let manifest = dir.join("Cargo.toml");
        let Ok(raw) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let has_workspace_lints = raw.contains("[lints]") && raw.contains("workspace = true");
        let has_forbid = raw.contains("unsafe_code = \"forbid\"");
        if !has_workspace_lints && !has_forbid {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::SastCxast,
                severity: Severity::High,
                rule: "sast_missing_unsafe_forbid".to_string(),
                subject: format!("crates/{name}/Cargo.toml"),
                detail: "crate manifest lacks workspace lints or explicit unsafe_code = \"forbid\""
                    .to_string(),
            });
        }
    }
}

fn check_stride_traceability(ctx: &AnalysisContext, findings: &mut Vec<AnalysisFinding>) {
    let Some(&stride_ord) = ctx.csr.key_to_node_ord.get(EDGE_IDX_STRIDE) else {
        return;
    };
    let mut controls = BTreeSet::new();
    for &(e_ord, pos) in ctx.csr.edges_for_node(stride_ord) {
        if pos != 0 {
            continue;
        }
        if let Some(ctrl_k) = edge_key_at(&ctx.csr, e_ord, 2) {
            let name = ctrl_k.strip_prefix("stride:").unwrap_or(ctrl_k);
            controls.insert(name.to_string());
        }
    }
    for ctrl in controls {
        if !ctx.indexed_fn_suffixes.contains(&ctrl) {
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::SastCxast,
                severity: Severity::High,
                rule: "stride_control_unlinked".to_string(),
                subject: format!("stride:{ctrl}"),
                detail: format!(
                    "STRIDE control `{ctrl}` has no linked implementation or test function in hypergraph"
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite_store::SqliteHyperGraph;
    use prpl_test_support::TempWorkspace;

    #[test]
    fn bfs_and_env_source_prefix_filtering_work_in_isolation() {
        // Cycle a -> b -> a must terminate and include both.
        let adj = BTreeMap::from([
            ("a".to_owned(), BTreeSet::from(["b".to_owned()])),
            ("b".to_owned(), BTreeSet::from(["a".to_owned()])),
        ]);
        let reached = bfs_reachable_units("a", &adj);
        assert_eq!(reached, BTreeSet::from(["a".to_owned(), "b".to_owned()]));

        // collect_unreviewed_env_sources filters configured prefixes (starts_with, not ends_with)
        // and keeps unreviewed files.
        let ws = TempWorkspace::new("sast_unit");
        let store = SqliteHyperGraph::open(&ws.path().join("g.sqlite")).unwrap();
        store
            .record_edge(
                &[
                    EDGE_IDX_ENV_READ,
                    "file:crates/prpl-config/src/a.rs",
                    "line:1",
                ],
                1,
                0,
            )
            .unwrap();
        store
            .record_edge(
                &[
                    EDGE_IDX_ENV_READ,
                    "file:src/crates/prpl-config/b.rs",
                    "line:2",
                ],
                1,
                0,
            )
            .unwrap();
        let ctx = AnalysisContext::build(&store, ws.path()).unwrap();
        let cfg = AnalysisConfig::default();
        let sources = collect_unreviewed_env_sources(&ctx, &cfg);
        assert_eq!(sources.len(), 1);
        assert!(sources.contains_key("file:src/crates/prpl-config/b.rs"));
    }
}
