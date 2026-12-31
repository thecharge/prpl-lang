//! Memory & Performance strategies borrowing the shared [`AnalysisContext`].

use super::{
    AnalysisConfig, AnalysisContext, AnalysisDomain, AnalysisFinding, AnalysisStrategy,
    FunctionVectorItem, Severity, edge_key_at, is_non_production_path,
};
use crate::bidir_search::{BidirSearchIndex, DirectedCsr};
use crate::packed_csr::{PackedCsrGraph, edge_kind};
use crate::vector_embed::cosine_sq8;
use crate::vector_geometry::{
    DEFAULT_CENTERED_EPS, DEFAULT_HUBER_DELTA, WelfordStats, centered_cosine_sq8,
};
use prpl_constants::graph::{
    EDGE_IDX_DECL_RAW, EDGE_IDX_FN_ALLOC, EDGE_IDX_LOOP_REWIND_STATUS, HYPERVEC_DIM,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io;

/// Stable strategy identifier for Memory & Loop-Leak analysis.
pub const STRATEGY_MEMORY_LEAKS: &str = "memory_leaks";
/// Stable strategy identifier for Performance & `HyperVec` clone analysis.
pub const STRATEGY_PERF_CLONES: &str = "perf_clones";

/// Built-in strategy detecting transitive non-rewinding loop leaks, heap allocation
/// hotspots, and native C11 memory sink hotspots.
pub struct MemoryLeakStrategy;

impl AnalysisStrategy for MemoryLeakStrategy {
    fn id(&self) -> &'static str {
        STRATEGY_MEMORY_LEAKS
    }

    fn domain(&self) -> AnalysisDomain {
        AnalysisDomain::Memory
    }

    fn evaluate(
        &self,
        ctx: &AnalysisContext,
        cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>> {
        let mut findings = Vec::new();
        detect_loop_transitive_leaks(ctx, cfg, &mut findings);
        detect_memory_alloc_hotspots(&ctx.csr, cfg, &mut findings);
        detect_c11_memory_hotspots(&ctx.csr, cfg, &mut findings);
        Ok(findings)
    }
}

/// Built-in strategy detecting complexity/fan-out optimization candidates and
/// `HyperVec` SQ8 Type-2 / Type-3 semantic clones.
pub struct PerfCloneStrategy;

impl AnalysisStrategy for PerfCloneStrategy {
    fn id(&self) -> &'static str {
        STRATEGY_PERF_CLONES
    }

    fn domain(&self) -> AnalysisDomain {
        AnalysisDomain::Performance
    }

    fn evaluate(
        &self,
        ctx: &AnalysisContext,
        cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>> {
        let mut findings = Vec::new();
        analyze_complexity_and_fanout(ctx, cfg, &mut findings);
        let eligible: Vec<&FunctionVectorItem> = ctx
            .fn_vectors
            .iter()
            .filter(|v| {
                ctx.fn_line_counts
                    .get(&v.key)
                    .is_none_or(|&n| n >= cfg.min_clone_fn_lines)
            })
            .collect();
        emit_type2_clones(&eligible, cfg, &mut findings);
        emit_type3_semantic_clones(&eligible, cfg, &mut findings);
        Ok(findings)
    }
}

fn detect_loop_transitive_leaks(
    ctx: &AnalysisContext,
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let Some(&rewind_ord) = ctx.csr.key_to_node_ord.get(EDGE_IDX_LOOP_REWIND_STATUS) else {
        return;
    };
    let mut emitted = 0usize;
    for &(e_ord, pos) in ctx.csr.edges_for_node(rewind_ord) {
        if pos != 0 || emitted >= cfg.max_findings_per_detector {
            continue;
        }
        if edge_key_at(&ctx.csr, e_ord, 4) != Some("rewind_status:non_rewindable") {
            continue;
        }
        let file = edge_key_at(&ctx.csr, e_ord, 1)
            .unwrap_or("file:unknown")
            .strip_prefix("file:")
            .unwrap_or("unknown");
        if is_non_production_path(file) {
            continue;
        }
        let fn_key = edge_key_at(&ctx.csr, e_ord, 2).unwrap_or("fn:unknown");
        let loop_key = edge_key_at(&ctx.csr, e_ord, 3).unwrap_or("loop:unknown");
        let reason = edge_key_at(&ctx.csr, e_ord, 5).unwrap_or("rewind_reason:unknown");
        if let Some((owner, alloc_kind)) =
            find_transitive_alloc(loop_key, &ctx.loop_calls, &ctx.fn_calls, &ctx.alloc_owners)
        {
            findings.push(AnalysisFinding {
                domain: AnalysisDomain::Memory,
                severity: Severity::High,
                rule: "loop_transitive_alloc_leak".to_string(),
                subject: format!("{file} ({fn_key})"),
                detail: format!(
                    "non-rewinding loop `{loop_key}` ({reason}) transitively allocates {alloc_kind} via {owner}"
                ),
            });
            emitted += 1;
        }
    }
}

fn find_transitive_alloc(
    loop_key: &str,
    loop_calls: &BTreeMap<String, BTreeSet<String>>,
    fn_calls: &BTreeMap<String, BTreeSet<String>>,
    alloc_owners: &BTreeMap<String, BTreeSet<String>>,
) -> Option<(String, String)> {
    let mut adj: BTreeMap<String, BTreeSet<String>> = fn_calls.clone();
    if let Some(callees) = loop_calls.get(loop_key) {
        adj.entry(loop_key.to_string())
            .or_default()
            .extend(callees.iter().cloned());
    }
    let (csr, _keys, key_to_ord) = DirectedCsr::from_string_adj(&adj);
    let Some(&src_ord) = key_to_ord.get(loop_key) else {
        return alloc_owners
            .get(loop_key)
            .and_then(|k| k.iter().next())
            .map(|k| (loop_key.to_string(), k.clone()));
    };
    let index = BidirSearchIndex::new(csr);
    let mut best: Option<(usize, String, String)> = None;
    for (owner, kinds) in alloc_owners {
        let Some(first_kind) = kinds.iter().next() else {
            continue;
        };
        let Some(&dst_ord) = key_to_ord.get(owner) else {
            continue;
        };
        let res = index.shortest_path_bidir(src_ord, dst_ord);
        if let Some(dist) = res.distance
            && best.as_ref().is_none_or(|(bd, _, _)| dist < *bd)
        {
            best = Some((dist, owner.clone(), first_kind.clone()));
        }
    }
    best.map(|(_, owner, kind)| (owner, kind))
}

fn detect_memory_alloc_hotspots(
    csr: &PackedCsrGraph,
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let Some(&alloc_ord) = csr.key_to_node_ord.get(EDGE_IDX_FN_ALLOC) else {
        return;
    };
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for &(e_ord, pos) in csr.edges_for_node(alloc_ord) {
        if pos != 0 {
            continue;
        }
        let Some(owner) = edge_key_at(csr, e_ord, 2) else {
            continue;
        };
        if !owner.starts_with("fn:") {
            continue;
        }
        let file = edge_key_at(csr, e_ord, 1)
            .unwrap_or("")
            .strip_prefix("file:")
            .unwrap_or("");
        if is_non_production_path(file) {
            continue;
        }
        *counts.entry(owner.to_string()).or_insert(0) += 1;
    }
    let mut ranked: Vec<(usize, String)> = counts
        .into_iter()
        .filter(|(_, c)| *c >= cfg.hotspot_alloc_threshold)
        .map(|(k, c)| (c, k))
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (count, owner) in ranked.into_iter().take(cfg.max_findings_per_detector) {
        let severity = if count >= cfg.high_alloc_threshold {
            Severity::High
        } else {
            Severity::Medium
        };
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::Memory,
            severity,
            rule: "memory_alloc_hotspot".to_string(),
            subject: owner,
            detail: format!("{count} heap allocation sites indexed in function"),
        });
    }
}

