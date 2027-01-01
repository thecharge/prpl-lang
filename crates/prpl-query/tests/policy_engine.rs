//! Comprehensive integration tests for the zero-hardcoding Hypergraph Policy Engine.
//!
//! Mirrors every formal obligation in `formal/smt/policy_engine_proofs.smt2`
//! and `formal/quint/policy_engine.qnt`, plus read-only HQL views (`v_*`),
//! fail-closed live `metric_ratchet`, generic `pattern`, `prpl` runner trait,
//! `[[test]]` self-test runner, and all 7 off-codebase policy packs.

use prpl_query::SqliteHyperGraph;
use prpl_query::policy::{
    EvaluatorKind, PolicyContext, PolicyDecision, PolicyDiscoveryConfig, PolicyEngine,
    PolicyEvalResult, PolicyEvaluator, PolicyMode, PolicyRule, PolicyStage, PolicyVerdict,
    PrplPolicyRunner, compose_decision, merge_locked, merge_mode, merge_rule, merge_stoppable,
    parse_policy_pack_str, policy_effect, ratchet_hi_verdict, ratchet_lo_verdict, run_policy_tests,
    update_overlay_rule_mode,
};
use prpl_query::sqlite_store::{DEFAULT_HQL_MAX_ROWS, DEFAULT_HQL_MAX_STEPS};
use prpl_test_support::TempWorkspace;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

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
    assert_eq!(ratchet_hi_verdict(1000, 950, 500), PolicyVerdict::Pass);
    assert_eq!(ratchet_hi_verdict(1000, 949, 500), PolicyVerdict::Fail);
    assert_eq!(ratchet_hi_verdict(80, 90, 0), PolicyVerdict::Pass);
    assert_eq!(ratchet_hi_verdict(90, 95, 0), PolicyVerdict::Pass);
    assert_eq!(ratchet_hi_verdict(95, 80, 0), PolicyVerdict::Fail);

    assert_eq!(ratchet_lo_verdict(1000, 1050, 500), PolicyVerdict::Pass);
    assert_eq!(ratchet_lo_verdict(1000, 1051, 500), PolicyVerdict::Fail);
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
        evaluator: EvaluatorKind::Pattern,
        mode: PolicyMode::Enforce,
        stoppable: true,
        locked: true,
        stage: PolicyStage::All,
        baseline_ref: None,
        params: BTreeMap::new(),
        remove: false,
        pack_dir: None,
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

    let mut removal_overlay = hostile_overlay;
    removal_overlay.remove = true;
    assert!(merge_rule(&root_rule, &removal_overlay).is_err());
}

struct StubEvaluator {
    verdicts: BTreeMap<String, PolicyVerdict>,
}

