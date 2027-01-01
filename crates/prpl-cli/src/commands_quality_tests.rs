use super::*;

const FIXTURE_VALID: &str = include_str!("../../../assets/prpl/mut_group_c/valid_fn.prpl");

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn empty_dup(pct: f64) -> DuplicationReport {
    DuplicationReport {
        duplication_pct: pct,
        ..DuplicationReport::default()
    }
}

fn empty_dead(exports: usize, deps: usize) -> DeadCodeReport {
    DeadCodeReport {
        unused_exports: (0..exports)
            .map(|i| prpl_query::quality_metrics::SymbolLocation {
                file: "a.prpl".into(),
                name: format!("exp_{i}"),
                line: i + 1,
            })
            .collect(),
        dead_functions: vec![],
        unused_dependencies: (0..deps).map(|i| format!("dep_{i}")).collect(),
    }
}

fn empty_safety(density: f64) -> SafetyDensityReport {
    SafetyDensityReport {
        overall_density_per_kloc: density,
        ..SafetyDensityReport::default()
    }
}

fn base_fn_metrics() -> FunctionQualityMetrics {
    let parsed = prpl_syntax::parse(FIXTURE_VALID, "a.prpl");
    analyze_program_quality(&parsed.program, "a.prpl")
        .functions
        .into_iter()
        .next()
        .expect("one fn")
}

#[test]
fn quality_parse_args_and_semver_baseline_errors() {
    assert!(parse_quality_args(&svec(&["--format"])).is_err());
    assert!(parse_quality_args(&svec(&["--profile"])).is_err());
    assert!(parse_quality_args(&svec(&["--profile", "bogus"])).is_err());
    assert!(parse_quality_args(&svec(&["--semver-baseline"])).is_err());
    assert!(parse_quality_args(&svec(&["--output"])).is_err());
    assert!(parse_quality_args(&svec(&["--unknown"])).is_err());

    let dir = tempfile::tempdir().expect("tempdir");
    let manifest = Manifest::default();
    let (loaded, _) = load_package(dir.path(), "demo", false);
    assert!(
        evaluate_semver_diff(Some(&dir.path().join("missing.json")), &loaded, &manifest).is_err()
    );
    let bad = dir.path().join("bad.json");
    fs::write(&bad, "{invalid").expect("write bad");
    assert!(evaluate_semver_diff(Some(&bad), &loaded, &manifest).is_err());
}

#[test]
fn quality_gate_findings_exact_and_exceeded_boundaries() {
    let t = ResolvedQualityThresholds {
        profile: QualityProfile::Standard,
        max_cognitive_complexity: 10,
        max_cyclomatic_complexity: 8,
        max_nesting: 4,
        min_maintainability_index: 60,
        max_sqale_rating: "B".into(),
        max_duplication_pct: 5,
        max_escape_hatch_density: 2,
        max_dead_exports: 1,
        max_unused_deps: 1,
        pedantic_lints: false,
    };

    let mut at_limit_fn = base_fn_metrics();
    at_limit_fn.cyclomatic = 8;
    at_limit_fn.cognitive = 10;
    at_limit_fn.max_nesting = 4;
    at_limit_fn.maintainability_index = 60.0;

    let sqale_ok = SqaleDebt {
        remediation_minutes: 0,
        debt_ratio_pct: 0.0,
        rating: "B".into(),
    };
    let arch = ArchitectureReport::default();
    let sc = SupplyChainGateSummary {
        passed: true,
        license_violations: vec![],
        freeze_violations: vec![],
        policy_violations: vec![],
    };

    // Exact boundary values must produce 0 findings (kills > -> >= and < -> <=).
    let at_findings = collect_gate_findings(
        &t,
        &[at_limit_fn.clone()],
        &sqale_ok,
        &empty_dup(5.0),
        &empty_dead(1, 1),
        &empty_safety(2.0),
        &arch,
        None,
        &sc,
        &[],
    );
    assert!(
        at_findings.is_empty(),
        "expected 0 findings at boundary: {at_findings:?}"
    );

    // Exceeding every threshold by 1 must emit all 9 rule IDs Q001..Q009.
    let mut over_fn = at_limit_fn;
    over_fn.cyclomatic = 9;
    over_fn.cognitive = 11;
    over_fn.max_nesting = 5;
    over_fn.maintainability_index = 59.9;

    let sqale_bad = SqaleDebt {
        remediation_minutes: 50,
        debt_ratio_pct: 50.0,
        rating: "C".into(),
    };
    let over_findings = collect_gate_findings(
        &t,
        &[over_fn],
        &sqale_bad,
        &empty_dup(5.1),
        &empty_dead(2, 2),
        &empty_safety(2.1),
        &arch,
        None,
        &sc,
        &[],
    );
    let ids: Vec<&str> = over_findings.iter().map(|f| f.rule_id.as_str()).collect();
    for expected in [
        "Q001", "Q002", "Q003", "Q004", "Q005", "Q006", "Q007", "Q008", "Q009",
    ] {
        assert!(ids.contains(&expected), "missing {expected} in {ids:?}");
    }
}
