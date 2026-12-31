//! Hypergraph technical debt advisor (`Task 4.9`).
//!
//! Computes Newman-Girvan modularity gain (`dQ`), conductance (`phi`), closure-bloat (`beta`),
//! domain-mixing (`delta`), and cut-ratio (`gamma`) using 100% TOML-configured `[graph.debt]`
//! thresholds with strict mutual exclusion between `SPLIT` and `JOIN` recommendations.

use crate::packed_csr::{PackedCsrGraph, edge_kind};
use prpl_diag::error_text;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;

/// Filter mode for `prpl graph debt [--split|--join]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DebtMode {
    /// Emit both SPLIT and JOIN recommendations (mutually exclusive per module).
    All,
    /// Emit only SPLIT recommendations.
    Split,
    /// Emit only JOIN recommendations.
    Join,
}

/// Recommended refactoring action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum DebtAction {
    /// Module has cohesive sub-clusters with bloat/domain mixing -> split.
    Split,
    /// Two sibling modules are tightly coupled across their boundary -> join.
    Join,
}

/// Typed `[graph.debt]` thresholds (TOML-configurable, mirrors `prpl_config::graph_advisory::GraphDebtConfig`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DebtThresholds {
    /// Minimum Newman-Girvan modularity gain `dQ` for SPLIT.
    #[serde(default = "default_min_modularity_gain")]
    pub min_modularity_gain: f64,
    /// Maximum internal-cut conductance `phi` for SPLIT.
    #[serde(default = "default_max_split_conductance")]
    pub max_split_conductance: f64,
    /// Minimum closure-bloat ratio `beta` for SPLIT pressure.
    #[serde(default = "default_min_closure_bloat")]
    pub min_closure_bloat: f64,
    /// Minimum domain-mixing entropy `delta` for SPLIT pressure.
    #[serde(default = "default_min_domain_mixing")]
    pub min_domain_mixing: f64,
    /// Maximum cut-ratio `gamma` for JOIN (tight coupling).
    #[serde(default = "default_max_join_cut_ratio")]
    pub max_join_cut_ratio: f64,
    /// Minimum cross-boundary conductance `phi` for JOIN.
    #[serde(default = "default_min_join_conductance")]
    pub min_join_conductance: f64,
    /// Minimum nodes in a module before SPLIT applies.
    #[serde(default = "default_min_module_nodes")]
    pub min_module_nodes: usize,
    /// Maximum recommendations emitted.
    #[serde(default = "default_max_recommendations")]
    pub max_recommendations: usize,
}

const fn default_min_modularity_gain() -> f64 {
    0.05
}
const fn default_max_split_conductance() -> f64 {
    0.35
}
const fn default_min_closure_bloat() -> f64 {
    1.5
}
const fn default_min_domain_mixing() -> f64 {
    0.40
}
const fn default_max_join_cut_ratio() -> f64 {
    0.15
}
const fn default_min_join_conductance() -> f64 {
    0.60
}
const fn default_min_module_nodes() -> usize {
    4
}
const fn default_max_recommendations() -> usize {
    25
}

impl Default for DebtThresholds {
    fn default() -> Self {
        Self {
            min_modularity_gain: default_min_modularity_gain(),
            max_split_conductance: default_max_split_conductance(),
            min_closure_bloat: default_min_closure_bloat(),
            min_domain_mixing: default_min_domain_mixing(),
            max_join_cut_ratio: default_max_join_cut_ratio(),
            min_join_conductance: default_min_join_conductance(),
            min_module_nodes: default_min_module_nodes(),
            max_recommendations: default_max_recommendations(),
        }
    }
}

#[derive(Deserialize)]
struct ManifestGraphEnvelope {
    #[serde(default)]
    graph: Option<GraphSectionEnvelope>,
}

#[derive(Deserialize)]
struct GraphSectionEnvelope {
    #[serde(default)]
    debt: Option<DebtThresholds>,
}

