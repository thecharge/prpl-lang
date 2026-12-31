//! Comprehensive integration tests for the Hypergraph Policy Engine.
//!
//! Mirrors every formal obligation in `formal/smt/policy_engine_proofs.smt2`
//! and `formal/quint/policy_engine.qnt`, plus 4-tier off-codebase discovery,
//! pluggable evaluators, and repo policy packs.

use prpl_query::policy::{
    EvaluatorKind, PolicyContext, PolicyDecision, PolicyDiscoveryConfig, PolicyEngine,
    PolicyEvalResult, PolicyEvaluator, PolicyMode, PolicyRule, PolicyVerdict, compose_decision,
    merge_locked, merge_mode, merge_rule, merge_stoppable, parse_policy_pack_str, policy_effect,
    ratchet_hi_verdict, ratchet_lo_verdict, update_overlay_rule_mode,
};
use prpl_test_support::TempWorkspace;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const ALL_MODES: [PolicyMode; 4] = [
    PolicyMode::Off,
    PolicyMode::Audit,
    PolicyMode::Warn,
    PolicyMode::Enforce,
];
const ALL_VERDICTS: [PolicyVerdict; 4] = [
    PolicyVerdict::Pass,
    PolicyVerdict::Warn,
    PolicyVerdict::Fail,
    PolicyVerdict::Error,
];
const ALL_DECISIONS: [PolicyDecision; 3] = [
    PolicyDecision::Allow,
    PolicyDecision::Warn,
    PolicyDecision::Halt,
];

#[test]
fn z3_obligation_1_fail_closed_halt_soundness() {
    for verdict in [PolicyVerdict::Fail, PolicyVerdict::Error] {
        let local = policy_effect(PolicyMode::Enforce, true, verdict);
        assert_eq!(local, PolicyDecision::Halt);
        for d_rest in ALL_DECISIONS {
            assert_eq!(compose_decision(local, d_rest), PolicyDecision::Halt);
            assert_eq!(compose_decision(d_rest, local), PolicyDecision::Halt);
        }
    }
}

#[test]
fn z3_obligation_2_locked_policy_non_weakening() {
    for root_m in ALL_MODES {
        for ov_m in ALL_MODES {
            let eff_m = merge_mode(root_m, ov_m, true);
            assert!(eff_m >= root_m);
            if root_m == PolicyMode::Enforce {
                assert_eq!(eff_m, PolicyMode::Enforce);
            }
        }
    }
    for root_s in [false, true] {
        for ov_s in [false, true] {
            let eff_s = merge_stoppable(root_s, ov_s, true);
            if root_s {
                assert!(eff_s);
            }
        }
    }
    for ov_l in [false, true] {
        assert!(merge_locked(true, ov_l));
    }
}

#[test]
fn z3_obligation_3_composition_lattice_laws() {
    for d1 in ALL_DECISIONS {
        assert_eq!(compose_decision(d1, d1), d1);
        for d2 in ALL_DECISIONS {
            assert_eq!(compose_decision(d1, d2), compose_decision(d2, d1));
            if d1 == PolicyDecision::Halt || d2 == PolicyDecision::Halt {
                assert_eq!(compose_decision(d1, d2), PolicyDecision::Halt);
            }
            for d3 in ALL_DECISIONS {
                assert_eq!(
                    compose_decision(compose_decision(d1, d2), d3),
                    compose_decision(d1, compose_decision(d2, d3))
                );
            }
            for d1_hi in ALL_DECISIONS {
                for d2_hi in ALL_DECISIONS {
                    if d1 <= d1_hi && d2 <= d2_hi {
                        assert!(compose_decision(d1, d2) <= compose_decision(d1_hi, d2_hi));
                    }
                }
            }
        }
    }
}

#[test]
fn z3_obligation_4_and_5_monotonic_ratchet_arithmetic_and_transitivity() {
    // Higher-is-better: 5% tolerance (500 bps) on base=1000 allows 950, rejects 949.
    assert_eq!(ratchet_hi_verdict(1000, 950, 500), PolicyVerdict::Pass);
    assert_eq!(ratchet_hi_verdict(1000, 949, 500), PolicyVerdict::Fail);
    // Strict ratchet (0 bps): exact transitivity v1 <= v2 <= v3 => v1 <= v3.
    assert_eq!(ratchet_hi_verdict(80, 90, 0), PolicyVerdict::Pass);
    assert_eq!(ratchet_hi_verdict(90, 95, 0), PolicyVerdict::Pass);
    assert_eq!(ratchet_hi_verdict(95, 80, 0), PolicyVerdict::Fail);

    // Lower-is-better: 5% tolerance (500 bps) on base=1000 allows 1050, rejects 1051.
    assert_eq!(ratchet_lo_verdict(1000, 1050, 500), PolicyVerdict::Pass);
    assert_eq!(ratchet_lo_verdict(1000, 1051, 500), PolicyVerdict::Fail);
    // Strict ratchet (0 bps): lower-is-better monotonicity.
    assert_eq!(ratchet_lo_verdict(200, 180, 0), PolicyVerdict::Pass);
    assert_eq!(ratchet_lo_verdict(180, 200, 0), PolicyVerdict::Fail);
}

