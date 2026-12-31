//! Pluggable, zero-hardcoding, off-codebase Hypergraph Policy Engine.
//!
//! Implements the formally verified lattice, overlay non-weakening, monotonic
//! release ratchet, and STRIDE threat closure semantics specified in
//! `docs/research/policy-engine-architecture.md`,
//! `formal/smt/policy_engine_proofs.smt2`, and `formal/quint/policy_engine.qnt`.
//!
//! Every domain rule lives outside the Rust codebase in external TOML packs
//! (`policies/*.toml`) and `.prpl` policy scripts (`policies/rules/*.prpl`).

pub mod discovery;
pub mod engine;
pub mod evaluator;
mod evaluator_builtin;
pub mod evaluator_hql;
pub mod evaluator_prpl;
pub mod schema;
pub mod test_runner;

pub use discovery::{
    DiscoveredPacks, discover_policy_packs, parse_policy_pack_file, parse_policy_pack_str,
};
pub use engine::{
    EffectivePolicy, PolicyEngine, PolicyPackDigest, PolicyReport, PolicyRuleOutcome,
    update_overlay_rule_mode,
};
pub use evaluator::{
    MetricRatchetEvaluator, PolicyContext, PolicyEvalResult, PolicyEvaluator, ratchet_hi_verdict,
    ratchet_lo_verdict,
};
pub use evaluator_builtin::{ExternalPluginEvaluator, PatternEvaluator};
pub use evaluator_hql::HqlEvaluator;
pub use evaluator_prpl::{
    DEFAULT_PRPL_POLICY_MAX_STEPS, PrplPolicyRunner, PrplScriptEvaluator, parse_prpl_verdict_json,
};
pub use schema::{
    EvaluatorKind, POLICY_SCHEMA_VERSION, PkgPolicySection, PolicyDecision, PolicyDiscoveryConfig,
    PolicyMode, PolicyPack, PolicyPackHeader, PolicyRule, PolicyStage, PolicyTestCase,
    PolicyVerdict, compose_decision, merge_locked, merge_mode, merge_rule, merge_stoppable,
    policy_effect,
};
pub use test_runner::{PolicyTestCaseResult, PolicyTestReport, run_policy_tests};