fn detect_c11_memory_hotspots(
    csr: &PackedCsrGraph,
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (idx, &kind) in csr.edge_kinds.iter().enumerate() {
        if kind != edge_kind::IDX_C11_SINK {
            continue;
        }
        let Ok(e_ord) = u32::try_from(idx) else {
            continue;
        };
        let sink = edge_key_at(csr, e_ord, 2)
            .unwrap_or("")
            .strip_prefix("sink:")
            .unwrap_or("");
        if !cfg.c11_memory_sinks.iter().any(|s| s == sink) {
            continue;
        }
        let file = edge_key_at(csr, e_ord, 1)
            .unwrap_or("file:unknown")
            .strip_prefix("file:")
            .unwrap_or("unknown");
        *counts.entry(file.to_string()).or_insert(0) += 1;
    }
    let mut ranked: Vec<(usize, String)> = counts
        .into_iter()
        .filter(|(_, c)| *c >= cfg.c11_memory_sink_threshold)
        .map(|(k, c)| (c, k))
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (count, file) in ranked.into_iter().take(cfg.max_findings_per_detector) {
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::Memory,
            severity: Severity::Medium,
            rule: "c11_memory_sink_hotspot".to_string(),
            subject: file,
            detail: format!("{count} native C11 memory allocation/copy sinks"),
        });
    }
}

