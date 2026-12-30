#![forbid(unsafe_code)]
//! Unified Hypergraph + `HyperVec` multi-domain program analysis engine.
//!
//! Structured around four extensible design patterns:
//! - [`AnalysisContext`]: builds one revision-verified [`PackedCsrGraph`] projection,
//!   loads `HyperVec` SQ8 embeddings, and pre-indexes shared adjacency/token maps once.
//! - [`AnalysisConfig`]: typed TOML-deserializable thresholds, domain/strategy filters,
//!   and fail-on severity policy (zero hardcoded magic numbers in strategy logic).
//! - [`AnalysisStrategy`] + [`AnalysisRegistry`]: pluggable domain passes borrowing
//!   `&AnalysisContext` and `&AnalysisConfig`.
//! - [`AnalysisPipeline`]: orchestrates one-shot context construction, executes enabled
//!   strategies with per-strategy telemetry, and evaluates fail-closed gates.

pub mod config;
pub mod context;
pub mod coverage_specs;
pub mod memory_perf;
pub mod sast;
#[cfg(test)]
mod tests;

pub use config::AnalysisConfig;
pub use context::{AnalysisContext, FunctionVectorItem};

use crate::packed_csr::PackedCsrGraph;
use crate::repo_index::GateViolation;
use crate::sqlite_store::SqliteHyperGraph;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::Instant;

/// Program analysis domain covered by the unified hypergraph analyzer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisDomain {
    /// SAST, `CxAST` cross-file reachability, security sinks, and STRIDE traceability.
    SastCxast,
    /// Loop allocation leaks and memory-heavy allocation hotspots.
    Memory,
    /// Complexity/fan-out optimization candidates and `HyperVec` semantic clones.
    Performance,
    /// Pre-mutation unit-test gap detection over indexed mutable sites.
    QualityMutants,
    /// `OpenSpec` requirement-to-implementation and test traceability.
    SpecTraceability,
}

impl AnalysisDomain {
    /// Canonical ordered list of all five analysis domains.
    pub const ALL: [Self; 5] = [
        Self::SastCxast,
        Self::Memory,
        Self::Performance,
        Self::QualityMutants,
        Self::SpecTraceability,
    ];

    /// Machine-readable snake-case key for JSON maps, TOML config, and CLI filters.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SastCxast => "sast_cxast",
            Self::Memory => "memory",
            Self::Performance => "performance",
            Self::QualityMutants => "quality_mutants",
            Self::SpecTraceability => "spec_traceability",
        }
    }

    /// Parse a CLI/config domain token into an [`AnalysisDomain`].
    #[must_use]
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sast_cxast" | "sast" | "security" => Some(Self::SastCxast),
            "memory" | "mem" => Some(Self::Memory),
            "performance" | "perf" => Some(Self::Performance),
            "quality_mutants" | "mutants" | "quality" => Some(Self::QualityMutants),
            "spec_traceability" | "specs" | "spec" => Some(Self::SpecTraceability),
            _ => None,
        }
    }

    /// Human-readable display label for CLI summaries.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::SastCxast => "SAST/CxAST",
            Self::Memory => "Memory",
            Self::Performance => "Performance",
            Self::QualityMutants => "Mutant/Test Gaps",
            Self::SpecTraceability => "Spec Traceability",
        }
    }
}

/// Ordered finding severity (most severe first for deterministic sorting).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Confirmed critical security defect (e.g., hardcoded secret).
    Critical,
    /// High-impact defect (e.g., transitive loop leak, unsafe sink, unlinked STRIDE control).
    High,
    /// Medium-impact risk or coverage gap.
    Medium,
    /// Low-severity optimization or clone advisory.
    Low,
    /// Informational summary metric.
    Info,
}

impl Severity {
    /// Machine-readable lowercase severity name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Info => "info",
        }
    }
}

/// One structured program-analysis finding produced by a strategy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalysisFinding {
    /// Analysis domain that produced this finding.
    pub domain: AnalysisDomain,
    /// Severity level of the finding.
    pub severity: Severity,
    /// Stable rule identifier (e.g., `loop_transitive_alloc_leak`).
    pub rule: String,
    /// Affected file, function, crate, or requirement identifier.
    pub subject: String,
    /// Concise plain-English explanation with measured metrics.
    pub detail: String,
}

/// Per-domain finding counts grouped by severity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainSummary {
    /// Total findings in this domain.
    pub total: usize,
    /// Critical findings.
    pub critical: usize,
    /// High findings.
    pub high: usize,
    /// Medium findings.
    pub medium: usize,
    /// Low findings.
    pub low: usize,
    /// Informational findings.
    pub info: usize,
}

impl DomainSummary {
    fn record(&mut self, severity: Severity) {
        self.total += 1;
        match severity {
            Severity::Critical => self.critical += 1,
            Severity::High => self.high += 1,
            Severity::Medium => self.medium += 1,
            Severity::Low => self.low += 1,
            Severity::Info => self.info += 1,
        }
    }
}