impl DebtThresholds {
    /// Parse `[graph.debt]` from a `pkg.toml` string (falls back to defaults if absent).
    pub fn from_manifest_toml(raw: &str) -> io::Result<Self> {
        let env: ManifestGraphEnvelope = toml::from_str(raw).map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(error_text!(debt_config_parse), e),
            )
        })?;
        Ok(env.graph.and_then(|g| g.debt).unwrap_or_default())
    }
}

/// Quantitative metrics attached to a SPLIT or JOIN recommendation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DebtMetrics {
    /// Newman-Girvan modularity gain `dQ`.
    pub modularity_gain: f64,
    /// Boundary conductance `phi` in `[0.0, 1.0]`.
    pub conductance: f64,
    /// Transitive closure-bloat ratio `beta`.
    pub closure_bloat: f64,
    /// Normalized domain-mixing entropy `delta` in `[0.0, 1.0]`.
    pub domain_mixing: f64,
    /// Boundary cut-ratio `gamma` in `[0.0, 1.0]`.
    pub cut_ratio: f64,
}

/// One deterministic technical debt recommendation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DebtRecommendation {
    /// Recommended refactoring action (`SPLIT` or `JOIN`).
    pub action: DebtAction,
    /// Primary subject (module name for `SPLIT`, `"mod_a + mod_b"` for `JOIN`).
    pub subject: String,
    /// Modules involved in this recommendation (1 for `SPLIT`, 2 for `JOIN`).
    pub modules: Vec<String>,
    /// Five hypergraph structural metrics `(dQ, phi, beta, delta, gamma)`.
    pub metrics: DebtMetrics,
    /// Plain-English rationale referencing computed metrics.
    pub rationale: String,
}

/// Complete report emitted by `prpl graph debt`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DebtReport {
    /// Active filter mode (`all`, `split`, `join`).
    pub mode: DebtMode,
    /// Number of modules evaluated.
    pub modules_evaluated: usize,
    /// Count of `SPLIT` recommendations.
    pub split_count: usize,
    /// Count of `JOIN` recommendations.
    pub join_count: usize,
    /// Ordered deterministic recommendations.
    pub recommendations: Vec<DebtRecommendation>,
}

/// Module-level graph abstraction extracted from a [`PackedCsrGraph`] or synthetic fixtures.
#[derive(Debug, Clone, Default)]
pub struct ModuleGraph {
    /// Map from module name -> set of member node keys.
    pub module_nodes: BTreeMap<String, BTreeSet<String>>,
    /// Map from node key -> semantic domain tag (for `delta` entropy).
    pub node_domains: BTreeMap<String, String>,
    /// Undirected weighted/unweighted edges `(u, v)` between member nodes.
    pub node_edges: Vec<(String, String)>,
    /// Directed module dependency graph (for `beta` closure bloat).
    pub module_deps: BTreeMap<String, BTreeSet<String>>,
}

impl ModuleGraph {
    /// Extract a [`ModuleGraph`] from a [`PackedCsrGraph`] using `idx:file`, `idx:fn`, `idx:dep`,
    /// and `idx:call` edges.
    #[must_use]
    pub fn from_packed_csr(csr: &PackedCsrGraph) -> Self {
        let mut graph = Self::default();
        for (idx, &kind) in csr.edge_kinds.iter().enumerate() {
            let Ok(e_ord) = u32::try_from(idx) else {
                continue;
            };
            match kind {
                edge_kind::IDX_FILE => ingest_file_edge(csr, e_ord, &mut graph),
                edge_kind::IDX_FN => ingest_fn_edge(csr, e_ord, &mut graph),
                edge_kind::IDX_DEP => ingest_dep_edge(csr, e_ord, &mut graph),
                edge_kind::IDX_CALL => ingest_call_edge(csr, e_ord, &mut graph),
                _ => {}
            }
        }
        graph
    }
}

/// Evaluate technical debt directly over a [`PackedCsrGraph`].
#[must_use]
pub fn analyze_debt(csr: &PackedCsrGraph, cfg: &DebtThresholds, mode: DebtMode) -> DebtReport {
    let mg = ModuleGraph::from_packed_csr(csr);
    analyze_module_graph(&mg, cfg, mode)
}

