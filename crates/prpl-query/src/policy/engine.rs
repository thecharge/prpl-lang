//! Deterministic Hypergraph Policy Engine orchestrator and overlay mutation helper.

use super::discovery::{discover_policy_packs, parse_policy_pack_file};
use super::evaluator::{MetricRatchetEvaluator, PolicyContext, PolicyEvalResult, PolicyEvaluator};
use super::evaluator_builtin::{ExternalPluginEvaluator, PatternEvaluator};
use super::evaluator_hql::HqlEvaluator;
use super::evaluator_prpl::PrplScriptEvaluator;
use super::schema::{
    EvaluatorKind, POLICY_SCHEMA_VERSION, PolicyDecision, PolicyDiscoveryConfig, PolicyMode,
    PolicyPack, PolicyPackHeader, PolicyRule, PolicyVerdict, compose_decision, merge_rule,
    policy_effect,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Effective merged policy rule with provenance and overlay audit trail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectivePolicy {
    /// Merged policy rule after applying all tiers.
    pub rule: PolicyRule,
    /// Pack ID that originally declared this rule.
    pub source_pack_id: String,
    /// Pack IDs of overlays that touched this rule.
    pub overridden_by: Vec<String>,
    /// Whether this rule is active (unlocked rules may be removed by overlays).
    pub active: bool,
}

/// Cryptographic digest receipt for one loaded policy pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPackDigest {
    /// Unique pack ID.
    pub pack_id: String,
    /// Pack semantic version.
    pub version: String,
    /// Source path on disk (or `<inline>`).
    pub source_path: String,
    /// Computed SHA-256 hex digest of the raw TOML pack contents.
    pub sha256: String,
    /// Number of rules declared in the pack.
    pub rule_count: usize,
}

/// Deterministic evaluation outcome for one policy rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRuleOutcome {
    /// Rule ID.
    pub id: String,
    /// Policy domain.
    pub domain: String,
    /// Originating pack ID.
    pub pack_id: String,
    /// Evaluator kind.
    pub evaluator: EvaluatorKind,
    /// Effective enforcement mode.
    pub mode: PolicyMode,
    /// Effective stoppable flag.
    pub stoppable: bool,
    /// Effective sticky lock flag.
    pub locked: bool,
    /// Mapped STRIDE threat IDs.
    pub threat_ids: Vec<String>,
    /// Matched language tags.
    pub languages: Vec<String>,
    /// Raw evaluator verdict.
    pub verdict: PolicyVerdict,
    /// Local lattice decision derived from `(mode, stoppable, verdict)`.
    pub decision: PolicyDecision,
    /// Concise evaluation summary.
    pub summary: String,
    /// Detailed findings, if any.
    pub findings: Vec<String>,
}

/// Deterministic JSON-serializable policy evaluation receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyReport {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Global lattice join decision (`Allow < Warn < Halt`).
    pub decision: PolicyDecision,
    /// `true` iff `decision != PolicyDecision::Halt`.
    pub passed: bool,
    /// Digests of all loaded policy packs in load order.
    pub packs: Vec<PolicyPackDigest>,
    /// Per-rule evaluation outcomes sorted deterministically by rule ID.
    pub rules: Vec<PolicyRuleOutcome>,
    /// STRIDE threat ID -> sorted list of covering policy IDs.
    pub stride_coverage: BTreeMap<String, Vec<String>>,
    /// Policy IDs whose local decision was `Halt`.
    pub halted_by: Vec<String>,
    /// Policy IDs whose local decision was `Warn`.
    pub warnings: Vec<String>,
}

/// Pluggable Hypergraph Policy Engine.
pub struct PolicyEngine {
    packs: Vec<PolicyPackDigest>,
    rules: BTreeMap<String, EffectivePolicy>,
    evaluators: BTreeMap<EvaluatorKind, Box<dyn PolicyEvaluator>>,
    baseline_file: Option<PathBuf>,
    strict_ratchet: bool,
}

impl Default for PolicyEngine {
    fn default() -> Self {
        Self::with_default_evaluators()
    }
}

impl PolicyEngine {
    /// Construct a new engine pre-registered with all 5 generic evaluators.
    #[must_use]
    pub fn with_default_evaluators() -> Self {
        let mut engine = Self {
            packs: Vec::new(),
            rules: BTreeMap::new(),
            evaluators: BTreeMap::new(),
            baseline_file: None,
            strict_ratchet: false,
        };
        engine.register_evaluator(Box::new(HqlEvaluator));
        engine.register_evaluator(Box::new(PrplScriptEvaluator));
        engine.register_evaluator(Box::new(MetricRatchetEvaluator));
        engine.register_evaluator(Box::new(PatternEvaluator));
        engine.register_evaluator(Box::new(ExternalPluginEvaluator));
        engine
    }

