//! Typed schema and formally verified lattice / overlay merge operators
//! for the Hypergraph Policy Engine.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Current supported TOML policy pack schema version.
pub const POLICY_SCHEMA_VERSION: u32 = 1;

/// Enforcement mode lattice: `Off(0) < Audit(1) < Warn(2) < Enforce(3)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyMode {
    /// Policy is disabled and always yields `Allow`.
    Off = 0,
    /// Policy evaluates and logs verdict without warning or halting.
    Audit = 1,
    /// Policy emits `Warn` on `Warn`/`Fail`/`Error`.
    Warn = 2,
    /// Policy enforces `Halt` (if `stoppable`) or `Warn` on `Fail`/`Error`.
    Enforce = 3,
}

impl PolicyMode {
    /// Canonical lowercase representation matching TOML policy packs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Audit => "audit",
            Self::Warn => "warn",
            Self::Enforce => "enforce",
        }
    }
}

impl fmt::Display for PolicyMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Environment variable for Tier 1 root policy directory.
pub const ENV_ROOT_POLICY_DIR: &str = prpl_constants::env::ROOT_POLICY_DIR;
/// Environment variable for Tier 2 external policy directory.
pub const ENV_POLICY_DIR: &str = prpl_constants::env::POLICY_DIR;
/// Environment variable for Tier 4 experiment overlay path(s).
pub const ENV_POLICY_OVERLAY: &str = prpl_constants::env::POLICY_OVERLAY;

impl FromStr for PolicyMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(Self::Off),
            "audit" => Ok(Self::Audit),
            "warn" => Ok(Self::Warn),
            "enforce" => Ok(Self::Enforce),
            other => {
                let msg = format!("invalid policy mode '{other}'");
                Err(msg)
            }
        }
    }
}

/// Execution stage filter (`all`, `commit`, `release`).
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum PolicyStage {
    /// Runs in both commit-time gates and full release checks (default).
    #[default]
    All,
    /// Runs during commit-time checks and full checks.
    Commit,
    /// Runs during release checks and full `prpl graph policy check`.
    Release,
}

impl PolicyStage {
    /// Canonical lowercase representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Commit => "commit",
            Self::Release => "release",
        }
    }
}

impl FromStr for PolicyStage {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" => Ok(Self::All),
            "commit" => Ok(Self::Commit),
            "release" => Ok(Self::Release),
            other => {
                let msg = format!("invalid policy stage '{other}' (expected all, commit, release)");
                Err(msg)
            }
        }
    }
}

/// Evaluator verdict domain: `Pass(0)`, `Warn(1)`, `Fail(2)`, `Error(3)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyVerdict {
    /// Policy invariant satisfied.
    Pass = 0,
    /// Non-fatal advisory finding.
    Warn = 1,
    /// Policy invariant violated.
    Fail = 2,
    /// Evaluator crash, timeout, missing baseline, or invalid config (fail-closed).
    Error = 3,
}

impl PolicyVerdict {
    /// Canonical lowercase representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Warn => "warn",
            Self::Fail => "fail",
            Self::Error => "error",
        }
    }
}

/// Global decision join-semilattice: `Allow(0) < Warn(1) < Halt(2)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDecision {
    /// Execution or release may proceed.
    Allow = 0,
    /// Execution may proceed with warnings.
    Warn = 1,
    /// Fail-closed halt; blocks release and returns non-zero exit status.
    Halt = 2,
}

impl PolicyDecision {
    /// Canonical lowercase representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Warn => "warn",
            Self::Halt => "halt",
        }
    }
}

/// Supported generic pluggable policy evaluator kinds (zero hardcoded domain rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvaluatorKind {
    /// Arbitrary read-only SQL/CTE query (`SELECT`/`WITH`) over hypergraph views (`v_*`).
    Hql,
    /// Sandboxed `.prpl` policy script executed inside `prpl-vm`.
    Prpl,
    /// Exact integer basis-point monotonic baseline ratchet against live metrics.
    MetricRatchet,
    /// Generic pure-TOML file/code pattern scanner (`forbid`/`require`/`require_guard`).
    Pattern,
    /// External command plugin executed fail-closed with timeout.
    ExternalPlugin,
}

impl EvaluatorKind {
    /// Canonical snake-case representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hql => "hql",
            Self::Prpl => "prpl",
            Self::MetricRatchet => "metric_ratchet",
            Self::Pattern => "pattern",
            Self::ExternalPlugin => "external_plugin",
        }
    }
}

/// `[pack]` header in an external TOML policy pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPackHeader {
    /// Unique pack identifier (e.g. `prpl.security.stride`).
    pub pack_id: String,
    /// Semantic version of the policy pack.
    pub version: String,
    /// Schema version (must equal `1`).
    pub schema_version: u32,
    /// Target languages (`prpl`, `rust`, `c11`, `sv`, `python`, `*`).
    pub languages: Vec<String>,
    /// Optional human-readable summary.
    #[serde(default)]
    pub description: Option<String>,
    /// Optional pinned SHA-256 digest of the pack file.
    #[serde(default)]
    pub sha256: Option<String>,
}