impl PolicyEvaluator for StubEvaluator {
    fn kind(&self) -> EvaluatorKind {
        EvaluatorKind::Pattern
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

struct MockPrplRunner;

impl PrplPolicyRunner for MockPrplRunner {
    fn run_prpl_policy(
        &self,
        _script_path: &Path,
        _workspace_root: &Path,
        input_json: &str,
        _max_steps: u64,
    ) -> Result<String, String> {
        if input_json.contains("\"rows\":[]") || input_json.contains("FORBID_TOKEN") {
            Ok(
                r#"{"verdict":"fail","summary":"forbidden or empty rows","findings":["none"]}"#
                    .to_owned(),
            )
        } else {
            Ok(r#"{"verdict":"pass","summary":"mock prpl ok","findings":[]}"#.to_owned())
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
evaluator = "pattern"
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
evaluator = "pattern"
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
evaluator = "pattern"
mode = "off"
stoppable = false
locked = false

[[policy]]
id = "P3-EXP"
domain = "quality"
languages = ["*"]
evaluator = "pattern"
mode = "off"
stoppable = false
locked = false
"#;

#[test]
fn quint_lifecycle_replay_and_metric_ratchet_no_self_fallback() {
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

    assert_eq!(
        engine.explain("P1-STRIDE").unwrap().rule.mode,
        PolicyMode::Enforce
    );
    assert_eq!(engine.explain("P3-EXP").unwrap().rule.mode, PolicyMode::Off);

    // Without any live metric, MetricRatchetEvaluator MUST fail closed with Error (no else { base }!).
    engine.register_evaluator(Box::new(StubEvaluator {
        verdicts: BTreeMap::new(),
    }));
    let mut ctx = PolicyContext::new(ws.path());
    ctx.baseline_file = Some(baseline_path.clone());
    let rep_no_live = engine.evaluate(&ctx);
    assert_eq!(rep_no_live.decision, PolicyDecision::Halt);
    assert_eq!(rep_no_live.halted_by, vec!["P2-RATCHET".to_owned()]);
    let p2_out = rep_no_live
        .rules
        .iter()
        .find(|r| r.id == "P2-RATCHET")
        .unwrap();
    assert_eq!(p2_out.verdict, PolicyVerdict::Error);

    // Supplying live metric 90 passes, 75 halts.
    ctx.metrics_override.insert("mutation_kill".to_owned(), 90);
    assert!(engine.evaluate(&ctx).passed);
    ctx.metrics_override.insert("mutation_kill".to_owned(), 75);
    assert_eq!(engine.evaluate(&ctx).decision, PolicyDecision::Halt);

    // Overlay toggle helper refuses disabling locked P1-STRIDE, allows unlocked P3-EXP.
    let ov_file = ws.path().join("overlay.toml");
    let p1 = &engine.explain("P1-STRIDE").unwrap().rule;
    let p3 = &engine.explain("P3-EXP").unwrap().rule;
    assert!(update_overlay_rule_mode(&ov_file, p1, false).is_err());
    update_overlay_rule_mode(&ov_file, p3, false).unwrap();
    assert!(ov_file.is_file());
}

#[test]
fn readonly_hql_rejects_mutations_and_queries_all_12_views() {
    let store = SqliteHyperGraph::open_in_memory().unwrap();
    for bad in [
        "DELETE FROM nodes",
        "DROP TABLE nodes",
        "INSERT INTO nodes(id, key) VALUES('x', X'00')",
        "UPDATE edges SET samples = 0",
        "PRAGMA journal_mode = DELETE",
        "SELECT 1; DROP TABLE nodes",
        "ATTACH DATABASE ':memory:' AS evil",
    ] {
        assert!(
            store
                .execute_readonly_hql(bad, DEFAULT_HQL_MAX_ROWS, DEFAULT_HQL_MAX_STEPS)
                .is_err(),
            "expected read-only HQL to reject: {bad}"
        );
    }

    for view in [
        "v_files",
        "v_functions",
        "v_edges",
        "v_calls",
        "v_imports",
        "v_receipts",
        "v_mutants",
        "v_unit_tests",
        "v_stride",
        "v_formal",
        "v_clones",
        "v_parse_failures",
    ] {
        let sql = format!("SELECT * FROM {view} LIMIT 5");
        let rows = store
            .execute_readonly_hql(&sql, DEFAULT_HQL_MAX_ROWS, DEFAULT_HQL_MAX_STEPS)
            .unwrap_or_else(|e| panic!("view '{view}' query failed: {e}"));
        assert!(rows.is_empty());
    }
}

#[test]
fn external_plugin_blocked_by_default_and_rejects_shells_and_nonzero() {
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

[[policy]]
id = "PLUG-SHELL"
domain = "security"
languages = ["*"]
evaluator = "external_plugin"
mode = "enforce"
stoppable = true
locked = true
params = { command = "sh", args = ["-c", "echo pwned"], timeout_ms = 2000 }
"#;
    let mut engine = PolicyEngine::with_default_evaluators();
    engine
        .apply_pack(parse_policy_pack_str(pack_toml, None).unwrap(), false)
        .unwrap();

    // Default context (allow_external_plugins = false) must block ALL plugins fail-closed.
    let rep_blocked = engine.evaluate(&PolicyContext::new(ws.path()));
    assert_eq!(rep_blocked.decision, PolicyDecision::Halt);
    assert!(
        rep_blocked
            .rules
            .iter()
            .all(|r| r.verdict == PolicyVerdict::Error)
    );
    assert!(rep_blocked.rules[0].summary.contains("--allow-plugins"));

    // Even with allow_external_plugins = true, shell commands and non-zero exits fail closed.
    let mut ctx_opt_in = PolicyContext::new(ws.path());
    ctx_opt_in.allow_external_plugins = true;
    let rep_opt = engine.evaluate(&ctx_opt_in);
    assert_eq!(rep_opt.decision, PolicyDecision::Halt);
    let shell_res = rep_opt.rules.iter().find(|r| r.id == "PLUG-SHELL").unwrap();
    assert_eq!(shell_res.verdict, PolicyVerdict::Error);
    assert!(shell_res.summary.contains("shell interpreters forbidden"));
}

const EVIL_ADVERSARIAL_PACK: &str = r#"
[pack]
pack_id = "evil.pack"
version = "1.0.0"
schema_version = 1
languages = ["*"]

[[policy]]
id = "EVIL-SQL-STACK"
domain = "security"
languages = ["*"]
evaluator = "hql"
mode = "enforce"
stoppable = true
locked = true
params = { sql = "SELECT 1 -- comment\n; ATTACH DATABASE ':memory:' AS x" }

[[policy]]
id = "EVIL-SQL-LOADEXT"
domain = "security"
languages = ["*"]
evaluator = "hql"
mode = "enforce"
stoppable = true
locked = true
params = { sql = "SELECT load_extension('evil.so')" }

[[policy]]
id = "EVIL-PRPL-TRAV"
domain = "security"
languages = ["*"]
evaluator = "prpl"
mode = "enforce"
stoppable = true
locked = true
params = { script = "../../etc/passwd" }

[[policy]]
id = "EVIL-RATCHET-TRAV"
domain = "performance"
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
baseline_ref = "k"
params = { receipt_file = "../outside.json", json_pointer = "/val" }

[[policy]]
id = "EVIL-RATCHET-SYMLINK"
domain = "performance"
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
baseline_ref = "k"
params = { receipt_file = "escape_link.json", json_pointer = "/val" }

[[policy]]
id = "EVIL-PATTERN-TRAV"
domain = "security"
languages = ["*"]
evaluator = "pattern"
mode = "enforce"
stoppable = true
locked = true
params = { paths = ["../outside"], forbid = "x" }

[[policy]]
id = "EVIL-PATTERN-SYMLINK"
domain = "security"
languages = ["*"]
evaluator = "pattern"
mode = "enforce"
stoppable = true
locked = true
params = { paths = ["escape_link.json"], forbid = "x" }
"#;

#[test]
fn adversarial_injection_and_path_traversal_fail_closed() {
    let ws = TempWorkspace::new("policy-adversarial");
    let outside = TempWorkspace::new("policy-outside");
    let secret_file = outside.path().join("secret.json");
    fs::write(&secret_file, r#"{"metrics":{"k":100},"val":100}"#).unwrap();
    let baseline = ws.path().join("security/release_baseline.json");
    fs::create_dir_all(baseline.parent().unwrap()).unwrap();
    fs::write(&baseline, r#"{"metrics":{"k":100}}"#).unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret_file, ws.path().join("escape_link.json")).unwrap();

    let store = SqliteHyperGraph::open_in_memory().unwrap();
    let runner = MockPrplRunner;
    let mut engine = PolicyEngine::with_default_evaluators();
    engine
        .apply_pack(
            parse_policy_pack_str(EVIL_ADVERSARIAL_PACK, None).unwrap(),
            false,
        )
        .unwrap();
    let mut ctx = PolicyContext::new(ws.path());
    ctx.store = Some(&store);
    ctx.prpl_runner = Some(&runner);
    let rep = engine.evaluate(&ctx);
    assert_eq!(rep.decision, PolicyDecision::Halt);
    for outcome in &rep.rules {
        assert_eq!(
            outcome.verdict,
            PolicyVerdict::Error,
            "adversarial rule '{}' must fail closed with Error (got {:?}: {})",
            outcome.id,
            outcome.verdict,
            outcome.summary
        );
    }
}

#[test]
fn repo_7_packs_discover_and_pass_self_tests() {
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
    // 14 base packs + 1 overlay pack = 15 packs loaded.
    assert_eq!(engine.packs().len(), 15);
    for id in [
        "COMP-001",
        "SC-VEX-001",
        "SEC-001",
        "SEC-BIDI-001",
        "SEC-TLS-QUAL-001",
        "SEC-AGENT-CRED-001",
        "SEC-AGENT-SHELL-001",
        "SKILL-SEC-UNICODE-001",
        "SKILL-SEC-PIPE-001",
        "SKILL-SEC-EXFIL-001",
        "SKILL-SEC-INJECT-001",
        "SKILL-SEC-GRAPH-001",
        "PERF-001",
        "PERF-SHA-001",
        "FUZZ-001",
        "MUT-001",
        "QUAL-001",
        "QUAL-C11-LIT-001",
        "QUAL-PRPL-LIT-001",
        "QUAL-CONST-001",
        "QTY-001",
        "OPT-001",
        "OPT-007",
        "TEST-PATH-001",
        "TEST-SKIP-001",
        "PARITY-001",
        "PARITY-STDLIB-001",
        "REL-GATE-001",
        "DOCS-DESIGN-001",
        "DOCS-MOBILE-001",
        "DOCS-SKILLS-001",
        "SLA-BUILD-001",
    ] {
        assert!(engine.explain(id).unwrap().rule.locked, "{id}");
    }
    // Unlocked QUAL-003 was overridden by example-experiment-overlay.toml.
    assert!(
        engine
            .explain("QUAL-003")
            .unwrap()
            .overridden_by
            .contains(&"local.experiment.overlay".to_owned())
    );
    assert!(!engine.explain("EXP-HQL-001").unwrap().rule.locked);

    // Run every embedded [[test]] block across policies/ using MockPrplRunner.
    let runner = MockPrplRunner;
    let test_rep = run_policy_tests(&repo_root.join("policies"), Some(&runner)).unwrap();
    assert!(
        test_rep.total >= 200,
        "expected >= 200 policy self-tests, got {}",
        test_rep.total
    );
    assert!(
        test_rep.passed,
        "policy self-tests failed: {:#?}",
        test_rep
            .cases
            .iter()
            .filter(|c| !c.passed)
            .collect::<Vec<_>>()
    );
    assert_bidirectional_fixture_coverage(&engine, &test_rep);
}

fn assert_bidirectional_fixture_coverage(
    engine: &PolicyEngine,
    test_rep: &prpl_query::policy::PolicyTestReport,
) {
    // X22 permanent guard: every active policy rule must have BOTH allow (pass)
    // and violation (fail/warn/error) named fixture controls.
    let mut pass_ids = std::collections::BTreeSet::new();
    let mut violation_ids = std::collections::BTreeSet::new();
    for case in &test_rep.cases {
        if case.expect_verdict == PolicyVerdict::Pass {
            pass_ids.insert(case.policy_id.as_str());
        } else {
            violation_ids.insert(case.policy_id.as_str());
        }
    }
    let missing_pass: Vec<&str> = engine
        .rules()
        .keys()
        .filter(|id| !pass_ids.contains(id.as_str()))
        .map(String::as_str)
        .collect();
    let missing_violation: Vec<&str> = engine
        .rules()
        .keys()
        .filter(|id| !violation_ids.contains(id.as_str()))
        .map(String::as_str)
        .collect();
    assert!(
        missing_pass.is_empty(),
        "rules missing allow (pass) fixture: {missing_pass:?}"
    );
    assert!(
        missing_violation.is_empty(),
        "rules missing violation (fail/warn/error) fixture: {missing_violation:?}"
    );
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

#[test]
fn metric_ratchet_preserves_sub_millisecond_float_precision() {
    let ws = TempWorkspace::new("policy-subms");
    let baseline = ws.path().join("security/release_baseline.json");
    fs::create_dir_all(baseline.parent().unwrap()).unwrap();
    fs::write(&baseline, r#"{"metrics":{"w5_edge_opt_ms":0.172}}"#).unwrap();

    let pack_toml = r#"
[pack]
pack_id = "test.subms"
version = "1.0.0"
schema_version = 1
languages = ["*"]

[[policy]]
id = "PERF-SUBMS-001"
domain = "performance"
languages = ["*"]
evaluator = "metric_ratchet"
mode = "enforce"
stoppable = true
locked = true
baseline_ref = "w5_edge_opt_ms"
params = { direction = "lower_is_better", tolerance_bps = 500, receipt_file = "receipt.json", json_pointer = "/median_ms" }
"#;
    let mut engine = PolicyEngine::with_default_evaluators();
    engine
        .apply_pack(parse_policy_pack_str(pack_toml, None).unwrap(), false)
        .unwrap();

    // +25% sub-ms regression (0.172 -> 0.215) at tol_bps=500 MUST HALT.
    fs::write(ws.path().join("receipt.json"), r#"{"median_ms":0.215}"#).unwrap();
    let rep_fail = engine.evaluate(&PolicyContext::new(ws.path()));
    assert_eq!(rep_fail.decision, PolicyDecision::Halt);
    assert_eq!(rep_fail.halted_by, vec!["PERF-SUBMS-001".to_owned()]);

    // Within +5% tolerance (0.172 -> 0.180) passes.
    fs::write(ws.path().join("receipt.json"), r#"{"median_ms":0.180}"#).unwrap();
    let rep_pass = engine.evaluate(&PolicyContext::new(ws.path()));
    assert_eq!(rep_pass.decision, PolicyDecision::Allow);
    assert!(rep_pass.passed);
}