    /// Register or replace a pluggable evaluator for its `EvaluatorKind`.
    pub fn register_evaluator(&mut self, eval: Box<dyn PolicyEvaluator>) {
        self.evaluators.insert(eval.kind(), eval);
    }

    /// Load and merge all policy packs discovered across the 4 off-codebase tiers.
    pub fn load_from_discovery(cfg: &PolicyDiscoveryConfig) -> Result<Self, String> {
        let discovered = discover_policy_packs(cfg)?;
        let mut engine = Self::with_default_evaluators();
        engine.baseline_file = discovered.baseline_file;
        engine.strict_ratchet = discovered.strict_ratchet;
        for pack in discovered.base_packs {
            engine.apply_pack(pack, false)?;
        }
        for overlay in discovered.overlay_packs {
            engine.apply_pack(overlay, true)?;
        }
        Ok(engine)
    }

    /// Apply a parsed policy pack (`is_overlay = false` for base packs, `true` for overlays).
    pub fn apply_pack(&mut self, pack: PolicyPack, is_overlay: bool) -> Result<(), String> {
        let pack_dir = pack
            .source_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let digest = PolicyPackDigest {
            pack_id: pack.pack.pack_id.clone(),
            version: pack.pack.version.clone(),
            source_path: pack
                .source_path
                .as_ref()
                .map_or_else(|| "<inline>".to_owned(), |p| p.display().to_string()),
            sha256: pack.content_sha256.clone(),
            rule_count: pack.policy.len(),
        };
        self.packs.push(digest);

        for mut rule in pack.policy {
            if rule.pack_dir.is_none() {
                rule.pack_dir.clone_from(&pack_dir);
            }
            if let Some(existing) = self.rules.get_mut(&rule.id) {
                let merged = merge_rule(&existing.rule, &rule)?;
                let removed = is_overlay && merged.remove && !existing.rule.locked;
                existing.rule = merged;
                existing.overridden_by.push(pack.pack.pack_id.clone());
                if removed {
                    existing.active = false;
                }
            } else {
                let active = !(is_overlay && rule.remove);
                self.rules.insert(
                    rule.id.clone(),
                    EffectivePolicy {
                        rule,
                        source_pack_id: pack.pack.pack_id.clone(),
                        overridden_by: Vec::new(),
                        active,
                    },
                );
            }
        }
        Ok(())
    }

    /// Loaded policy pack digests.
    #[must_use]
    pub fn packs(&self) -> &[PolicyPackDigest] {
        &self.packs
    }

    /// All effective merged policies keyed deterministically by rule ID.
    #[must_use]
    pub fn rules(&self) -> &BTreeMap<String, EffectivePolicy> {
        &self.rules
    }

    /// Look up one effective policy by ID.
    #[must_use]
    pub fn explain(&self, rule_id: &str) -> Option<&EffectivePolicy> {
        self.rules.get(rule_id)
    }

    /// Baseline file resolved from `pkg.toml` `[policy]`, if configured.
    #[must_use]
    pub fn baseline_file(&self) -> Option<&Path> {
        self.baseline_file.as_deref()
    }

    /// Whether `pkg.toml` `[policy]` enabled strict zero-tolerance ratchets.
    #[must_use]
    pub const fn strict_ratchet(&self) -> bool {
        self.strict_ratchet
    }

    /// Evaluate a single rule by ID (used by `prpl graph policy test`).
    #[must_use]
    pub fn evaluate_rule_by_id(
        &self,
        rule_id: &str,
        ctx: &PolicyContext<'_>,
    ) -> Option<PolicyRuleOutcome> {
        let eff = self.rules.get(rule_id)?;
        let effective_ctx = self.effective_context(ctx);
        Some(self.evaluate_one(eff, &effective_ctx))
    }

