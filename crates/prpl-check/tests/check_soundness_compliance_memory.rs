//! Integration tests for Tasks 4.2–4.6:
//! type soundness, layouts, overloads, units, `cap` guard, taint, secrets,
//! weak crypto, compliance gates, `@gpu`/`@idempotent`, `ast --json`, wait fixpoint,
//! zero-storage `mem.limit` (`E046`), `Board`/`Ring` (`E047`/`E048`), and `W003`.

use prpl_check::{
    ClusterConfig, OverloadCandidate, SoundTy, UnitDim, WaitKind, ast_metadata_to_json,
    check_compliance_and_security, check_memory_boundaries, check_soundness_passes,
    compute_record_layouts, detect_recursive_types, generic_instantiation_error,
    is_type_compatible, parse_cluster_toml, resolve_overload, summarize_metrics,
};
use prpl_pkg::{ComplianceConfig, MemoryContract};
use prpl_syntax::parse;
use std::collections::BTreeMap;

#[test]
fn explicit_budgets_are_enforced_at_every_language_level() {
    let src = r#"@allow_mutation("test policy")
fn route(a: int, b: int): int {
    if a > 0 {
        if b > 0 { return a }
    }
    return b
}"#;
    let parsed = parse(src, "route.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let strict = ComplianceConfig {
        max_fn_lines: 3,
        max_complexity: 2,
        max_nesting: 1,
        max_params: 1,
        max_escape_hatches: 0,
        ..ComplianceConfig::default()
    };
    for level in 1..=3 {
        let check = |cfg: &ComplianceConfig| {
            prpl_check::check_compliance_and_security_at_level(
                &parsed.program,
                cfg,
                level,
                "route.prpl",
            )
            .1
        };
        let relaxed = check(&ComplianceConfig::default());
        assert!(relaxed.is_empty(), "{level}: {relaxed:?}");
        let diagnostics = check(&strict);
        for metric in ["parameters", "lines", "complexity", "nesting depth"] {
            assert!(
                diagnostics
                    .iter()
                    .any(|d| d.code == "E017" && d.message.contains(metric)),
                "{level}: {diagnostics:?}"
            );
        }
        assert!(diagnostics.iter().any(|d| d.code == "E019"));
    }
}

#[test]
fn source_policy_distinguishes_format_warnings_and_file_limit_errors() {
    use prpl_check::compliance::check_source_compliance;
    for level in 1..=3 {
        for (format, code) in [("warn", "W001"), ("error", "E017")] {
            let cfg = ComplianceConfig {
                format: format.into(),
                max_file_lines: 1,
                ..ComplianceConfig::default()
            };
            let check = |src| check_source_compliance(src, &cfg, level, "route.prpl");
            let errors = check("let a=1\nprint(a)\n");
            assert_eq!(errors.len(), 2);
            assert_eq!((errors[0].code.as_str(), errors[0].line), ("E017", 2));
            assert_eq!((errors[1].code.as_str(), errors[1].line), (code, 1));
            assert!(check("let a = 1\n").is_empty());
        }
    }
}

#[test]
fn canonical_record_layouts_recursive_boxing_variance_and_overloads() {
    let src = r"type StructA = { flag: bool, age: int, name: text }
@pack
type PackedA = { flag: bool, age: int, name: text }
enum Expr {
    Lit(int)
    Add(Expr, Expr)
}
";
    let prog = parse(src, "layout.prpl").program;
    let layouts = compute_record_layouts(&prog);
    // Structural record sorts by (align DESC, name ASC): age(8), name(8), flag(1).
    assert_eq!(layouts["StructA"].field_order, vec!["age", "name", "flag"]);
    assert!(!layouts["StructA"].is_nominal);
    // @pack preserves declared order: flag, age, name.
    assert_eq!(layouts["PackedA"].field_order, vec!["flag", "age", "name"]);
    assert!(layouts["PackedA"].is_nominal);

    let recs = detect_recursive_types(&prog);
    assert!(recs.contains("Expr"));
    assert!(!recs.contains("StructA"));

    // Opaque Data never coerces silently; immutable refinement is covariant; mut/MutContainer is invariant.
    assert!(!is_type_compatible(
        &SoundTy::Data,
        &SoundTy::Int(None, None),
        false
    ));
    assert!(is_type_compatible(&SoundTy::Data, &SoundTy::Data, false));
    let narrow = SoundTy::Int(Some(0), Some(10));
    let wide = SoundTy::Int(Some(0), Some(100));
    assert!(is_type_compatible(&narrow, &wide, false));
    assert!(!is_type_compatible(&narrow, &wide, true));
    assert!(!is_type_compatible(
        &SoundTy::MutContainer("Ring".to_owned(), Box::new(narrow)),
        &SoundTy::MutContainer("Ring".to_owned(), Box::new(wide)),
        false
    ));
}