/// Execution telemetry for one strategy pass inside [`AnalysisPipeline`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrategyTelemetry {
    /// Stable strategy identifier (e.g., `sast_cxast`).
    pub id: String,
    /// Domain owned by this strategy.
    pub domain: AnalysisDomain,
    /// Number of findings emitted by this strategy.
    pub findings: usize,
    /// Wall time spent executing this strategy (milliseconds).
    pub elapsed_ms: u64,
}

/// Aggregate `OpenSpec` requirement-to-code/test traceability metrics.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecTraceabilityMetrics {
    /// Number of `openspec/specs/*/spec.md` specifications scanned.
    pub total_specs: usize,
    /// Total `### Requirement:` entries discovered across all specs.
    pub total_requirements: usize,
    /// Requirements linked to at least one indexed implementation or test node.
    pub linked_requirements: usize,
    /// Requirements with zero linked implementation or test nodes.
    pub unlinked_requirements: usize,
    /// Coverage percentage scaled by 10 (e.g. `925` means `92.5%`).
    pub coverage_pct_x10: u32,
}

/// Complete report returned by [`AnalysisPipeline::run`] and [`analyze_workspace`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedAnalysisReport {
    /// Verified `SQLite` authority revision token bound to the CSR projection.
    pub db_revision: String,
    /// Number of hypergraph nodes projected into Packed CSR.
    pub csr_nodes: usize,
    /// Number of hyperedges projected into Packed CSR.
    pub csr_edges: usize,
    /// Number of incidence entries projected into Packed CSR.
    pub csr_incidence: usize,
    /// Wall time spent projecting `SQLite` into Packed CSR (milliseconds).
    pub csr_build_ms: u64,
    /// Total wall time for context construction plus all enabled strategies (milliseconds).
    pub total_elapsed_ms: u64,
    /// Per-strategy execution telemetry.
    pub strategy_telemetry: Vec<StrategyTelemetry>,
    /// Finding counts per analysis domain.
    pub domain_summaries: BTreeMap<String, DomainSummary>,
    /// `OpenSpec` requirement traceability summary.
    pub spec_traceability: SpecTraceabilityMetrics,
    /// Deterministically sorted findings across all enabled strategies.
    pub findings: Vec<AnalysisFinding>,
}

/// Pluggable analysis strategy borrowing the shared [`AnalysisContext`].
pub trait AnalysisStrategy: Send + Sync {
    /// Unique stable identifier for filtering and telemetry.
    fn id(&self) -> &'static str;
    /// Program analysis domain owned by this strategy.
    fn domain(&self) -> AnalysisDomain;
    /// Execute analysis against `ctx` using policy thresholds in `cfg`.
    fn evaluate(
        &self,
        ctx: &AnalysisContext,
        cfg: &AnalysisConfig,
    ) -> io::Result<Vec<AnalysisFinding>>;
}

/// Registry of built-in and custom [`AnalysisStrategy`] implementations.
#[derive(Default)]
pub struct AnalysisRegistry {
    strategies: Vec<Box<dyn AnalysisStrategy>>,
}

impl AnalysisRegistry {
    /// Create an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            strategies: Vec::new(),
        }
    }

    /// Create a registry pre-populated with all five built-in domain strategies.
    #[must_use]
    pub fn with_builtins() -> Self {
        let mut reg = Self::new();
        reg.register(Box::new(sast::SastCxastStrategy));
        reg.register(Box::new(memory_perf::MemoryLeakStrategy));
        reg.register(Box::new(memory_perf::PerfCloneStrategy));
        reg.register(Box::new(coverage_specs::MutantGapStrategy));
        reg.register(Box::new(coverage_specs::SpecTraceabilityStrategy));
        reg
    }

    /// Register a built-in or custom strategy.
    pub fn register(&mut self, strategy: Box<dyn AnalysisStrategy>) {
        self.strategies.push(strategy);
    }

    /// Inspect all registered strategies in deterministic registration order.
    #[must_use]
    pub fn strategies(&self) -> &[Box<dyn AnalysisStrategy>] {
        &self.strategies
    }
}

/// Orchestrator that builds [`AnalysisContext`] once and executes enabled strategies.
pub struct AnalysisPipeline {
    registry: AnalysisRegistry,
    config: AnalysisConfig,
}

impl AnalysisPipeline {
    /// Create a pipeline with an explicit registry and configuration.
    #[must_use]
    pub fn new(registry: AnalysisRegistry, config: AnalysisConfig) -> Self {
        Self { registry, config }
    }

    /// Create a pipeline with the five built-in strategies and `config`.
    #[must_use]
    pub fn with_default_builtins(config: AnalysisConfig) -> Self {
        Self::new(AnalysisRegistry::with_builtins(), config)
    }

