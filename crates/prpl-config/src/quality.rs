//! Built-in `[quality]` profile thresholds and `[quality.architecture]` layer rules
//! (Tasks 15.9–15.14).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Built-in quality gate profile (`[quality] profile = "..."`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QualityProfile {
    /// Balanced defaults for everyday application development.
    #[default]
    Standard,
    /// Tighter complexity, duplication, and lint enforcement.
    Strict,
    /// Organization-grade gates for multi-team production services.
    Enterprise,
    /// High-assurance limits for safety-critical and regulated code.
    Safety,
}

impl QualityProfile {
    /// Parse a profile name case-insensitively.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standard" => Some(Self::Standard),
            "strict" => Some(Self::Strict),
            "enterprise" => Some(Self::Enterprise),
            "safety" => Some(Self::Safety),
            _ => None,
        }
    }

    /// Canonical lowercase name of the profile.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Strict => "strict",
            Self::Enterprise => "enterprise",
            Self::Safety => "safety",
        }
    }
}

/// Optional `[quality]` manifest section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityConfig {
    /// Base quality profile (`"standard"`, `"strict"`, `"enterprise"`, `"safety"`).
    #[serde(default)]
    pub profile: QualityProfile,
    /// Maximum SonarQube-spec Cognitive Complexity per function.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cognitive_complexity: Option<usize>,
    /// Maximum Cyclomatic Complexity per function.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cyclomatic_complexity: Option<usize>,
    /// Maximum control-flow nesting depth per function.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_nesting: Option<usize>,
    /// Minimum Maintainability Index (`0..=100`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_maintainability_index: Option<u32>,
    /// Maximum workspace code duplication percentage (`0..=100`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duplication_pct: Option<u32>,
    /// Worst allowed SQALE rating (`"A"`, `"B"`, `"C"`, `"D"`, `"E"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_sqale_rating: Option<String>,
    /// Maximum escape-hatch density per 1,000 lines of code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_escape_hatch_density: Option<u32>,
    /// Maximum dead functions or unused exports allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_dead_exports: Option<usize>,
    /// Maximum unused dependencies allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_unused_deps: Option<usize>,
    /// Enable pedantic correctness/style/performance lints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pedantic_lints: Option<bool>,
    /// Declarative architectural layer & cycle rules (`[quality.architecture]`).
    #[serde(default)]
    pub architecture: ArchitectureConfig,
}

/// Concrete resolved `[quality]` thresholds for gate evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedQualityThresholds {
    /// Active profile name.
    pub profile: QualityProfile,
    /// Maximum SonarQube-spec Cognitive Complexity per function.
    pub max_cognitive_complexity: usize,
    /// Maximum Cyclomatic Complexity per function.
    pub max_cyclomatic_complexity: usize,
    /// Maximum nesting depth per function.
    pub max_nesting: usize,
    /// Minimum Maintainability Index (`0..=100`).
    pub min_maintainability_index: u32,
    /// Maximum code duplication percentage (`0..=100`).
    pub max_duplication_pct: u32,
    /// Worst allowed SQALE rating letter (`"A"`..`"E"`).
    pub max_sqale_rating: String,
    /// Maximum escape-hatch density per 1,000 `LoC`.
    pub max_escape_hatch_density: u32,
    /// Maximum allowed dead functions or unused exports.
    pub max_dead_exports: usize,
    /// Maximum allowed unused dependencies.
    pub max_unused_deps: usize,
    /// Whether pedantic lints are enabled.
    pub pedantic_lints: bool,
}

