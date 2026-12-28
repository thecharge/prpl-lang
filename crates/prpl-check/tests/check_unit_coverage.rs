//! Targeted unit tests lifting `prpl-check` coverage across `lib.rs`,
//! `compliance.rs`, `levels.rs`, `memory.rs`, and `soundness.rs`.

use prpl_check::{
    OverloadCandidate, SoundTy, UnitDim, check_compliance_and_security, check_level_gates,
    check_memory_boundaries, check_program, check_soundness_passes, is_type_compatible,
    parse_cluster_toml, resolve_overload,
};
use prpl_pkg::ComplianceConfig;
use prpl_syntax::parse;
use std::collections::BTreeMap;

#[test]
fn core_check_program_covers_returns_ifs_fields_loops_and_duplicate_fns() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/check_unit_coverage_core_check_program_covers_returns_ifs_fields_loo.prpl"
    ));
    let prog = parse(src, "core.prpl").program;
    let res = check_program(&prog, "core.prpl");
    let codes: Vec<&str> = res.diags.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"E054"),
        "expected duplicate fn E054: {codes:?}"
    );
    assert!(
        codes.contains(&"E007"),
        "expected missing return E007: {codes:?}"
    );
    assert!(
        codes.contains(&"E005"),
        "expected type mismatch E005: {codes:?}"
    );
    assert!(
        codes.contains(&"E002"),
        "expected unknown name/field E002: {codes:?}"
    );
}

#[test]
fn compliance_covers_metrics_taint_warn_secrets_branches_and_gpu_yield_cap() {
    let src = r"@ignore_metric(`legacy`)
fn ignored_deep(a: int): int {
    if a > 0 {
        if a > 1 {
            if a > 2 {
                return a
            }
        }
    }
    return 0
}
fn too_complex(a: int): int {
    if a > 0 {
        if a > 1 {
            if a > 2 {
                return a
            } else if a == 2 {
                return 2
            } else {
                return 1
            }
        }
    }
    for i in 0..3 {
        print(`{i}`)
    }
    return 0
}
@gpu
fn gpu_yield(xs: int[]): yield int {
    for x in xs cap 2 {
        if x > 0 {
            yield x
        } else if x < 0 {
            yield -x
        } else {
            yield 0
        }
    }
}
fn taint_branches(flag: bool) {
    let password = `super_secret_password_value`
    let mut q = `clean`
    let ext = env(`USER_INPUT`)
    if flag {
        q = `SELECT {ext}`
    } else if !flag {
        q = ext
    } else {
        q = `safe`
    }
    db.query(q)
    for i in 0..1 {
        let s = read_line()
        os.exec(s)
    }
}
";
    let prog = parse(src, "cmp.prpl").program;
    let strict_cfg = ComplianceConfig {
        max_fn_lines: 5,
        max_complexity: 2,
        max_nesting: 2,
        taint: "warn".to_owned(),
        ..ComplianceConfig::default()
    };
    let (_, diags) = check_compliance_and_security(&prog, &strict_cfg, "cmp.prpl");
    let codes: Vec<&str> = diags.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"E017"), "expected metric E017: {codes:?}");
    assert!(codes.contains(&"E022"), "expected gpu E022: {codes:?}");
    assert!(codes.contains(&"E035"), "expected secret E035: {codes:?}");
    assert!(
        codes.contains(&"W001"),
        "expected taint warning W001: {codes:?}"
    );
}

#[test]
fn levels_memory_and_soundness_cover_remaining_expression_and_stmt_branches() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/check_unit_coverage_levels_memory_and_soundness_cover_remaining_expr.prpl"
    ));
    let prog = parse(src, "lvl.prpl").program;
    let l1_errs = check_level_gates(&prog, 1, "lvl.prpl");
    assert!(l1_errs.iter().filter(|d| d.code == "E030").count() >= 3);
    assert!(check_level_gates(&prog, 2, "lvl.prpl").is_empty());

    // Soundness: mut arg in cap (E004), call type mismatch (E005), unit mul/div/cmp,
    // array broadcast mismatch (E005), let mismatch (E005), if-is narrowing.
    let s_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/check_unit_coverage_levels_memory_and_soundness_cover_remaining_expr_2.prpl"
    ));
    let s_prog = parse(s_src, "s2.prpl").program;
    let s_diags = check_soundness_passes(&s_prog, "s2.prpl");
    let codes: Vec<&str> = s_diags.iter().map(|d| d.code.as_str()).collect();
    assert!(
        codes.contains(&"E004"),
        "missing cap mut arg E004: {codes:?}"
    );
    assert!(
        s_diags.iter().filter(|d| d.code == "E005").count() >= 3,
        "expected >=3 E005: {codes:?}"
    );

    // Overload no-match returns E005; nominal record mismatch rejected.
    let cands = vec![OverloadCandidate {
        name: "f".to_owned(),
        first_param: SoundTy::Int(None, None),
        ret: SoundTy::Void,
        line: 1,
    }];
    assert_eq!(
        resolve_overload(&cands, &SoundTy::Text, "o.prpl", 1)
            .unwrap_err()
            .code,
        "E005"
    );
    let nom_a = SoundTy::Record {
        name: Some("A".to_owned()),
        fields: BTreeMap::new(),
        nominal: true,
    };
    let nom_b = SoundTy::Record {
        name: Some("B".to_owned()),
        fields: BTreeMap::new(),
        nominal: true,
    };
    assert!(!is_type_compatible(&nom_a, &nom_b, false));
    assert_eq!(UnitDim::parse("m*s").unwrap().format_canonical(), "m*s");
}

#[test]
fn memory_yield_outside_limit_triggers_e046() {
    let m_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/check_unit_coverage_memory_yield_outside_limit_triggers_e046.prpl"
    ));
    let m_prog = parse(m_src, "z.prpl").program;
    let zs = parse_cluster_toml("[memory]\nspill = \"none\"\n", "cluster.toml").unwrap();
    let mres = check_memory_boundaries(&m_prog, &zs, &BTreeMap::new(), "z.prpl");
    assert!(mres.diags.iter().any(|d| d.code == "E046"));
}

#[test]
fn synthesized_http_app_dispatch_is_exempt_from_e017() {
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/check_unit_coverage_synthesized_http_app_dispatch_is_exempt_from_e01.prpl"
    ));
    let prog = parse(src, "dispatch.prpl").program;
    let strict_cfg = ComplianceConfig {
        max_fn_lines: 3,
        max_complexity: 2,
        ..ComplianceConfig::default()
    };
    let (_, diags) = check_compliance_and_security(&prog, &strict_cfg, "dispatch.prpl");
    assert!(
        diags.iter().all(|d| d.code != "E017"),
        "compiler-synthesized dispatch should not trigger E017: {diags:?}"
    );
}