/// One `[[policy]]` rule entry inside a TOML policy pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyRule {
    /// Globally unique policy rule identifier.
    pub id: String,
    /// Domain (`security`, `performance`, `quality`, `quantity`, `mutation`, `fuzz`, `optimization`, `formal`).
    pub domain: String,
    /// Optional mapped STRIDE threat IDs (`S-01`..`E-04`).
    #[serde(default)]
    pub threat_ids: Vec<String>,
    /// Target languages (`*` matches all).
    pub languages: Vec<String>,
    /// Evaluator kind that executes this rule.
    pub evaluator: EvaluatorKind,
    /// Enforcement mode (`off`, `audit`, `warn`, `enforce`).
    pub mode: PolicyMode,
    /// Whether failure/error under `Enforce` halts execution.
    pub stoppable: bool,
    /// Sticky lock bit preventing downstream overlays from weakening or removing this rule.
    pub locked: bool,
    /// Stage where this rule runs (`all`, `commit`, `release`).
    #[serde(default)]
    pub stage: PolicyStage,
    /// Optional baseline metric key for `metric_ratchet` rules.
    #[serde(default)]
    pub baseline_ref: Option<String>,
    /// Evaluator-specific parameters.
    #[serde(default)]
    pub params: BTreeMap<String, toml::Value>,
    /// Optional overlay removal flag (rejected fail-closed for locked rules).
    #[serde(default)]
    pub remove: bool,
    /// Directory containing the policy pack file (for resolving relative `.prpl` scripts).
    #[serde(skip)]
    pub pack_dir: Option<PathBuf>,
}

impl PolicyRule {
    /// Returns `true` when this rule applies to `lang` (or when `lang` is `None`).
    #[must_use]
    pub fn matches_language(&self, lang: Option<&str>) -> bool {
        let Some(target) = lang else {
            return true;
        };
        let target_norm = target.trim().to_ascii_lowercase();
        self.languages.iter().any(|l| {
            let norm = l.trim().to_ascii_lowercase();
            norm == "*" || norm == target_norm
        })
    }

    /// Returns `true` when this rule runs under `stage_filter`.
    #[must_use]
    pub const fn matches_stage(&self, stage_filter: Option<PolicyStage>) -> bool {
        match stage_filter {
            None | Some(PolicyStage::All) => true,
            Some(PolicyStage::Commit) => {
                matches!(self.stage, PolicyStage::All | PolicyStage::Commit)
            }
            Some(PolicyStage::Release) => {
                matches!(self.stage, PolicyStage::All | PolicyStage::Release)
            }
        }
    }
}

/// Self-test case declared inside a policy pack (`[[test]]`) for `prpl graph policy test`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyTestCase {
    /// Descriptive test name.
    pub name: String,
    /// Target rule ID inside the pack.
    pub policy_id: String,
    /// Optional SQL setup statements executed in an isolated in-memory hypergraph.
    #[serde(default)]
    pub fixture_sql: Option<String>,
    /// Optional live metric overrides for `metric_ratchet` tests.
    #[serde(default)]
    pub fixture_metrics: BTreeMap<String, u64>,
    /// Optional temp-workspace files (`rel_path -> content`) for `pattern`/`prpl`/`metric_ratchet` tests.
    #[serde(default)]
    pub fixture_files: BTreeMap<String, String>,
    /// Expected evaluator verdict (`pass`, `warn`, `fail`, `error`).
    pub expect_verdict: PolicyVerdict,
    /// Optional expected lattice decision (`allow`, `warn`, `halt`).
    #[serde(default)]
    pub expect_decision: Option<PolicyDecision>,
}

/// Parsed external TOML policy pack with computed content SHA-256 digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyPack {
    /// Pack metadata header.
    pub pack: PolicyPackHeader,
    /// Policy rules declared in this pack.
    #[serde(default)]
    pub policy: Vec<PolicyRule>,
    /// Optional embedded self-tests (`[[test]]`) for `prpl graph policy test`.
    #[serde(default)]
    pub test: Vec<PolicyTestCase>,
    /// Source file path when loaded from disk.
    #[serde(skip)]
    pub source_path: Option<PathBuf>,
    /// Computed SHA-256 hex digest of the raw TOML pack contents.
    #[serde(skip)]
    pub content_sha256: String,
}

/// Optional `[policy]` section in a project's `pkg.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PkgPolicySection {
    /// External or project-relative policy directory.
    #[serde(default)]
    pub dir: Option<String>,
    /// Ordered overlay file paths relative to `pkg.toml`.
    #[serde(default)]
    pub overlays: Vec<String>,
    /// When `true`, forces zero-tolerance monotonic ratchets (`tol_bps = 0`).
    #[serde(default)]
    pub strict_ratchet: Option<bool>,
    /// Baseline JSON file path relative to `pkg.toml`.
    #[serde(default)]
    pub baseline_file: Option<String>,
}