/// Evaluate technical debt over an explicit [`ModuleGraph`] with strict SPLIT/JOIN mutual exclusion.
#[must_use]
pub fn analyze_module_graph(mg: &ModuleGraph, cfg: &DebtThresholds, mode: DebtMode) -> DebtReport {
    let mut split_recs = Vec::new();
    let mut split_modules = BTreeSet::new();

    for (module, nodes) in &mg.module_nodes {
        if let Some(rec) = evaluate_split_candidate(module, nodes, mg, cfg) {
            split_modules.insert(module.clone());
            split_recs.push(rec);
        }
    }

    let mut join_recs = Vec::new();
    let mod_list: Vec<&String> = mg.module_nodes.keys().collect();
    for (i, &m_a) in mod_list.iter().enumerate() {
        if split_modules.contains(m_a) {
            continue;
        }
        for &m_b in &mod_list[i + 1..] {
            if split_modules.contains(m_b) {
                continue;
            }
            if let Some(rec) = evaluate_join_candidate(m_a, m_b, mg, cfg) {
                join_recs.push(rec);
            }
        }
    }

    let mut recs = match mode {
        DebtMode::All => {
            let mut all = split_recs;
            all.extend(join_recs);
            all
        }
        DebtMode::Split => split_recs,
        DebtMode::Join => join_recs,
    };
    recs.sort_by(|a, b| {
        b.metrics
            .modularity_gain
            .total_cmp(&a.metrics.modularity_gain)
            .then_with(|| a.subject.cmp(&b.subject))
    });
    recs.truncate(cfg.max_recommendations);

    let split_count = recs
        .iter()
        .filter(|r| r.action == DebtAction::Split)
        .count();
    let join_count = recs.iter().filter(|r| r.action == DebtAction::Join).count();

    DebtReport {
        mode,
        modules_evaluated: mg.module_nodes.len(),
        split_count,
        join_count,
        recommendations: recs,
    }
}

fn evaluate_split_candidate(
    module: &str,
    nodes: &BTreeSet<String>,
    mg: &ModuleGraph,
    cfg: &DebtThresholds,
) -> Option<DebtRecommendation> {
    if nodes.len() < cfg.min_module_nodes {
        return None;
    }
    let (part_a, part_b) = bipartition_module(nodes, &mg.node_edges);
    if part_a.is_empty() || part_b.is_empty() {
        return None;
    }
    let (dq, phi, gamma) = compute_split_modularity_and_phi(&part_a, &part_b, &mg.node_edges);
    let beta = compute_closure_bloat(module, &mg.module_deps);
    let delta = compute_domain_mixing(nodes, &mg.node_domains);

    let split_pressure = beta >= cfg.min_closure_bloat || delta >= cfg.min_domain_mixing;
    if dq < cfg.min_modularity_gain || phi > cfg.max_split_conductance || !split_pressure {
        return None;
    }
    Some(DebtRecommendation {
        action: DebtAction::Split,
        subject: module.to_string(),
        modules: vec![module.to_string()],
        metrics: DebtMetrics {
            modularity_gain: round4(dq),
            conductance: round4(phi),
            closure_bloat: round4(beta),
            domain_mixing: round4(delta),
            cut_ratio: round4(gamma),
        },
        rationale: format!(
            "split {} ({} vs {} nodes): dQ={:.3}, phi={:.3}, beta={:.2}, delta={:.2}",
            module,
            part_a.len(),
            part_b.len(),
            dq,
            phi,
            beta,
            delta
        ),
    })
}

