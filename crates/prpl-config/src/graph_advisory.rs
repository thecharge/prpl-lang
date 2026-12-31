//! Typed `[graph.debt]` and `[lsp.advisories]` configuration schemas (`Tasks 4.9`, `4.10`).

use serde::{Deserialize, Serialize};

/// Typed `[graph]` manifest section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphConfig {
    /// Hypergraph technical debt advisor thresholds (`[graph.debt]`).
    #[serde(default)]
    pub debt: GraphDebtConfig,
}

/// Typed `[graph.debt]` thresholds for mutual-exclusion SPLIT / JOIN recommendations (`Task 4.9`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphDebtConfig {
    /// Minimum Newman-Girvan modularity gain `dQ` to recommend a SPLIT.
    #[serde(default = "default_min_modularity_gain")]
    pub min_modularity_gain: f64,
    /// Maximum conductance `phi` for a clean SPLIT partition.
    #[serde(default = "default_max_split_conductance")]
    pub max_split_conductance: f64,
    /// Minimum closure-bloat ratio `beta` to trigger SPLIT pressure.
    #[serde(default = "default_min_closure_bloat")]
    pub min_closure_bloat: f64,
    /// Minimum domain-mixing entropy `delta` to trigger SPLIT pressure.
    #[serde(default = "default_min_domain_mixing")]
    pub min_domain_mixing: f64,
    /// Maximum cut-ratio `gamma` for a JOIN recommendation (tight coupling).
    #[serde(default = "default_max_join_cut_ratio")]
    pub max_join_cut_ratio: f64,
    /// Minimum cross-boundary conductance `phi` for a JOIN recommendation.
    #[serde(default = "default_min_join_conductance")]
    pub min_join_conductance: f64,
    /// Minimum nodes in a module before SPLIT analysis applies.
    #[serde(default = "default_min_module_nodes")]
    pub min_module_nodes: usize,
    /// Maximum recommendations emitted per report.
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

impl Default for GraphDebtConfig {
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

impl PartialEq for GraphDebtConfig {
    fn eq(&self, other: &Self) -> bool {
        self.min_modularity_gain.to_bits() == other.min_modularity_gain.to_bits()
            && self.max_split_conductance.to_bits() == other.max_split_conductance.to_bits()
            && self.min_closure_bloat.to_bits() == other.min_closure_bloat.to_bits()
            && self.min_domain_mixing.to_bits() == other.min_domain_mixing.to_bits()
            && self.max_join_cut_ratio.to_bits() == other.max_join_cut_ratio.to_bits()
            && self.min_join_conductance.to_bits() == other.min_join_conductance.to_bits()
            && self.min_module_nodes == other.min_module_nodes
            && self.max_recommendations == other.max_recommendations
    }
}

impl Eq for GraphDebtConfig {}

/// Typed `[lsp]` manifest section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspConfig {
    /// Incremental LSP advisory settings (`[lsp.advisories]`).
    #[serde(default)]
    pub advisories: LspAdvisoryConfig,
}

/// Typed `[lsp.advisories]` configuration with anti-noise cooldown and cap guards (`Task 4.10`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LspAdvisoryConfig {
    /// Enable incremental `HINT` / `INFORMATION` advisories (`ADV001-ADV004`).
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Minimum milliseconds between advisory re-emissions for the same document URI.
    #[serde(default = "default_cooldown_ms")]
    pub cooldown_ms: u64,
    /// Maximum advisory diagnostics emitted per open document.
    #[serde(default = "default_max_diagnostics_per_file")]
    pub max_diagnostics_per_file: usize,
    /// Line-count threshold for `ADV001` split-candidate hints.
    #[serde(default = "default_max_fn_lines_hint")]
    pub max_fn_lines_hint: usize,
    /// Parameter-count threshold for `ADV004` complexity-budget hints.
    #[serde(default = "default_max_fn_params_hint")]
    pub max_fn_params_hint: usize,
    /// Branch-count threshold for `ADV004` complexity-budget hints.
    #[serde(default = "default_max_fn_branches_hint")]
    pub max_fn_branches_hint: usize,
    /// Minimum sibling tiny helper count before emitting `ADV002` join-candidate hints.
    #[serde(default = "default_min_join_helpers")]
    pub min_join_helpers: usize,
    /// Maximum lines for a tiny helper considered by `ADV002` join-candidate hints.
    #[serde(default = "default_max_tiny_helper_lines")]
    pub max_tiny_helper_lines: usize,
}

const fn default_enabled() -> bool {
    true
}
const fn default_cooldown_ms() -> u64 {
    250
}
const fn default_max_diagnostics_per_file() -> usize {
    8
}
const fn default_max_fn_lines_hint() -> usize {
    60
}
const fn default_max_fn_params_hint() -> usize {
    6
}
const fn default_max_fn_branches_hint() -> usize {
    10
}
const fn default_min_join_helpers() -> usize {
    3
}
const fn default_max_tiny_helper_lines() -> usize {
    4
}

impl Default for LspAdvisoryConfig {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            cooldown_ms: default_cooldown_ms(),
            max_diagnostics_per_file: default_max_diagnostics_per_file(),
            max_fn_lines_hint: default_max_fn_lines_hint(),
            max_fn_params_hint: default_max_fn_params_hint(),
            max_fn_branches_hint: default_max_fn_branches_hint(),
            min_join_helpers: default_min_join_helpers(),
            max_tiny_helper_lines: default_max_tiny_helper_lines(),
        }
    }
}