/// 4-tier off-codebase policy discovery configuration.
#[derive(Debug, Clone)]
pub struct PolicyDiscoveryConfig {
    /// Project root directory (used for `pkg.toml` and default `policies/`).
    pub project_root: PathBuf,
    /// Tier 1: `--root-policy-dir` / `PRPL_ROOT_POLICY_DIR`.
    pub root_policy_dir: Option<PathBuf>,
    /// Tier 2: `--policy-dir` / `PRPL_POLICY_DIR`.
    pub policy_dir: Option<PathBuf>,
    /// Tier 4: `--policy-overlay` / `PRPL_POLICY_OVERLAY`.
    pub overlays: Vec<PathBuf>,
}

impl PolicyDiscoveryConfig {
    /// Construct discovery config from `project_root` and standard environment variables.
    #[must_use]
    pub fn from_env(project_root: &Path) -> Self {
        let root_policy_dir = std::env::var(ENV_ROOT_POLICY_DIR)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        let policy_dir = std::env::var(ENV_POLICY_DIR)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from);
        let overlays = std::env::var(ENV_POLICY_OVERLAY)
            .ok()
            .map(|raw| {
                raw.split([':', ','])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            project_root: project_root.to_path_buf(),
            root_policy_dir,
            policy_dir,
            overlays,
        }
    }
}

/// Single-policy effect function matching `formal/smt/policy_engine_proofs.smt2` verbatim.
#[must_use]
pub const fn policy_effect(
    mode: PolicyMode,
    stoppable: bool,
    verdict: PolicyVerdict,
) -> PolicyDecision {
    let is_fail_or_err = matches!(verdict, PolicyVerdict::Fail | PolicyVerdict::Error);
    match mode {
        PolicyMode::Enforce if stoppable && is_fail_or_err => PolicyDecision::Halt,
        PolicyMode::Enforce if !stoppable && is_fail_or_err => PolicyDecision::Warn,
        PolicyMode::Warn
            if matches!(
                verdict,
                PolicyVerdict::Warn | PolicyVerdict::Fail | PolicyVerdict::Error
            ) =>
        {
            PolicyDecision::Warn
        }
        _ => PolicyDecision::Allow,
    }
}

/// Lattice join composition (`Allow < Warn < Halt`) matching Z3 Obligation 3 verbatim.
#[must_use]
pub fn compose_decision(d1: PolicyDecision, d2: PolicyDecision) -> PolicyDecision {
    d1.max(d2)
}

/// Overlay mode merge preserving locked root policies (Z3 Obligation 2).
#[must_use]
pub fn merge_mode(root_m: PolicyMode, ov_m: PolicyMode, root_locked: bool) -> PolicyMode {
    if root_locked { root_m.max(ov_m) } else { ov_m }
}

/// Overlay stoppable merge preserving locked root policies (Z3 Obligation 2).
#[must_use]
pub const fn merge_stoppable(root_s: bool, ov_s: bool, root_locked: bool) -> bool {
    if root_locked { root_s || ov_s } else { ov_s }
}

/// Sticky lock bit merge (Z3 Obligation 2).
#[must_use]
pub const fn merge_locked(root_l: bool, ov_l: bool) -> bool {
    root_l || ov_l
}

/// Merge an overlay rule into an existing rule while enforcing locked non-weakening.
pub fn merge_rule(root: &PolicyRule, overlay: &PolicyRule) -> Result<PolicyRule, String> {
    if root.locked && overlay.remove {
        let msg = format!("cannot remove locked policy '{}' via overlay", root.id);
        return Err(msg);
    }
    let eff_mode = merge_mode(root.mode, overlay.mode, root.locked);
    let eff_stoppable = merge_stoppable(root.stoppable, overlay.stoppable, root.locked);
    let eff_locked = merge_locked(root.locked, overlay.locked);
    let mut threat_ids: BTreeSet<String> = root.threat_ids.iter().cloned().collect();
    threat_ids.extend(overlay.threat_ids.iter().cloned());
    let mut params = root.params.clone();
    if !root.locked {
        for (k, v) in &overlay.params {
            params.insert(k.clone(), v.clone());
        }
    }
    Ok(PolicyRule {
        id: root.id.clone(),
        domain: if root.locked {
            root.domain.clone()
        } else {
            overlay.domain.clone()
        },
        threat_ids: threat_ids.into_iter().collect(),
        languages: if root.locked {
            root.languages.clone()
        } else {
            overlay.languages.clone()
        },
        evaluator: if root.locked {
            root.evaluator
        } else {
            overlay.evaluator
        },
        mode: eff_mode,
        stoppable: eff_stoppable,
        locked: eff_locked,
        stage: if root.locked {
            root.stage
        } else {
            overlay.stage
        },
        baseline_ref: if root.locked {
            root.baseline_ref.clone()
        } else {
            overlay
                .baseline_ref
                .clone()
                .or_else(|| root.baseline_ref.clone())
        },
        params,
        remove: !root.locked && overlay.remove,
        pack_dir: if root.locked {
            root.pack_dir.clone()
        } else {
            overlay.pack_dir.clone().or_else(|| root.pack_dir.clone())
        },
    })
}