fn analyze_complexity_and_fanout(
    ctx: &AnalysisContext,
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let mut cc_candidates: Vec<(u64, u64, String)> = Vec::new();
    collect_idx_fn_complexity(&ctx.csr, cfg, &mut cc_candidates);
    collect_prpl_decl_complexity(&ctx.csr, cfg, &mut cc_candidates);
    cc_candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    for (cc, fn_lines, fn_key) in cc_candidates
        .into_iter()
        .take(cfg.max_findings_per_detector)
    {
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::Performance,
            severity: Severity::Medium,
            rule: "high_complexity_opt_candidate".to_string(),
            subject: fn_key,
            detail: format!(
                "cyclomatic complexity CC={cc}, lines={fn_lines} exceeds optimization budget"
            ),
        });
    }

    let mut fanout_ranked: Vec<(usize, String)> = ctx
        .fn_calls
        .iter()
        .filter(|(k, v)| {
            let rel = k
                .strip_prefix("fn:")
                .and_then(|rest| rest.split_once("::"))
                .map_or("", |(f, _)| f);
            !is_non_production_path(rel) && v.len() >= cfg.high_fan_out_threshold
        })
        .map(|(k, v)| (v.len(), k.clone()))
        .collect();
    fanout_ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (deg, fn_key) in fanout_ranked
        .into_iter()
        .take(cfg.max_findings_per_detector)
    {
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::Performance,
            severity: Severity::Low,
            rule: "high_fanout_opt_candidate".to_string(),
            subject: fn_key,
            detail: format!(
                "function invokes {deg} distinct callees (threshold {})",
                cfg.high_fan_out_threshold
            ),
        });
    }
}

fn collect_idx_fn_complexity(
    csr: &PackedCsrGraph,
    cfg: &AnalysisConfig,
    out: &mut Vec<(u64, u64, String)>,
) {
    for (idx, &kind) in csr.edge_kinds.iter().enumerate() {
        if kind != edge_kind::IDX_FN {
            continue;
        }
        let Ok(e_ord) = u32::try_from(idx) else {
            continue;
        };
        let file = edge_key_at(csr, e_ord, 1)
            .unwrap_or("")
            .strip_prefix("file:")
            .unwrap_or("");
        if is_non_production_path(file) || file.starts_with("editors/") {
            continue;
        }
        let cc = csr.samples[idx];
        let fn_lines = csr.total_ns[idx];
        if cc > cfg.hotspot_cc_threshold || fn_lines > cfg.hotspot_lines_threshold {
            let fn_key = edge_key_at(csr, e_ord, 2).unwrap_or("fn:unknown");
            out.push((cc, fn_lines, fn_key.to_string()));
        }
    }
}

fn collect_prpl_decl_complexity(
    csr: &PackedCsrGraph,
    cfg: &AnalysisConfig,
    out: &mut Vec<(u64, u64, String)>,
) {
    let Some(&decl_ord) = csr.key_to_node_ord.get(EDGE_IDX_DECL_RAW) else {
        return;
    };
    for &(e_ord, pos) in csr.edges_for_node(decl_ord) {
        if pos != 0 {
            continue;
        }
        let file = edge_key_at(csr, e_ord, 1)
            .unwrap_or("")
            .strip_prefix("file_ast:")
            .unwrap_or("");
        if is_non_production_path(file) {
            continue;
        }
        let idx = e_ord as usize;
        let cc = csr.samples.get(idx).copied().unwrap_or(0);
        let fn_lines = csr.total_ns.get(idx).copied().unwrap_or(0);
        if cc > cfg.hotspot_cc_threshold || fn_lines > cfg.hotspot_lines_threshold {
            let decl = edge_key_at(csr, e_ord, 2).unwrap_or("decl_raw:unknown");
            out.push((cc, fn_lines, decl.to_string()));
        }
    }
}