    /// Evaluate all active matching policies deterministically and compose the global decision.
    #[must_use]
    pub fn evaluate(&self, ctx: &PolicyContext<'_>) -> PolicyReport {
        let effective_ctx = self.effective_context(ctx);
        let mut decision = PolicyDecision::Allow;
        let mut outcomes = Vec::new();
        let mut stride_sets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut halted_by = Vec::new();
        let mut warnings = Vec::new();

        for eff in self.rules.values() {
            if !eff.active
                || !eff.rule.matches_language(effective_ctx.language_filter)
                || !eff.rule.matches_stage(effective_ctx.stage_filter)
            {
                continue;
            }
            for tid in &eff.rule.threat_ids {
                stride_sets
                    .entry(tid.clone())
                    .or_default()
                    .insert(eff.rule.id.clone());
            }
            let outcome = self.evaluate_one(eff, &effective_ctx);
            decision = compose_decision(decision, outcome.decision);
            if outcome.decision == PolicyDecision::Halt {
                halted_by.push(outcome.id.clone());
            } else if outcome.decision == PolicyDecision::Warn {
                warnings.push(outcome.id.clone());
            }
            outcomes.push(outcome);
        }

        let stride_coverage = stride_sets
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().collect()))
            .collect();

        PolicyReport {
            schema_version: POLICY_SCHEMA_VERSION,
            decision,
            passed: decision != PolicyDecision::Halt,
            packs: self.packs.clone(),
            rules: outcomes,
            stride_coverage,
            halted_by,
            warnings,
        }
    }

    fn effective_context<'a>(&self, ctx: &PolicyContext<'a>) -> PolicyContext<'a> {
        PolicyContext {
            workspace_root: ctx.workspace_root,
            store: ctx.store,
            language_filter: ctx.language_filter,
            stage_filter: ctx.stage_filter,
            baseline_file: ctx
                .baseline_file
                .clone()
                .or_else(|| self.baseline_file.clone()),
            strict_ratchet: ctx.strict_ratchet || self.strict_ratchet,
            metrics_override: ctx.metrics_override.clone(),
            prpl_runner: ctx.prpl_runner,
            allow_external_plugins: ctx.allow_external_plugins,
        }
    }

    fn evaluate_one(&self, eff: &EffectivePolicy, ctx: &PolicyContext<'_>) -> PolicyRuleOutcome {
        let eval_res = if eff.rule.mode == PolicyMode::Off {
            PolicyEvalResult::pass("mode=off; skipped")
        } else if let Some(eval) = self.evaluators.get(&eff.rule.evaluator) {
            eval.evaluate(&eff.rule, ctx)
        } else {
            PolicyEvalResult::error(format!(
                "no evaluator registered for '{}'",
                eff.rule.evaluator.as_str()
            ))
        };
        let local = policy_effect(eff.rule.mode, eff.rule.stoppable, eval_res.verdict);
        PolicyRuleOutcome {
            id: eff.rule.id.clone(),
            domain: eff.rule.domain.clone(),
            pack_id: eff.source_pack_id.clone(),
            evaluator: eff.rule.evaluator,
            mode: eff.rule.mode,
            stoppable: eff.rule.stoppable,
            locked: eff.rule.locked,
            threat_ids: eff.rule.threat_ids.clone(),
            languages: eff.rule.languages.clone(),
            verdict: eval_res.verdict,
            decision: local,
            summary: eval_res.summary,
            findings: eval_res.findings,
        }
    }
}

/// Enable or disable an unlocked policy rule inside an external TOML overlay file.
///
/// Fails closed if `target_rule.locked` is `true` and `enable` is `false`.
pub fn update_overlay_rule_mode(
    overlay_path: &Path,
    target_rule: &PolicyRule,
    enable: bool,
) -> Result<(), String> {
    if target_rule.locked && !enable {
        let msg = format!(
            "refused to disable locked policy '{}' in overlay '{}'",
            target_rule.id,
            overlay_path.display()
        );
        return Err(msg);
    }
    let mut pack = if overlay_path.is_file() {
        parse_policy_pack_file(overlay_path)?
    } else {
        PolicyPack {
            pack: PolicyPackHeader {
                pack_id: "local.overlay".to_owned(),
                version: "0.1.0".to_owned(),
                schema_version: POLICY_SCHEMA_VERSION,
                languages: vec!["*".to_owned()],
                description: Some("Local off-codebase policy overlay.".to_owned()),
                sha256: None,
            },
            policy: Vec::new(),
            test: Vec::new(),
            source_path: Some(overlay_path.to_path_buf()),
            content_sha256: String::new(),
        }
    };
    let next_mode = if enable {
        if target_rule.mode == PolicyMode::Off {
            PolicyMode::Warn
        } else {
            target_rule.mode
        }
    } else {
        PolicyMode::Off
    };
    if let Some(existing) = pack.policy.iter_mut().find(|r| r.id == target_rule.id) {
        existing.mode = next_mode;
        existing.remove = false;
    } else {
        let mut entry = target_rule.clone();
        entry.mode = next_mode;
        entry.remove = false;
        pack.policy.push(entry);
    }
    pack.pack.sha256 = None;
    let rendered = match toml::to_string_pretty(&pack) {
        Ok(s) => s,
        Err(err) => {
            let msg = format!("failed to serialize overlay TOML: {err}");
            return Err(msg);
        }
    };
    if let Some(parent) = overlay_path.parent()
        && !parent.as_os_str().is_empty()
        && let Err(err) = fs::create_dir_all(parent)
    {
        let msg = format!(
            "failed to create overlay directory '{}': {err}",
            parent.display()
        );
        return Err(msg);
    }
    if let Err(err) = fs::write(overlay_path, rendered) {
        let msg = format!(
            "failed to write overlay '{}': {err}",
            overlay_path.display()
        );
        return Err(msg);
    }
    Ok(())
}