#[test]
fn order_independent_overloads_and_generic_instantiation_traces() {
    let mut wide_rec = BTreeMap::new();
    wide_rec.insert("a".to_owned(), SoundTy::Int(None, None));
    wide_rec.insert("b".to_owned(), SoundTy::Text);
    let mut sub_a = BTreeMap::new();
    sub_a.insert("a".to_owned(), SoundTy::Int(None, None));
    let mut sub_b = BTreeMap::new();
    sub_b.insert("b".to_owned(), SoundTy::Text);
    let arg = SoundTy::Record {
        name: None,
        fields: wide_rec,
        nominal: false,
    };
    let cands = vec![
        OverloadCandidate {
            name: "show".to_owned(),
            first_param: SoundTy::Generic("T".to_owned()),
            ret: SoundTy::Void,
            line: 1,
        },
        OverloadCandidate {
            name: "show".to_owned(),
            first_param: SoundTy::Record {
                name: None,
                fields: sub_a.clone(),
                nominal: false,
            },
            ret: SoundTy::Int(None, None),
            line: 2,
        },
    ];
    let picked = resolve_overload(&cands, &arg, "ov.prpl", 10).unwrap();
    assert_eq!(picked.line, 2);

    // Equal-specificity structural tie -> E054 regardless of order.
    let tie = vec![
        OverloadCandidate {
            name: "show".to_owned(),
            first_param: SoundTy::Record {
                name: None,
                fields: sub_a,
                nominal: false,
            },
            ret: SoundTy::Void,
            line: 1,
        },
        OverloadCandidate {
            name: "show".to_owned(),
            first_param: SoundTy::Record {
                name: None,
                fields: sub_b,
                nominal: false,
            },
            ret: SoundTy::Void,
            line: 2,
        },
    ];
    assert_eq!(
        resolve_overload(&tie, &arg, "ov.prpl", 11)
            .unwrap_err()
            .code,
        "E054"
    );

    // Generic instantiation call-stack diagnostic.
    let gdiag = generic_instantiation_error(
        "E005",
        "sort.prpl",
        10,
        "cannot compare values",
        &[("sort<AstNode>".to_owned(), "parser.prpl".to_owned(), 42)],
        "Pass a comparator function.",
    );
    assert!(
        gdiag
            .why
            .contains("in sort<AstNode> called at parser.prpl:42")
    );
}

#[test]
fn soundness_checks_data_any_cap_units_optionals_results_and_exhaustiveness() {
    let src = r#"enum Color {
    Red
    Green
    Blue
}
fn bad_things(c: Color, opt: int?) {
    let raw = read("in.csv")
    let bad_sum = raw + 1
    let bad_opt = opt + 1
    let unchk: int = raw as int
    let x = any()
    let d: float<m> = 10.0<m>
    let t: float<s> = 2.0<s>
    let bad_u = d + t
    let mut outer = 0
    for i in 0..3 cap 2 {
        outer += i
    }
    if c is Color.Red {
        print("r")
    } else if c is Color.Green {
        print("g")
    }
}
test "any allowed here" {
    let x = any()
    print("{x}")
}
"#;
    let parsed = parse(src, "sound.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let diags = check_soundness_passes(&parsed.program, "sound.prpl");
    let codes: Vec<&str> = diags.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"E004"), "missing E004: {codes:?}");
    assert!(codes.contains(&"E005"), "missing E005: {codes:?}");
    assert!(codes.contains(&"E006"), "missing E006: {codes:?}");
    assert!(codes.contains(&"E008"), "missing E008: {codes:?}");
    assert!(codes.contains(&"E012"), "missing E012: {codes:?}");
    // Confirm any() inside test block was NOT flagged.
    assert!(
        !diags
            .iter()
            .any(|d| d.line >= 24 && d.message.contains("any()"))
    );
    assert_eq!(UnitDim::parse("m/s").unwrap().format_canonical(), "m/s");
}

