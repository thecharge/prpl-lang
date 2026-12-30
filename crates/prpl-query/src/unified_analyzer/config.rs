//! Typed TOML-configurable policy and threshold settings for the unified analyzer.
//!
//! All analysis thresholds, severity gates, and custom sink lists are defined as
//! named defaults here and can be overridden via `[analysis]` in `pkg.toml` or a
//! standalone TOML configuration string.

use super::{AnalysisDomain, Severity};
use prpl_constants::graph::{DEFAULT_CLONE_MIN_SIM, MAX_CYCLOMATIC_COMPLEXITY, MAX_FN_LINES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::io;
use std::path::Path;

/// Default cap on findings emitted per sub-detector to keep reports concise.
pub const DEFAULT_MAX_FINDINGS_PER_DETECTOR: usize = 25;
/// Default minimum cosine similarity for `HyperVec` Type-3 semantic clones.
pub const DEFAULT_MIN_CLONE_SIMILARITY: f32 = DEFAULT_CLONE_MIN_SIM;
/// Default minimum function line count before a vector enters clone detection.
pub const DEFAULT_MIN_CLONE_FN_LINES: u64 = 10;
/// Default maximum vectors compared per SQ8 LSH bucket (`B_max = 40`, <= 780 pairs/bucket).
pub const DEFAULT_MAX_BUCKET_COMPARE: usize = 40;
/// Default minimum callee out-degree before flagging a high-fan-out candidate.
pub const DEFAULT_HIGH_FAN_OUT_THRESHOLD: usize = 12;
/// Default minimum `idx:fn_alloc` sites before flagging a memory-heavy function.
pub const DEFAULT_HOTSPOT_ALLOC_THRESHOLD: usize = 6;
/// Default minimum `idx:fn_alloc` sites before escalating a memory hotspot to `High`.
pub const DEFAULT_HIGH_ALLOC_THRESHOLD: usize = 15;
/// Default minimum native C11 memory sink count per file before flagging a hotspot.
pub const DEFAULT_C11_MEMORY_SINK_THRESHOLD: usize = 15;
/// Default cyclomatic complexity ceiling for optimization candidates.
pub const DEFAULT_HOTSPOT_CC_THRESHOLD: u64 = MAX_CYCLOMATIC_COMPLEXITY as u64;
/// Default function line-count ceiling for optimization candidates.
pub const DEFAULT_HOTSPOT_LINES_THRESHOLD: u64 = MAX_FN_LINES as u64;
/// Default mutable-site count at which an untested file escalates to `Severity::High`.
pub const DEFAULT_HIGH_MUT_GAP_SITES: usize = 10;
/// Default minimum `OpenSpec` requirement traceability ratio (scaled by 10; 0 disables floor).
pub const DEFAULT_MIN_SPEC_COVERAGE_PCT_X10: u32 = 0;

/// Default C11 process/dynamic-loader sinks that escalate source-to-sink reachability to `High`.
pub const DEFAULT_CRITICAL_C11_SINKS: &[&str] = &["system", "popen", "dlopen"];
/// Default C11 memory allocation/copy sinks tracked by `MemoryLeakStrategy`.
pub const DEFAULT_C11_MEMORY_SINKS: &[&str] = &["malloc", "calloc", "realloc", "memcpy", "memmove"];
/// Default spec directories scanned for Markdown requirement traceability (`OpenSpec` or plain Markdown).
pub const DEFAULT_SPEC_DIRS: &[&str] = &["openspec/specs", "specs", "docs/requirements"];
/// Default repo-relative prefixes authorized to read environment variables directly.
pub const DEFAULT_ENV_READ_OWNER_PREFIXES: &[&str] = &[
    "crates/prpl-constants/",
    "crates/prpl-config/",
    "tests/",
    "scripts/",
    "tooling/",
];

/// Configurable thresholds, enabled domains/strategies, and severity policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisConfig {
    /// Maximum findings emitted per sub-detector.
    pub max_findings_per_detector: usize,
    /// Minimum cosine similarity in `[-1.0, 1.0]` for Type-3 semantic clone findings.
    pub min_clone_similarity: f32,
    /// Minimum function line count for clone detection.
    pub min_clone_fn_lines: u64,
    /// Maximum vectors compared per SQ8 bucket (capped at 40 per Proof 13).
    pub max_bucket_compare: usize,
    /// Minimum distinct callee out-degree for fan-out optimization candidates.
    pub high_fan_out_threshold: usize,
    /// Minimum `idx:fn_alloc` count for medium memory hotspot findings.
    pub hotspot_alloc_threshold: usize,
    /// Minimum `idx:fn_alloc` count for high memory hotspot findings.
    pub high_alloc_threshold: usize,
    /// Minimum C11 memory sinks per file for native memory hotspot findings.
    pub c11_memory_sink_threshold: usize,
    /// Cyclomatic complexity threshold for optimization candidates.
    pub hotspot_cc_threshold: u64,
    /// Function line-count threshold for optimization candidates.
    pub hotspot_lines_threshold: u64,
    /// Mutable site threshold for escalating untested files to `Severity::High`.
    pub high_mut_gap_sites: usize,
    /// Minimum `OpenSpec` traceability percentage scaled by 10 (e.g. `800` = `80.0%`).
    pub min_spec_coverage_pct_x10: u32,
    /// Minimum severity that causes strict gate failure (`Critical` or `High` by default).
    pub fail_on_severity: Severity,
    /// Optional domain allowlist (empty means all domains enabled).
    pub enabled_domains: BTreeSet<AnalysisDomain>,
    /// Optional strategy ID allowlist (empty means all registered strategies enabled).
    pub enabled_strategies: BTreeSet<String>,
    /// Optional strategy ID denylist.
    pub disabled_strategies: BTreeSet<String>,
    /// C11 sinks considered high-severity when reachable from env-read sources.
    pub critical_c11_sinks: Vec<String>,
    /// C11 memory allocation/copy sinks counted for memory hotspot analysis.
    pub c11_memory_sinks: Vec<String>,
    /// Authorized path prefixes excluded from unreviewed env-read source alerts.
    pub env_read_owner_prefixes: Vec<String>,
    /// Directories scanned for requirement Markdown specs (`<dir>/*/spec.md` or `<dir>/*.md`).
    pub spec_dirs: Vec<String>,
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            max_findings_per_detector: DEFAULT_MAX_FINDINGS_PER_DETECTOR,
            min_clone_similarity: DEFAULT_MIN_CLONE_SIMILARITY,
            min_clone_fn_lines: DEFAULT_MIN_CLONE_FN_LINES,
            max_bucket_compare: DEFAULT_MAX_BUCKET_COMPARE,
            high_fan_out_threshold: DEFAULT_HIGH_FAN_OUT_THRESHOLD,
            hotspot_alloc_threshold: DEFAULT_HOTSPOT_ALLOC_THRESHOLD,
            high_alloc_threshold: DEFAULT_HIGH_ALLOC_THRESHOLD,
            c11_memory_sink_threshold: DEFAULT_C11_MEMORY_SINK_THRESHOLD,
            hotspot_cc_threshold: DEFAULT_HOTSPOT_CC_THRESHOLD,
            hotspot_lines_threshold: DEFAULT_HOTSPOT_LINES_THRESHOLD,
            high_mut_gap_sites: DEFAULT_HIGH_MUT_GAP_SITES,
            min_spec_coverage_pct_x10: DEFAULT_MIN_SPEC_COVERAGE_PCT_X10,
            fail_on_severity: Severity::High,
            enabled_domains: BTreeSet::new(),
            enabled_strategies: BTreeSet::new(),
            disabled_strategies: BTreeSet::new(),
            critical_c11_sinks: DEFAULT_CRITICAL_C11_SINKS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            c11_memory_sinks: DEFAULT_C11_MEMORY_SINKS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            env_read_owner_prefixes: DEFAULT_ENV_READ_OWNER_PREFIXES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            spec_dirs: DEFAULT_SPEC_DIRS.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

#[derive(Deserialize)]
struct ManifestAnalysisWrapper {
    analysis: Option<AnalysisConfig>,
}

impl AnalysisConfig {
    /// Parse an [`AnalysisConfig`] from TOML (accepting either a top-level `[analysis]`
    /// section such as in `pkg.toml` or a standalone config document).
    pub fn from_toml_str(raw: &str) -> io::Result<Self> {
        let doc: toml::Value = raw.parse().map_err(|e: toml::de::Error| {
            io::Error::new(io::ErrorKind::InvalidData, e.to_string())
        })?;
        let mut cfg = if doc.get("analysis").is_some() {
            let wrapped: ManifestAnalysisWrapper = toml::from_str(raw)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
            wrapped.analysis.unwrap_or_default()
        } else {
            toml::from_str(raw)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?
        };
        cfg.sanitize();
        Ok(cfg)
    }

    /// Load optional `[analysis]` overrides from `root/pkg.toml`, falling back to defaults.
    pub fn load_from_workspace(root: &Path) -> io::Result<Self> {
        let manifest_path = root.join(prpl_constants::MANIFEST_FILE);
        let Ok(raw) = std::fs::read_to_string(&manifest_path) else {
            return Ok(Self::default());
        };
        let Ok(doc) = raw.parse::<toml::Value>() else {
            return Ok(Self::default());
        };
        if doc.get("analysis").is_none() {
            return Ok(Self::default());
        }
        Self::from_toml_str(&raw)
    }

    /// Return `true` when strategy `id` in `domain` is enabled by this configuration.
    #[must_use]
    pub fn allows_strategy(&self, id: &str, domain: AnalysisDomain) -> bool {
        if self.disabled_strategies.contains(id) {
            return false;
        }
        if !self.enabled_domains.is_empty() && !self.enabled_domains.contains(&domain) {
            return false;
        }
        if !self.enabled_strategies.is_empty() && !self.enabled_strategies.contains(id) {
            return false;
        }
        true
    }

    fn sanitize(&mut self) {
        if !self.min_clone_similarity.is_finite() {
            self.min_clone_similarity = DEFAULT_MIN_CLONE_SIMILARITY;
        }
        self.min_clone_similarity = self.min_clone_similarity.clamp(-1.0, 1.0);
        self.max_bucket_compare = self.max_bucket_compare.clamp(2, DEFAULT_MAX_BUCKET_COMPARE);
        self.high_mut_gap_sites = self.high_mut_gap_sites.max(1);
    }
}