impl QualityConfig {
    /// Resolve concrete thresholds by layering explicit overrides onto `self.profile`.
    #[must_use]
    pub fn resolve(&self) -> ResolvedQualityThresholds {
        let base = profile_defaults(self.profile);
        ResolvedQualityThresholds {
            profile: self.profile,
            max_cognitive_complexity: self
                .max_cognitive_complexity
                .unwrap_or(base.max_cognitive_complexity),
            max_cyclomatic_complexity: self
                .max_cyclomatic_complexity
                .unwrap_or(base.max_cyclomatic_complexity),
            max_nesting: self.max_nesting.unwrap_or(base.max_nesting),
            min_maintainability_index: self
                .min_maintainability_index
                .unwrap_or(base.min_maintainability_index),
            max_duplication_pct: self.max_duplication_pct.unwrap_or(base.max_duplication_pct),
            max_sqale_rating: self
                .max_sqale_rating
                .clone()
                .unwrap_or(base.max_sqale_rating),
            max_escape_hatch_density: self
                .max_escape_hatch_density
                .unwrap_or(base.max_escape_hatch_density),
            max_dead_exports: self.max_dead_exports.unwrap_or(base.max_dead_exports),
            max_unused_deps: self.max_unused_deps.unwrap_or(base.max_unused_deps),
            pedantic_lints: self.pedantic_lints.unwrap_or(base.pedantic_lints),
        }
    }
}

fn profile_defaults(profile: QualityProfile) -> ResolvedQualityThresholds {
    match profile {
        QualityProfile::Standard => ResolvedQualityThresholds {
            profile,
            max_cognitive_complexity: 15,
            max_cyclomatic_complexity: 15,
            max_nesting: 4,
            min_maintainability_index: 50,
            max_duplication_pct: 10,
            max_sqale_rating: "B".to_owned(),
            max_escape_hatch_density: 10,
            max_dead_exports: 10,
            max_unused_deps: 5,
            pedantic_lints: false,
        },
        QualityProfile::Strict => ResolvedQualityThresholds {
            profile,
            max_cognitive_complexity: 12,
            max_cyclomatic_complexity: 12,
            max_nesting: 3,
            min_maintainability_index: 65,
            max_duplication_pct: 5,
            max_sqale_rating: "A".to_owned(),
            max_escape_hatch_density: 3,
            max_dead_exports: 0,
            max_unused_deps: 0,
            pedantic_lints: true,
        },
        QualityProfile::Enterprise => ResolvedQualityThresholds {
            profile,
            max_cognitive_complexity: 10,
            max_cyclomatic_complexity: 10,
            max_nesting: 3,
            min_maintainability_index: 70,
            max_duplication_pct: 3,
            max_sqale_rating: "A".to_owned(),
            max_escape_hatch_density: 2,
            max_dead_exports: 0,
            max_unused_deps: 0,
            pedantic_lints: true,
        },
        QualityProfile::Safety => ResolvedQualityThresholds {
            profile,
            max_cognitive_complexity: 8,
            max_cyclomatic_complexity: 8,
            max_nesting: 2,
            min_maintainability_index: 75,
            max_duplication_pct: 2,
            max_sqale_rating: "A".to_owned(),
            max_escape_hatch_density: 0,
            max_dead_exports: 0,
            max_unused_deps: 0,
            pedantic_lints: true,
        },
    }
}

/// Declarative `[quality.architecture]` layer rules and cycle enforcement (Task 15.11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchitectureConfig {
    /// Fail closed when any module/package dependency cycle exists (default: `true`).
    #[serde(default = "default_deny_cycles")]
    pub deny_cycles: bool,
    /// Named architectural layers mapped to module/package glob patterns.
    #[serde(default)]
    pub layers: BTreeMap<String, Vec<String>>,
    /// Declarative `allow` / `deny` rules evaluated over module/package edges.
    #[serde(default)]
    pub rules: Vec<ArchitectureRule>,
}

impl Default for ArchitectureConfig {
    fn default() -> Self {
        Self {
            deny_cycles: true,
            layers: BTreeMap::new(),
            rules: Vec::new(),
        }
    }
}

const fn default_deny_cycles() -> bool {
    true
}

/// One `[[quality.architecture.rules]]` dependency-cruiser-style rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchitectureRule {
    /// Source layer name (or module glob pattern).
    pub from: String,
    /// Explicitly allowed target layers/patterns (if non-empty, all others are denied).
    #[serde(default)]
    pub allow: Vec<String>,
    /// Explicitly forbidden target layers/patterns.
    #[serde(default)]
    pub deny: Vec<String>,
    /// Optional human-readable rationale included in violation diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