    /// Execute the pipeline once against `store` and `root`.
    pub fn run(&self, store: &SqliteHyperGraph, root: &Path) -> io::Result<UnifiedAnalysisReport> {
        let total_start = Instant::now();
        let ctx = AnalysisContext::build(store, root)?;
        let mut findings = Vec::new();
        let mut strategy_telemetry = Vec::new();

        for strategy in self.registry.strategies() {
            let id = strategy.id();
            let domain = strategy.domain();
            if !self.config.allows_strategy(id, domain) {
                continue;
            }
            let s_start = Instant::now();
            let mut emitted = strategy.evaluate(&ctx, &self.config)?;
            let elapsed_ms = u64::try_from(s_start.elapsed().as_millis()).unwrap_or(u64::MAX);
            strategy_telemetry.push(StrategyTelemetry {
                id: id.to_string(),
                domain,
                findings: emitted.len(),
                elapsed_ms,
            });
            findings.append(&mut emitted);
        }

        let spec_traceability = if self.config.allows_strategy(
            coverage_specs::STRATEGY_SPEC_TRACE,
            AnalysisDomain::SpecTraceability,
        ) {
            coverage_specs::compute_spec_metrics(&ctx)?
        } else {
            SpecTraceabilityMetrics::default()
        };

        findings.sort_by(|a, b| {
            a.domain
                .cmp(&b.domain)
                .then_with(|| a.severity.cmp(&b.severity))
                .then_with(|| a.rule.cmp(&b.rule))
                .then_with(|| a.subject.cmp(&b.subject))
                .then_with(|| a.detail.cmp(&b.detail))
        });

        let mut domain_summaries = BTreeMap::new();
        for domain in AnalysisDomain::ALL {
            domain_summaries.insert(domain.as_str().to_string(), DomainSummary::default());
        }
        for f in &findings {
            if let Some(summary) = domain_summaries.get_mut(f.domain.as_str()) {
                summary.record(f.severity);
            }
        }

        let total_elapsed_ms = u64::try_from(total_start.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(UnifiedAnalysisReport {
            db_revision: ctx.csr.db_revision,
            csr_nodes: ctx.csr.node_ids.len(),
            csr_edges: ctx.csr.edge_ids.len(),
            csr_incidence: ctx.csr.node_edge_entries.len(),
            csr_build_ms: ctx.csr_build_ms,
            total_elapsed_ms,
            strategy_telemetry,
            domain_summaries,
            spec_traceability,
            findings,
        })
    }
}

/// Run unified multi-domain analysis with workspace `[analysis]` config (or defaults).
pub fn analyze_workspace(
    store: &SqliteHyperGraph,
    root: &Path,
) -> io::Result<UnifiedAnalysisReport> {
    let config = AnalysisConfig::load_from_workspace(root)?;
    analyze_workspace_with_config(store, root, config)
}

/// Run unified multi-domain analysis with an explicit [`AnalysisConfig`].
pub fn analyze_workspace_with_config(
    store: &SqliteHyperGraph,
    root: &Path,
    config: AnalysisConfig,
) -> io::Result<UnifiedAnalysisReport> {
    AnalysisPipeline::with_default_builtins(config).run(store, root)
}

/// Evaluate blocking unified-analyzer findings as [`GateViolation`] entries for
/// direct integration into `prpl graph gates` (pre-commit and `preflight`).
pub fn evaluate_unified_gates(
    store: &SqliteHyperGraph,
    root: &Path,
) -> io::Result<Vec<GateViolation>> {
    let config = AnalysisConfig::load_from_workspace(root)?;
    let report = analyze_workspace_with_config(store, root, config.clone())?;
    Ok(report
        .findings
        .into_iter()
        .filter(|f| is_blocking_gate_finding(f, config.fail_on_severity))
        .map(|f| GateViolation {
            rule: f.rule,
            subject: f.subject,
            detail: f.detail,
        })
        .collect())
}

/// Return `true` when `finding` is an exact defect at or above `fail_on` severity.
#[must_use]
pub fn is_blocking_gate_finding(finding: &AnalysisFinding, fail_on: Severity) -> bool {
    finding.severity <= fail_on
        && matches!(
            finding.domain,
            AnalysisDomain::SastCxast | AnalysisDomain::Memory
        )
}

/// Extract the node key at `target_pos` for a given CSR edge ordinal.
pub(crate) fn edge_key_at(csr: &PackedCsrGraph, edge_ord: u32, target_pos: u16) -> Option<&str> {
    csr.nodes_for_edge(edge_ord)
        .iter()
        .find(|&&(_, pos)| pos == target_pos)
        .and_then(|&(n_ord, _)| csr.node_keys.get(n_ord as usize))
        .map(String::as_str)
}

/// Return `true` when `rel` belongs to vendored, generated, or test/example paths.
pub(crate) fn is_non_production_path(rel: &str) -> bool {
    rel.starts_with("tests/")
        || rel.starts_with("examples/")
        || rel.starts_with("benchmarks/")
        || rel.starts_with("web/vendor/")
        || rel.starts_with("web/pkg/")
        || rel.starts_with("site/")
        || rel.contains("/vendor/")
        || rel.ends_with("_test.rs")
        || rel.ends_with("_test.prpl")
        || rel.ends_with("/tests.rs")
}
