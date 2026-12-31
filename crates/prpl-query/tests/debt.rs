//! Integration tests for hypergraph technical debt advisor (`Task 4.9`).

use prpl_query::debt::{DebtAction, DebtMode, DebtThresholds, ModuleGraph, analyze_module_graph};
use std::collections::{BTreeMap, BTreeSet};

fn build_mixed_debt_graph() -> ModuleGraph {
    let mut mg = ModuleGraph::default();

    // Module "mod:monolith": two tightly connected 3-node cliques with 0 internal cross-edges
    // and two distinct domains ("auth" vs "billing") -> clear SPLIT candidate!
    let mono_nodes: BTreeSet<String> = [
        "auth_login",
        "auth_token",
        "auth_verify",
        "billing_charge",
        "billing_invoice",
        "billing_refund",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    mg.module_nodes
        .insert("mod:monolith".to_string(), mono_nodes);
    for (n, d) in [
        ("auth_login", "auth"),
        ("auth_token", "auth"),
        ("auth_verify", "auth"),
        ("billing_charge", "billing"),
        ("billing_invoice", "billing"),
        ("billing_refund", "billing"),
    ] {
        mg.node_domains.insert(n.to_string(), d.to_string());
    }
    for (u, v) in [
        ("auth_login", "auth_token"),
        ("auth_token", "auth_verify"),
        ("auth_login", "auth_verify"),
        ("billing_charge", "billing_invoice"),
        ("billing_invoice", "billing_refund"),
        ("billing_charge", "billing_refund"),
    ] {
        mg.node_edges.push((u.to_string(), v.to_string()));
    }

    // Two tiny sibling modules "mod:tiny_a" and "mod:tiny_b" with heavy cross-boundary edges
    // and zero internal edges -> clear JOIN candidate!
    mg.module_nodes.insert(
        "mod:tiny_a".to_string(),
        ["a1", "a2"].into_iter().map(String::from).collect(),
    );
    mg.module_nodes.insert(
        "mod:tiny_b".to_string(),
        ["b1", "b2"].into_iter().map(String::from).collect(),
    );
    for (u, v) in [("a1", "b1"), ("a1", "b2"), ("a2", "b1"), ("a2", "b2")] {
        mg.node_edges.push((u.to_string(), v.to_string()));
    }

    // Dependency chain for closure bloat
    mg.module_deps = BTreeMap::from([
        (
            "mod:monolith".to_string(),
            BTreeSet::from(["mod:mid".to_string()]),
        ),
        (
            "mod:mid".to_string(),
            BTreeSet::from(["mod:leaf1".to_string(), "mod:leaf2".to_string()]),
        ),
    ]);
    mg
}

#[test]
fn debt_advisor_enforces_split_join_mutual_exclusion_and_toml_config() {
    let toml_cfg = "
[graph.debt]
min_modularity_gain = 0.05
max_split_conductance = 0.35
min_closure_bloat = 1.5
min_domain_mixing = 0.40
max_join_cut_ratio = 0.15
min_join_conductance = 0.60
min_module_nodes = 4
max_recommendations = 16
";
    let cfg = DebtThresholds::from_manifest_toml(toml_cfg).unwrap();
    assert_eq!(cfg.max_recommendations, 16);

    let mg = build_mixed_debt_graph();
    let report = analyze_module_graph(&mg, &cfg, DebtMode::All);

    assert!(report.split_count >= 1, "expected SPLIT recommendation");
    assert!(report.join_count >= 1, "expected JOIN recommendation");

    let split_mods: BTreeSet<&str> = report
        .recommendations
        .iter()
        .filter(|r| r.action == DebtAction::Split)
        .flat_map(|r| r.modules.iter().map(String::as_str))
        .collect();
    let join_mods: BTreeSet<&str> = report
        .recommendations
        .iter()
        .filter(|r| r.action == DebtAction::Join)
        .flat_map(|r| r.modules.iter().map(String::as_str))
        .collect();

    assert!(
        split_mods.is_disjoint(&join_mods),
        "SPLIT and JOIN modules must be strictly mutually exclusive: split={split_mods:?}, join={join_mods:?}"
    );
    assert!(split_mods.contains("mod:monolith"));
    assert!(join_mods.contains("mod:tiny_a"));
    assert!(join_mods.contains("mod:tiny_b"));

    // Verify mode filters
    let split_only = analyze_module_graph(&mg, &cfg, DebtMode::Split);
    assert_eq!(split_only.join_count, 0);
    assert!(split_only.split_count >= 1);

    let join_only = analyze_module_graph(&mg, &cfg, DebtMode::Join);
    assert_eq!(join_only.split_count, 0);
    assert!(join_only.join_count >= 1);
}
