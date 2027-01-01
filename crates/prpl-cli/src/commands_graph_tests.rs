use super::{cmd_graph, commands_graph_policy, graph_help_text};
use prpl_constants::graph::{EXIT_FAIL, EXIT_OK};
use prpl_query::SqliteHyperGraph;

#[test]
fn graph_help_flags_exit_zero() {
    for flag in ["--help", "-h", "help"] {
        assert_eq!(
            cmd_graph(&[flag.to_string()]),
            EXIT_OK,
            "expected EXIT_OK for `prpl graph {flag}`"
        );
    }
}

#[test]
fn graph_help_text_lists_core_subcommands() {
    let text = graph_help_text();
    for required in [
        "index",
        "status",
        "gates [--strict]",
        "policy [list|check|test|explain|enable|disable]",
        "affected",
        "test-crates",
        "mutate",
        "release-plan",
        "snapshot",
    ] {
        assert!(
            text.contains(required),
            "graph help text missing `{required}`:\n{text}"
        );
    }
}

#[test]
fn strict_gate_policy_unifies_all_stages_with_policy_check() {
    let dir = tempfile::tempdir().unwrap();
    let policies_dir = dir.path().join("policies");
    std::fs::create_dir_all(&policies_dir).unwrap();
    let pack = r#"
[pack]
pack_id = "test.r17.unified"
version = "1.0.0"
schema_version = 1
languages = ["rust", "*"]
description = "Synthetic R17 unified strict gate and policy check pack."

[[policy]]
id = "REL-HALT-001"
domain = "release"
threat_ids = ["R-17"]
languages = ["*"]
evaluator = "hql"
mode = "enforce"
stage = "release"
stoppable = true
locked = true
params = { sql = "SELECT 'release_halt_violation' AS detail", expect = "empty", finding_template = "{detail}" }
"#;
    std::fs::write(policies_dir.join("r17.toml"), pack).unwrap();
    let db_path = dir.path().join("hypergraph.sqlite");
    let store = SqliteHyperGraph::open(&db_path).unwrap();

    // Default stage (None == all) must catch release-stage halts, matching `graph policy check`.
    let mut all_violations = Vec::new();
    let all_receipt = commands_graph_policy::apply_policy_engine_gate(
        dir.path(),
        &store,
        None,
        &mut all_violations,
    )
    .expect("policy receipt expected");
    assert!(
        !all_receipt.passed,
        "default strict gate must halt on release rule"
    );
    assert_eq!(all_receipt.decision, "halt");
    assert_eq!(all_receipt.stage, "all");
    assert_eq!(all_receipt.halted_by, vec!["REL-HALT-001".to_owned()]);
    assert_eq!(all_violations.len(), 1);

    // Matching `prpl graph policy check` on the same directory must also exit EXIT_FAIL.
    let policy_exit = commands_graph_policy::cmd_graph_policy(
        dir.path(),
        &[
            "check".to_owned(),
            "--policy-dir".to_owned(),
            policies_dir.display().to_string(),
            "--db".to_owned(),
            db_path.display().to_string(),
        ],
    );
    assert_eq!(policy_exit, EXIT_FAIL);

    // Explicit `--stage commit` filters out release-only rules consistently in both commands.
    let mut commit_violations = Vec::new();
    let commit_receipt = commands_graph_policy::apply_policy_engine_gate(
        dir.path(),
        &store,
        Some("commit"),
        &mut commit_violations,
    )
    .expect("commit receipt expected");
    assert!(commit_receipt.passed);
    assert_eq!(commit_receipt.stage, "commit");
    assert!(commit_violations.is_empty());

    let commit_exit = commands_graph_policy::cmd_graph_policy(
        dir.path(),
        &[
            "check".to_owned(),
            "--policy-dir".to_owned(),
            policies_dir.display().to_string(),
            "--db".to_owned(),
            db_path.display().to_string(),
            "--stage".to_owned(),
            "commit".to_owned(),
        ],
    );
    assert_eq!(commit_exit, EXIT_OK);
}