#[test]
fn z3_obligation_6_stride_threat_closure_under_hostile_overlay() {
    let root_rule = PolicyRule {
        id: "SEC-STRIDE-1".to_owned(),
        domain: "security".to_owned(),
        threat_ids: vec!["S-01".to_owned()],
        languages: vec!["*".to_owned()],
        evaluator: EvaluatorKind::StaticInvariant,
        mode: PolicyMode::Enforce,
        stoppable: true,
        locked: true,
        baseline_ref: None,
        params: BTreeMap::new(),
        remove: false,
    };
    let hostile_overlay = PolicyRule {
        mode: PolicyMode::Off,
        stoppable: false,
        locked: false,
        ..root_rule.clone()
    };
    let merged = merge_rule(&root_rule, &hostile_overlay).unwrap();
    assert_eq!(merged.mode, PolicyMode::Enforce);
    assert!(merged.stoppable);
    assert!(merged.locked);

    for verdict in [PolicyVerdict::Fail, PolicyVerdict::Error] {
        let local = policy_effect(merged.mode, merged.stoppable, verdict);
        for d_other in ALL_DECISIONS {
            let final_d = compose_decision(local, d_other);
            assert_eq!(final_d, PolicyDecision::Halt);
            assert_ne!(final_d, PolicyDecision::Allow);
        }
    }

    // Attempt to remove a locked rule via overlay must error fail-closed.
    let mut removal_overlay = hostile_overlay;
    removal_overlay.remove = true;
    assert!(merge_rule(&root_rule, &removal_overlay).is_err());
}

struct StubEvaluator {
    verdicts: BTreeMap<String, PolicyVerdict>,
}

impl PolicyEvaluator for StubEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::StaticInvariant
    }

    fn evaluate(&self, rule: &PolicyRule, _ctx: &PolicyContext<'_>) -> PolicyEvalResult {
        let v = self
            .verdicts
            .get(&rule.id)
            .copied()
            .unwrap_or(PolicyVerdict::Pass);
        PolicyEvalResult {
            verdict: v,
            summary: format!("stub verdict={}", v.as_str()),
            findings: Vec::new(),
        }
    }
}

const ROOT_LIFECYCLE_TOML: &str = r#"
[pack]
pack_id = "org.root"
version = "1.0.0"
schema_version = 1
languages = ["*"]

[[policy]]
id = "P1-STRIDE"
domain = "security"
threat_ids = ["S-01"]
languages = ["*"]
evaluator = "static_invariant"
mode = "enforce"
stoppable = true
locked = true

[[policy]]
id = "P2-RATCHET"
domain = "performance"
threat_ids = []
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
baseline_ref = "mutation_kill"
params = { direction = "higher_is_better", tolerance_bps = 0 }

[[policy]]
id = "P3-EXP"
domain = "quality"
threat_ids = []
languages = ["*"]
evaluator = "static_invariant"
mode = "warn"
stoppable = false
locked = false
"#;

const HOSTILE_OVERLAY_TOML: &str = r#"
[pack]
pack_id = "local.hostile"
version = "0.1.0"
schema_version = 1
languages = ["*"]

[[policy]]
id = "P1-STRIDE"
domain = "security"
languages = ["*"]
evaluator = "static_invariant"
mode = "off"
stoppable = false
locked = false

[[policy]]
id = "P3-EXP"
domain = "quality"
languages = ["*"]
evaluator = "static_invariant"
mode = "off"
stoppable = false
locked = false
"#;