fn evaluate_join_candidate(
    m_a: &str,
    m_b: &str,
    mg: &ModuleGraph,
    cfg: &DebtThresholds,
) -> Option<DebtRecommendation> {
    let nodes_a = mg.module_nodes.get(m_a)?;
    let nodes_b = mg.module_nodes.get(m_b)?;
    if nodes_a.is_empty() || nodes_b.is_empty() {
        return None;
    }
    let (dq_split, phi, gamma) = compute_split_modularity_and_phi(nodes_a, nodes_b, &mg.node_edges);
    let dq_join = -dq_split;
    if phi < cfg.min_join_conductance || gamma > cfg.max_join_cut_ratio || dq_join < 0.0 {
        return None;
    }
    let beta = (compute_closure_bloat(m_a, &mg.module_deps)
        + compute_closure_bloat(m_b, &mg.module_deps))
        * 0.5;
    let mut union_nodes = nodes_a.clone();
    union_nodes.extend(nodes_b.iter().cloned());
    let delta = compute_domain_mixing(&union_nodes, &mg.node_domains);
    Some(DebtRecommendation {
        action: DebtAction::Join,
        subject: format!("{m_a} + {m_b}"),
        modules: vec![m_a.to_string(), m_b.to_string()],
        metrics: DebtMetrics {
            modularity_gain: round4(dq_join),
            conductance: round4(phi),
            closure_bloat: round4(beta),
            domain_mixing: round4(delta),
            cut_ratio: round4(gamma),
        },
        rationale: format!(
            "join {m_a} + {m_b}: cross-conductance phi={phi:.3}, cut_ratio={gamma:.3}, join dQ={dq_join:.3}"
        ),
    })
}

fn bipartition_module(
    nodes: &BTreeSet<String>,
    edges: &[(String, String)],
) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (u, v) in edges {
        if nodes.contains(u) && nodes.contains(v) && u != v {
            adj.entry(u.as_str()).or_default().push(v.as_str());
            adj.entry(v.as_str()).or_default().push(u.as_str());
        }
    }
    let mut part_a = BTreeSet::new();
    let target = nodes.len() / 2;
    if let Some(seed) = nodes.iter().next() {
        let mut q = VecDeque::from([seed.as_str()]);
        part_a.insert(seed.clone());
        while let Some(u) = q.pop_front() {
            if part_a.len() >= target {
                break;
            }
            if let Some(nbrs) = adj.get(u) {
                for &v in nbrs {
                    if part_a.len() < target && part_a.insert(v.to_string()) {
                        q.push_back(v);
                    }
                }
            }
        }
    }
    let part_b: BTreeSet<String> = nodes.difference(&part_a).cloned().collect();
    (part_a, part_b)
}

fn compute_split_modularity_and_phi(
    part_a: &BTreeSet<String>,
    part_b: &BTreeSet<String>,
    edges: &[(String, String)],
) -> (f64, f64, f64) {
    let mut e_aa = 0.0f64;
    let mut e_bb = 0.0f64;
    let mut cut = 0.0f64;
    for (u, v) in edges {
        let ua = part_a.contains(u);
        let ub = part_b.contains(u);
        let va = part_a.contains(v);
        let vb = part_b.contains(v);
        if ua && va {
            e_aa += 1.0;
        } else if ub && vb {
            e_bb += 1.0;
        } else if (ua && vb) || (ub && va) {
            cut += 1.0;
        }
    }
    let m = e_aa + e_bb + cut;
    if m <= 0.0 {
        return (0.0, 0.0, 1.0);
    }
    let vol_a = 2.0 * e_aa + cut;
    let vol_b = 2.0 * e_bb + cut;
    let two_m = 2.0 * m;
    let a_a = vol_a / two_m;
    let a_b = vol_b / two_m;
    // Newman-Girvan dQ of splitting {A U B} into {A, B}:
    // Q(split) - Q(merged) = (e_aa/m - a_a^2) + (e_bb/m - a_b^2) - (1.0 - 1.0^2)
    let dq = (e_aa / m - a_a * a_a) + (e_bb / m - a_b * a_b);
    let min_vol = vol_a.min(vol_b).max(1.0);
    let phi = (cut / min_vol).clamp(0.0, 1.0);
    let gamma = (1.0 - (cut / m)).clamp(0.0, 1.0);
    (dq, phi, gamma)
}

