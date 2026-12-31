use super::*;
use crate::graph::HyperGraph;
use std::collections::BTreeMap;

fn sample_files() -> ((String, String), (String, String)) {
    let f1 = (
        "a.prpl".to_owned(),
        "export fn calc_tax(price: int, rate: int): int {\n    let base = price * rate\n    let scaled = base / 100\n    if scaled > 1000 {\n        return scaled - 50\n    }\n    return scaled\n}\n\nfn unused_helper(): int {\n    return 7\n}\n\nexport fn unused_api(): int {\n    return 9\n}\n".to_owned(),
    );
    let f2 = (
        "b.prpl".to_owned(),
        "use `used_dep`\n\nexport fn calc_fee(amount: int, pct: int): int {\n    let raw = amount * pct\n    let norm = raw / 100\n    if norm > 1000 {\n        return norm - 50\n    }\n    return norm\n}\n\nfn main() {\n    let x = calc_tax(100, 10)\n    print(x)\n}\n".to_owned(),
    );
    (f1, f2)
}

#[test]
fn duplication_deadcode_geiger() {
    let (f1, f2) = sample_files();
    let dup = analyze_duplication(&[f1.clone(), f2.clone()], 4);
    assert!(
        !dup.clones.is_empty(),
        "expected Type 2/3 clone between calc_tax and calc_fee"
    );
    assert!(dup.duplication_pct > 0.0);

    let dead = analyze_dead_code(
        &[f1.clone(), f2],
        &["used_dep".to_owned(), "stale_dep".to_owned()],
    );
    assert!(
        dead.dead_functions
            .iter()
            .any(|s| s.name == "unused_helper")
    );
    assert!(dead.unused_exports.iter().any(|s| s.name == "unused_api"));
    assert!(!dead.unused_exports.iter().any(|s| s.name == "calc_tax"));
    assert_eq!(dead.unused_dependencies, vec!["stale_dep".to_owned()]);

    let unsafe_src = "@allow_unsafe(\"FFI bridge\")\nextern fn c_fast_hash(x: int): int\n\n@allow_mutation(\"ring buffer\")\nfn step(mut n: int): int {\n    n += 1\n    return n\n}\n";
    let safety = analyze_safety_density(&[
        PackageSafetyInput {
            package: "root_app".to_owned(),
            is_transitive: false,
            files: vec![f1],
        },
        PackageSafetyInput {
            package: "crypto_dep".to_owned(),
            is_transitive: true,
            files: vec![("ffi.prpl".to_owned(), unsafe_src.to_owned())],
        },
    ]);
    assert_eq!(safety.packages[1].allow_unsafe, 1);
    assert_eq!(safety.packages[1].allow_mutation, 1);
    assert_eq!(safety.packages[1].ffi_externs, 1);
    assert_eq!(safety.total_hatches, 3);
    assert!(safety.overall_density_per_kloc > 0.0);

    let mut g = HyperGraph::new();
    record_quality_metrics(
        &mut g,
        &[QualityMetricRecord {
            file: "a.prpl".to_owned(),
            function: "calc_tax".to_owned(),
            cognitive: 2,
            cyclomatic: 2,
            max_nesting: 1,
            maintainability_index: 82.0,
            remediation_minutes: 0,
        }],
    );
    assert_eq!(g.edge_count(), 1);
}

#[test]
fn architecture_layer_rules() {
    let mut layers = BTreeMap::new();
    layers.insert("ui".to_owned(), vec!["ui/*".to_owned()]);
    layers.insert("domain".to_owned(), vec!["domain/*".to_owned()]);
    layers.insert("infra".to_owned(), vec!["infra/*".to_owned()]);

    let policy = ArchPolicy {
        deny_cycles: true,
        layers,
        rules: vec![
            ArchLayerRule {
                from: "domain".to_owned(),
                allow: vec![],
                deny: vec!["ui".to_owned(), "infra".to_owned()],
                reason: Some("Domain layer must stay pure and independent.".to_owned()),
            },
            ArchLayerRule {
                from: "ui".to_owned(),
                allow: vec!["domain".to_owned()],
                deny: vec![],
                reason: Some("UI may only depend on domain.".to_owned()),
            },
        ],
    };

    // Clean dependency graph: ui/app -> domain/model, infra/db -> domain/model
    let clean_edges = vec![
        ("ui/app".to_owned(), "domain/model".to_owned()),
        ("infra/db".to_owned(), "domain/model".to_owned()),
    ];
    let clean = check_architecture_rules(&clean_edges, &policy);
    assert!(clean.is_clean(), "expected clean graph: {clean:?}");

    // Forbidden cross-layer edge + cycle: domain/model -> infra/db -> domain/model
    let bad_edges = vec![
        ("ui/app".to_owned(), "infra/db".to_owned()),
        ("domain/model".to_owned(), "infra/db".to_owned()),
        ("infra/db".to_owned(), "domain/model".to_owned()),
    ];
    let bad = check_architecture_rules(&bad_edges, &policy);
    assert!(!bad.is_clean());
    assert_eq!(bad.violations.len(), 2);
    assert!(!bad.cycles.is_empty(), "expected cycle detection");
    let cyc = &bad.cycles[0];
    assert_eq!(
        cyc.first(),
        cyc.last(),
        "cycle must close on start node: {cyc:?}"
    );
}