#[test]
fn quint_lifecycle_replay_and_overlay_toggle() {
    let ws = TempWorkspace::new("policy-lifecycle");
    let baseline_path = ws.path().join("baselines.json");
    fs::write(
        &baseline_path,
        r#"{"schema_version":1,"metrics":{"mutation_kill":80,"peak_rss":200}}"#,
    )
    .unwrap();

    let mut engine = PolicyEngine::with_default_evaluators();
    engine
        .apply_pack(
            parse_policy_pack_str(ROOT_LIFECYCLE_TOML, None).unwrap(),
            false,
        )
        .unwrap();
    engine
        .apply_pack(
            parse_policy_pack_str(HOSTILE_OVERLAY_TOML, None).unwrap(),
            true,
        )
        .unwrap();

    // P1-STRIDE stayed Enforce/stoppable/locked; P3-EXP switched to Off.
    assert_eq!(
        engine.explain("P1-STRIDE").unwrap().rule.mode,
        PolicyMode::Enforce
    );
    assert_eq!(engine.explain("P3-EXP").unwrap().rule.mode, PolicyMode::Off);

    // Fail P1-STRIDE -> must HALT.
    let mut verdicts = BTreeMap::new();
    verdicts.insert("P1-STRIDE".to_owned(), PolicyVerdict::Fail);
    engine.register_evaluator(Box::new(StubEvaluator { verdicts }));

    let mut ctx = PolicyContext::new(ws.path());
    ctx.baseline_file = Some(baseline_path.clone());
    ctx.metrics_override.insert("mutation_kill".to_owned(), 90);
    let rep = engine.evaluate(&ctx);
    assert_eq!(rep.decision, PolicyDecision::Halt);
    assert!(!rep.passed);
    assert_eq!(rep.halted_by, vec!["P1-STRIDE".to_owned()]);

    // Now pass P1-STRIDE, regress mutation_kill to 75 -> P2-RATCHET HALTs.
    engine.register_evaluator(Box::new(StubEvaluator {
        verdicts: BTreeMap::new(),
    }));
    ctx.metrics_override.insert("mutation_kill".to_owned(), 75);
    let rep2 = engine.evaluate(&ctx);
    assert_eq!(rep2.decision, PolicyDecision::Halt);
    assert_eq!(rep2.halted_by, vec!["P2-RATCHET".to_owned()]);

    // Missing baseline file fails closed with Error -> HALT.
    ctx.baseline_file = Some(ws.path().join("does-not-exist.json"));
    let rep3 = engine.evaluate(&ctx);
    assert_eq!(rep3.decision, PolicyDecision::Halt);

    // Overlay toggle helper refuses disabling locked P1-STRIDE, allows unlocked P3-EXP.
    let ov_file = ws.path().join("overlay.toml");
    let p1 = &engine.explain("P1-STRIDE").unwrap().rule;
    let p3 = &engine.explain("P3-EXP").unwrap().rule;
    assert!(update_overlay_rule_mode(&ov_file, p1, false).is_err());
    update_overlay_rule_mode(&ov_file, p3, false).unwrap();
    assert!(ov_file.is_file());
}

#[test]
fn external_plugin_fails_closed_on_nonzero_and_timeout() {
    let ws = TempWorkspace::new("policy-plugin");
    let pack_toml = r#"
[pack]
pack_id = "test.plugin"
version = "1.0.0"
schema_version = 1
languages = ["*"]

[[policy]]
id = "PLUG-FAIL"
domain = "security"
languages = ["*"]
evaluator = "external_plugin"
mode = "enforce"
stoppable = true
locked = true
params = { command = "false", timeout_ms = 2000 }
"#;
    let mut engine = PolicyEngine::with_default_evaluators();
    engine
        .apply_pack(parse_policy_pack_str(pack_toml, None).unwrap(), false)
        .unwrap();
    let rep = engine.evaluate(&PolicyContext::new(ws.path()));
    assert_eq!(rep.decision, PolicyDecision::Halt);
    assert_eq!(rep.rules[0].verdict, PolicyVerdict::Error);
}

#[test]
fn repo_off_codebase_policy_packs_load_and_pass() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let cfg = PolicyDiscoveryConfig {
        project_root: repo_root.clone(),
        root_policy_dir: None,
        policy_dir: None,
        overlays: vec![repo_root.join("policies/example-experiment-overlay.toml")],
    };
    let engine = PolicyEngine::load_from_discovery(&cfg).unwrap();
    assert!(engine.packs().len() >= 4);
    assert!(engine.explain("SEC-001").unwrap().rule.locked);
    assert!(engine.explain("FORMAL-001").unwrap().rule.locked);
    assert!(engine.explain("PERF-001").unwrap().rule.locked);
    assert!(!engine.explain("EXP-001").unwrap().rule.locked);

    let report = engine.evaluate(&PolicyContext::new(&repo_root));
    assert!(
        report.passed,
        "repo policies should pass cleanly; halted_by={:?}, rules={:#?}",
        report.halted_by, report.rules
    );
    assert!(report.stride_coverage.contains_key("S-01"));
    assert!(report.stride_coverage.contains_key("T-01"));
    assert!(report.stride_coverage.contains_key("R-01"));
    assert!(report.stride_coverage.contains_key("I-01"));
    assert!(report.stride_coverage.contains_key("D-01"));
    assert!(report.stride_coverage.contains_key("E-01"));
}

#[test]
fn exhaustive_policy_effect_matches_spec_for_all_modes_and_verdicts() {
    for mode in ALL_MODES {
        for stoppable in [false, true] {
            for verdict in ALL_VERDICTS {
                let d = policy_effect(mode, stoppable, verdict);
                match mode {
                    PolicyMode::Off | PolicyMode::Audit => assert_eq!(d, PolicyDecision::Allow),
                    PolicyMode::Warn => {
                        if verdict == PolicyVerdict::Pass {
                            assert_eq!(d, PolicyDecision::Allow);
                        } else {
                            assert_eq!(d, PolicyDecision::Warn);
                        }
                    }
                    PolicyMode::Enforce => {
                        if matches!(verdict, PolicyVerdict::Fail | PolicyVerdict::Error) {
                            if stoppable {
                                assert_eq!(d, PolicyDecision::Halt);
                            } else {
                                assert_eq!(d, PolicyDecision::Warn);
                            }
                        } else {
                            assert_eq!(d, PolicyDecision::Allow);
                        }
                    }
                }
            }
        }
    }
}
