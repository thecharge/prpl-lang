//! Pluggable, language-agnostic, off-codebase Hypergraph Policy Engine.
//!
//! Implements the formally verified lattice, overlay non-weakening, monotonic
//! release ratchet, and STRIDE threat closure semantics specified in
//! `docs/research/policy-engine-architecture.md`,
//! `formal/smt/policy_engine_proofs.smt2`, and `formal/quint/policy_engine.qnt`.

pub mod discovery;
pub mod engine;
pub mod evaluator;
mod evaluator_builtin;
pub mod schema;

pub use discovery::{
    DiscoveredPacks, discover_policy_packs, parse_policy_pack_file, parse_policy_pack_str,
};
pub use engine::{
    EffectivePolicy, PolicyEngine, PolicyPackDigest, PolicyReport, PolicyRuleOutcome,
    update_overlay_rule_mode,
};
pub use evaluator::{
    GraphQueryEvaluator, MetricRatchetEvaluator, PolicyContext, PolicyEvalResult, PolicyEvaluator,
    ratchet_hi_verdict, ratchet_lo_verdict,
};
pub use evaluator_builtin::{ExternalPluginEvaluator, StaticInvariantEvaluator};
pub use schema::{
    EvaluatorKind, POLICY_SCHEMA_VERSION, PkgPolicySection, PolicyDecision, PolicyDiscoveryConfig,
    PolicyMode, PolicyPack, PolicyPackHeader, PolicyRule, PolicyVerdict, compose_decision,
    merge_locked, merge_mode, merge_rule, merge_stoppable, policy_effect,
};
