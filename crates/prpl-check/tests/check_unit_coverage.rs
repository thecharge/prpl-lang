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
    let src = r#"export type Point = { x: int = 0, label: text = "origin" }
export fn dup(a: int): int { return a }
fn dup(a: int): int { return a }
fn missing_ret(x: int): int {
    if x > 0 {
        return x
    }
}
fn bad_ret(): int {
    return "wrong"
}
fn branch_ok(x: int): int {
    if x > 0 {
        return x
    } else {
        return -x
    }
}
fn flow_and_errors(p: Point) {
    if 123 {
        print("bad cond")
    } else if !false {
        let _ = p.missing_field
    } else {
        let _ = ghost_var
    }
    let mut i = 0
    for i < 2 {
        i += 1
        skip
    }
    for {
        stop
    }
    defer print("cleanup")
    let v = (read("a") as int) or 0
    print("{v}")
    exit "done"
}
test "smoke" {
    let n = div(10, 2)
    let f = float(n)
    assert(len("hi") == 2, "ok")
    print("{f}")
}
"#;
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
    let src = r#"@ignore_metric("legacy")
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
        print("{i}")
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
    let password = "super_secret_password_value"
    let mut q = "clean"
    let ext = env("USER_INPUT")
    if flag {
        q = "SELECT {ext}"
    } else if !flag {
        q = ext
    } else {
        q = "safe"
    }
    db.query(q)
    for i in 0..1 {
        let s = read_line()
        os.exec(s)
    }
}
"#;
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
    let src = r#"type Box<T> = { val: T }
@idempotent
@span("work")
export fn l2_forms(xs: int[]) {
    let f = (x: int) => {
        if x > 0 {
            print("{x}")
        } else if x == 0 {
            print("zero")
        } else {
            print("neg")
        }
    }
    let y = xs |> len()
    for y < 0 {
        f(y)
    }
}
"#;
    let prog = parse(src, "lvl.prpl").program;
    let l1_errs = check_level_gates(&prog, 1, "lvl.prpl");
    assert!(l1_errs.iter().filter(|d| d.code == "E030").count() >= 3);
    assert!(check_level_gates(&prog, 2, "lvl.prpl").is_empty());

    // Soundness: mut arg in cap (E004), call type mismatch (E005), unit mul/div/cmp,
    // array broadcast mismatch (E005), let mismatch (E005), if-is narrowing.
    let s_src = r#"fn bump(mut x: int) {
    x += 1
}
fn unit_and_shape(a: float[2, 3], b: float[4, 5], x: int) {
    let d: float<m> = 10.0<m>
    let t: float<s> = 2.0<s>
    let vel: float<m/s> = d / t
    let area: float<m*s> = d * t
    let same = d == d
    let bad_arr = a + b
    let bad_let: int = "str"
    let mut n = 1
    bump("not_int")
    for i in 0..2 cap 2 {
        bump(n)
    }
    if x is int {
        print("{vel} {area} {same} {bad_arr} {bad_let}")
    }
}
"#;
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
    let m_src = r"fn gen(): yield int {
    yield 1
}
let top = gen()
";
    let m_prog = parse(m_src, "z.prpl").program;
    let zs = parse_cluster_toml("[memory]\nspill = \"none\"\n", "cluster.toml").unwrap();
    let mres = check_memory_boundaries(&m_prog, &zs, &BTreeMap::new(), "z.prpl");
    assert!(mres.diags.iter().any(|d| d.code == "E046"));
}

#[test]
fn synthesized_http_app_dispatch_is_exempt_from_e017() {
    let src = r"fn __prpl_http_app_dispatch(req: record): record {
    let idx = 0
    if idx == 0 { return req }
    if idx == 1 { return req }
    if idx == 2 { return req }
    if idx == 3 { return req }
    if idx == 4 { return req }
    return req
}
";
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