fn emit_type2_clones(
    items: &[&FunctionVectorItem],
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for it in items {
        if !it.t2_hash.is_empty() {
            groups
                .entry(it.t2_hash.as_str())
                .or_default()
                .push(it.key.as_str());
        }
    }
    let mut clusters: Vec<(usize, &str, Vec<&str>)> = groups
        .into_iter()
        .filter(|(_, m)| m.len() >= 2)
        .map(|(h, m)| (m.len(), h, m))
        .collect();
    clusters.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));

    for (count, hash, members) in clusters.into_iter().take(cfg.max_findings_per_detector) {
        let short = &hash[..hash.len().min(12)];
        let sample: Vec<&str> = members.iter().take(3).copied().collect();
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::Performance,
            severity: Severity::Low,
            rule: "hypervec_type2_exact_clone".to_string(),
            subject: sample.join(" <-> "),
            detail: format!("{count} alpha-normalized identical functions (t2:{short})"),
        });
    }
}

fn emit_type3_semantic_clones(
    items: &[&FunctionVectorItem],
    cfg: &AnalysisConfig,
    findings: &mut Vec<AnalysisFinding>,
) {
    let mut buckets: BTreeMap<u8, Vec<usize>> = BTreeMap::new();
    for (idx, it) in items.iter().enumerate() {
        let key = dominant_dim(&it.qvec);
        let entry = buckets.entry(key).or_default();
        if entry.len() < cfg.max_bucket_compare {
            entry.push(idx);
        }
    }

    let mut welford = WelfordStats::new(DEFAULT_HUBER_DELTA);
    for it in items {
        welford.update_sq8(&it.qvec);
    }
    let corpus_mean = welford.mean_array();
    let use_centered = items.len() >= 8;

    let mut pairs: Vec<(i32, usize, usize)> = Vec::new();
    for bucket in buckets.values() {
        for (pos_a, &ia) in bucket.iter().enumerate() {
            for &ib in &bucket[pos_a + 1..] {
                if items[ia].t2_hash == items[ib].t2_hash {
                    continue;
                }
                let sim = cosine_sq8(&items[ia].qvec, &items[ib].qvec);
                if use_centered {
                    let c_sim = centered_cosine_sq8(
                        &items[ia].qvec,
                        &items[ib].qvec,
                        &corpus_mean,
                        DEFAULT_CENTERED_EPS,
                    );
                    // Veto Proof 04 blind-spot false positives where centered vectors oppose.
                    if c_sim < -0.5 {
                        continue;
                    }
                }
                if sim >= cfg.min_clone_similarity {
                    #[allow(clippy::cast_possible_truncation)]
                    let sim_q = (sim * 10_000.0).round() as i32;
                    pairs.push((sim_q, ia, ib));
                }
            }
        }
    }
    pairs.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    for (sim_q, ia, ib) in pairs.into_iter().take(cfg.max_findings_per_detector) {
        #[allow(clippy::cast_precision_loss)]
        let sim = (sim_q as f32) / 10_000.0;
        findings.push(AnalysisFinding {
            domain: AnalysisDomain::Performance,
            severity: Severity::Low,
            rule: "hypervec_type3_semantic_clone".to_string(),
            subject: format!("{} <-> {}", items[ia].key, items[ib].key),
            detail: format!("HyperVec SQ8 cosine={sim:.4} semantic duplicate candidate"),
        });
    }
}

fn dominant_dim(qvec: &[i8; HYPERVEC_DIM]) -> u8 {
    let mut best = (i8::MIN, 0u8);
    for (i, &val) in qvec.iter().take(48).enumerate() {
        let Ok(dim) = u8::try_from(i) else {
            break;
        };
        if val > best.0 {
            best = (val, dim);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_dim_picks_first_max_within_first_48_dims() {
        let mut q = [0i8; HYPERVEC_DIM];
        q[2] = 50;
        q[7] = 50; // tie: strict `>` must keep earlier dim 2 (kills `>` -> `>=`)
        q[50] = 127; // dim >= 48 must be ignored (kills removing `.take(48)`)
        assert_eq!(dominant_dim(&q), 2);
    }
}