fn compute_closure_bloat(module: &str, deps: &BTreeMap<String, BTreeSet<String>>) -> f64 {
    let direct = deps.get(module).map_or(0, BTreeSet::len);
    if direct == 0 {
        return 1.0;
    }
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::from([module]);
    while let Some(cur) = queue.pop_front() {
        if let Some(nbrs) = deps.get(cur) {
            for n in nbrs {
                if visited.insert(n.as_str()) {
                    queue.push_back(n.as_str());
                }
            }
        }
    }
    #[allow(clippy::cast_precision_loss)]
    {
        (visited.len() as f64) / (direct as f64)
    }
}

fn compute_domain_mixing(nodes: &BTreeSet<String>, domains: &BTreeMap<String, String>) -> f64 {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for n in nodes {
        let tag = domains
            .get(n)
            .map_or_else(|| infer_domain_tag(n), String::as_str);
        *counts.entry(tag).or_insert(0) += 1;
    }
    if counts.len() <= 1 || nodes.is_empty() {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let total = nodes.len() as f64;
    let mut entropy = 0.0f64;
    for &c in counts.values() {
        #[allow(clippy::cast_precision_loss)]
        let p = (c as f64) / total;
        if p > 0.0 {
            entropy -= p * p.ln();
        }
    }
    #[allow(clippy::cast_precision_loss)]
    let max_h = (counts.len() as f64).ln();
    if max_h <= 0.0 {
        0.0
    } else {
        (entropy / max_h).clamp(0.0, 1.0)
    }
}

fn infer_domain_tag(node_key: &str) -> &str {
    let stripped = node_key
        .strip_prefix("fn:")
        .or_else(|| node_key.strip_prefix("file:"))
        .unwrap_or(node_key);
    stripped.split(['/', '_', ':']).next().unwrap_or("core")
}

fn ingest_file_edge(csr: &PackedCsrGraph, e_ord: u32, mg: &mut ModuleGraph) {
    let Some(file_k) = edge_key_at(csr, e_ord, 1) else {
        return;
    };
    let unit = edge_key_at(csr, e_ord, 2).unwrap_or("crate:root");
    mg.module_nodes
        .entry(unit.to_string())
        .or_default()
        .insert(file_k.to_string());
}

fn ingest_fn_edge(csr: &PackedCsrGraph, e_ord: u32, mg: &mut ModuleGraph) {
    let Some(file_k) = edge_key_at(csr, e_ord, 1) else {
        return;
    };
    let Some(fn_k) = edge_key_at(csr, e_ord, 2) else {
        return;
    };
    let unit = module_from_file(file_k);
    mg.module_nodes
        .entry(unit)
        .or_default()
        .insert(fn_k.to_string());
}

fn ingest_dep_edge(csr: &PackedCsrGraph, e_ord: u32, mg: &mut ModuleGraph) {
    let (Some(src), Some(dst)) = (edge_key_at(csr, e_ord, 1), edge_key_at(csr, e_ord, 2)) else {
        return;
    };
    mg.module_deps
        .entry(src.to_string())
        .or_default()
        .insert(dst.to_string());
    mg.node_edges.push((src.to_string(), dst.to_string()));
}

fn ingest_call_edge(csr: &PackedCsrGraph, e_ord: u32, mg: &mut ModuleGraph) {
    let (Some(src), Some(dst)) = (edge_key_at(csr, e_ord, 1), edge_key_at(csr, e_ord, 2)) else {
        return;
    };
    mg.node_edges.push((src.to_string(), dst.to_string()));
}

fn module_from_file(file_k: &str) -> String {
    let rel = file_k.strip_prefix("file:").unwrap_or(file_k);
    let mut parts = rel.split('/');
    match (parts.next(), parts.next()) {
        (Some("crates"), Some(c)) => format!("crate:{c}"),
        (Some(top), _) => format!("mod:{top}"),
        _ => "mod:root".to_string(),
    }
}

fn edge_key_at(csr: &PackedCsrGraph, e_ord: u32, pos: u16) -> Option<&str> {
    csr.nodes_for_edge(e_ord)
        .iter()
        .find(|&&(_, p)| p == pos)
        .and_then(|&(n_ord, _)| csr.node_keys.get(n_ord as usize))
        .map(String::as_str)
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}