#[test]
fn compliance_catches_taint_secrets_weak_crypto_metrics_gpu_idempotent_and_emits_ast_json() {
    let src = concat!(
        "@retry(3)\nfn flaky() {\n    print(\"try\")\n}\n@gpu\n",
        "fn bad_kernel(n: int): int {\n    print(\"no io\")\n    let xs = [1, 2]\n    return bad_kernel(n - 1)\n}\n",
        "@allow_mutation(\"\")\nfn sec_issues() {\n    let api_key = \"sk_",
        "live_1234567890abcdef\"\n    let h = md5(\"abc\")\n",
        "    let raw = http.get(\"https://example.org\") as text or \"\"\n",
        "    db.query(raw)\n    let clean = db.query_with(raw)\n    db.query(clean)\n}\n"
    );
    let parsed = parse(src, "sec.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let cfg = ComplianceConfig {
        max_escape_hatches: 0,
        ..ComplianceConfig::default()
    };
    let (meta, diags) = check_compliance_and_security(&parsed.program, &cfg, "sec.prpl");
    let codes: Vec<&str> = diags.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"E016"), "missing taint E016: {codes:?}");
    assert!(
        codes.contains(&"E018"),
        "missing empty reason E018: {codes:?}"
    );
    assert!(
        codes.contains(&"E019"),
        "missing hatch budget E019: {codes:?}"
    );
    assert!(
        codes.contains(&"E021"),
        "missing @idempotent E021: {codes:?}"
    );
    assert!(
        codes.contains(&"E022"),
        "missing @gpu purity E022: {codes:?}"
    );
    assert!(codes.contains(&"E035"), "missing secret E035: {codes:?}");
    assert!(
        codes.contains(&"E036"),
        "missing weak crypto E036: {codes:?}"
    );
    // Only the unsanitized db.query(raw) triggers E016, NOT db.query(clean).
    assert_eq!(diags.iter().filter(|d| d.code == "E016").count(), 1);

    let json = ast_metadata_to_json(&meta);
    assert!(json.contains("\"flaky\""));
    assert!(json.contains("\"allow_mutation\""));
    assert_eq!(summarize_metrics(&meta).len(), 3);
}

#[test]
fn memory_boundaries_check_wait_effects_zero_storage_ring_board_w003_and_pkg_contracts() {
    let src = r#"fn pure_add(a: int, b: int): int {
    return a + b
}
fn fetch(): int {
    sleep(1)
    return 1
}
fn caller(): int {
    return fetch()
}
fn recurse(n: int): int {
    if n <= 0 {
        return 0
    }
    return recurse(n - 1)
}
fn work() {
    let b = board.open("kv")
    let r: Ring<text> = queue.ring(8)
    let mut xs = [1]
    for i in 0..3 {
        xs = [i]
    }
    for i in 0..3 cap 2 {
        print("{i}")
    }
    mem.limit("64MB", () => {
        let _ = recurse(5)
    })
}
"#;
    let parsed = parse(src, "mem.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let cluster = parse_cluster_toml(
        "[memory]\nbackend = \"tree\"\nspill = \"none\"\nbudget = \"64MB\"\n",
        "cluster.toml",
    )
    .unwrap();
    let mut dep_contracts = BTreeMap::new();
    dep_contracts.insert(
        "sensor".to_owned(),
        MemoryContract {
            preferred: Some("fixed_slab".to_owned()),
            supported: vec!["fixed_slab".to_owned()],
            ..MemoryContract::default()
        },
    );

    let res = check_memory_boundaries(&parsed.program, &cluster, &dep_contracts, "mem.prpl");
    assert_eq!(res.wait_effects["pure_add"], WaitKind::Sync);
    assert_eq!(res.wait_effects["fetch"], WaitKind::MayWait);
    assert_eq!(res.wait_effects["caller"], WaitKind::MayWait);

    let codes: Vec<&str> = res.diags.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"E046"),
        "missing zero-storage E046: {codes:?}"
    );
    assert!(
        codes.contains(&"E047"),
        "missing Board/Ring type E047: {codes:?}"
    );
    assert!(
        codes.contains(&"E048"),
        "missing Ring fixed-size E048: {codes:?}"
    );
    assert!(
        codes.contains(&"E049"),
        "missing pkg memory contract E049: {codes:?}"
    );
    assert!(
        codes.contains(&"W003"),
        "missing loop container W003: {codes:?}"
    );

    // Confirm disk spill does NOT emit E046.
    let disk_res = check_memory_boundaries(
        &parsed.program,
        &ClusterConfig::default(),
        &BTreeMap::new(),
        "mem.prpl",
    );
    assert!(!disk_res.diags.iter().any(|d| d.code == "E046"));
}
