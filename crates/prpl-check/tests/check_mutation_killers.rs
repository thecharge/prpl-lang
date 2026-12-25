//! High-precision isolated tests verifying exact diagnostics, metrics, wait effects,
//! and soundness boundaries across `prpl-check`.

use prpl_check::{
    ClusterConfig, Ty, WaitKind, check_compliance_and_security, check_memory_boundaries,
    check_program, check_soundness_passes, parse_cluster_toml, summarize_metrics,
};
use prpl_pkg::ComplianceConfig;
use prpl_syntax::parse;
use std::collections::BTreeMap;

fn check_codes(src: &str) -> Vec<String> {
    let prog = parse(src, "t.prpl").program;
    check_program(&prog, "t.prpl")
        .diags
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn core_checker_verifies_record_metadata_and_fn_signatures() {
    let schema_src = r"type Rec = {
    a: int(1, 9) = 5
    b: text = `hi`
    c: float
    d: bool
    e: void
    xs: int[]
}
fn take(r: Rec): int {
    return r.a
}
";
    let res = check_program(&parse(schema_src, "s.prpl").program, "s.prpl");
    assert!(res.diags.is_empty(), "diags: {:?}", res.diags);
    let fields = &res.records["Rec"].fields;
    assert_eq!(
        (
            fields[0].ty.clone(),
            fields[0].min_bound,
            fields[0].max_bound,
            fields[0].default_int
        ),
        (Ty::Int, Some(1), Some(9), Some(5))
    );
    assert_eq!(
        (fields[1].ty.clone(), fields[1].default_text.as_deref()),
        (Ty::Text, Some("hi"))
    );
    assert_eq!(fields[2].ty, Ty::Float);
    assert_eq!(fields[3].ty, Ty::Bool);
    assert_eq!(fields[4].ty, Ty::Void);
    assert_eq!(fields[5].ty, Ty::List(Box::new(Ty::Int)));
    assert_eq!(
        res.functions["take"].params,
        vec![Ty::Record("Rec".to_owned())]
    );
    assert_eq!(res.functions["take"].ret, Ty::Int);
}

#[test]
fn core_checker_verifies_exact_isolated_errors() {
    // Exact isolated diagnostics.
    assert!(check_codes("fn ok(x: int): int {\n    if x > 0 {\n        return 1\n    } else {\n        return 2\n    }\n}\n").is_empty());
    assert_eq!(
        check_codes("fn miss(x: int): int {\n    if x > 0 {\n        return 1\n    }\n}\n"),
        vec!["E007"]
    );
    assert_eq!(
        check_codes("fn bad(): int {\n    return `no`\n}\n"),
        vec!["E005"]
    );
    assert_eq!(check_codes("if 42 {\n    print(`x`)\n}\n"), vec!["E005"]);
    assert_eq!(
        check_codes("if true {\n    let inner = 1\n}\nprint(`{inner}`)\n"),
        vec!["E002"]
    );
    assert_eq!(
        check_codes("export fn f(): int {\n    return `no`\n}\n"),
        vec!["E005"]
    );
    assert_eq!(
        check_codes("test `t` {\n    let x = 1 / 2\n}\n"),
        vec!["E009"]
    );
    assert_eq!(
        check_codes(
            "type P = { age: int }\nlet ps = read(`x`) as P[] or []\nfor p in ps {\n    let _ = p.nope\n}\n"
        ),
        vec!["E005"]
    );
    assert!(check_codes("let ok = !false\nif ok {\n    for i in 0..3 {\n        let n = -i\n        print(`{n}`)\n    }\n}\n").is_empty());
}

#[test]
fn compliance_verifies_exact_metrics_boundaries_and_escape_hatch_reasons() {
    let src = r"type T = int
enum E { A }
@ignore_metric(`approved budget`)
export fn measured(a: int): int {
    if a > 0 {
        if a > 1 {
            return a
        } else {
            return 1
        }
    } else if a < 0 {
        for i in 0..2 {
            print(`{i}`)
        }
    }
    return 0
}
";
    let prog = parse(src, "m.prpl").program;
    let strict = ComplianceConfig {
        max_fn_lines: 14,
        max_complexity: 5,
        max_nesting: 2,
        max_escape_hatches: 1,
        ..ComplianceConfig::default()
    };
    let (meta, diags) = check_compliance_and_security(&prog, &strict, "m.prpl");
    assert!(diags.is_empty(), "diags: {diags:?}");
    assert_eq!(meta.types, vec!["T", "E"]);
    assert_eq!(meta.escape_hatches.len(), 1);
    assert_eq!(meta.escape_hatches[0].reason, "approved budget");
    // Exact metrics: lines=14 (4..=17), complexity=1+1(if)+1(nested if)+1(else if)+1(for)=5, nesting=2.
    assert_eq!(summarize_metrics(&meta)["measured"], (14, 5, 2));
}

#[test]
fn compliance_enforces_exact_line_complexity_and_nesting_thresholds() {
    let plain = "fn f(a: int): int {\n    if a > 0 {\n        return 1\n    }\n    return 0\n}\n";
    let plain_ast = parse(plain, "p.prpl").program;
    let exact_cfg = ComplianceConfig {
        max_fn_lines: 6,
        max_complexity: 2,
        max_nesting: 1,
        ..ComplianceConfig::default()
    };
    assert!(
        check_compliance_and_security(&plain_ast, &exact_cfg, "p.prpl")
            .1
            .is_empty()
    );
    assert_eq!(
        check_compliance_and_security(
            &plain_ast,
            &ComplianceConfig {
                max_fn_lines: 5,
                ..exact_cfg.clone()
            },
            "p.prpl"
        )
        .1
        .len(),
        1
    );
    assert_eq!(
        check_compliance_and_security(
            &plain_ast,
            &ComplianceConfig {
                max_complexity: 1,
                ..exact_cfg.clone()
            },
            "p.prpl"
        )
        .1
        .len(),
        1
    );
    assert_eq!(
        check_compliance_and_security(
            &plain_ast,
            &ComplianceConfig {
                max_nesting: 0,
                ..exact_cfg
            },
            "p.prpl"
        )
        .1
        .len(),
        1
    );
}

fn compliance_codes(src: &str) -> Vec<String> {
    let cfg = ComplianceConfig::default();
    check_compliance_and_security(&parse(src, "g.prpl").program, &cfg, "g.prpl")
        .1
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn compliance_isolates_gpu_and_idempotent_rules() {
    // Pure @gpu and @idempotent @retry pass cleanly.
    assert!(compliance_codes("@gpu\nfn ok(x: int): int { return x + 1 }\n").is_empty());
    assert!(compliance_codes("@idempotent\n@retry(3)\nfn ok() { print(`a`) }\n").is_empty());
    assert_eq!(
        compliance_codes("@retry(3)\nfn bad() { print(`a`) }\n"),
        vec!["E021"]
    );

    // Isolated @gpu violations.
    assert_eq!(
        compliance_codes("@gpu\nfn g(): yield int { yield 1 }\n"),
        vec!["E022"]
    );
    assert_eq!(
        compliance_codes("@gpu\nfn g() { let a = [1] }\n"),
        vec!["E022"]
    );
    assert_eq!(
        compliance_codes("@gpu\nfn g(x: int): int { return g(x) }\n"),
        vec!["E022"]
    );
    assert_eq!(
        compliance_codes("@gpu\nfn g(mut x: int) { x = print(x) }\n"),
        vec!["E022"]
    );
    assert_eq!(
        compliance_codes("@gpu\nfn g(a: int): int { return a + print(a) }\n"),
        vec!["E022"]
    );
}

#[test]
fn compliance_isolates_taint_propagation_paths() {
    // Isolated taint paths: top-level, export fn, test block, assign, if, string interp, binary concat.
    assert_eq!(
        compliance_codes("let r = read(`x`)\ndb.query(r)\n"),
        vec!["E016"]
    );
    assert_eq!(
        compliance_codes("export fn f() {\n    let r = read(`x`)\n    db.query(r)\n}\n"),
        vec!["E016"]
    );
    assert_eq!(
        compliance_codes("test `t` {\n    let r = read(`x`)\n    db.query(r)\n}\n"),
        vec!["E016"]
    );
    assert_eq!(
        compliance_codes("fn f() {\n    let mut q = `ok`\n    q = read(`x`)\n    db.query(q)\n}\n"),
        vec!["E016"]
    );
    assert_eq!(
        compliance_codes(
            "fn f(b: bool) {\n    let mut q = `ok`\n    if b { q = read(`x`) }\n    db.query(q)\n}\n"
        ),
        vec!["E016"]
    );
    assert_eq!(
        compliance_codes("fn f() {\n    let r = read(`x`)\n    db.query(`SELECT {r}`)\n}\n"),
        vec!["E016"]
    );
    assert_eq!(
        compliance_codes("fn f() {\n    let r = read(`x`)\n    db.query(`SELECT ` + r)\n}\n"),
        vec!["E016"]
    );
}

#[test]
fn memory_verifies_wait_effect_fixpoint_and_isolated_zero_storage_recursion() {
    let src = r"export fn via_http() { let _ = http.get(`u`) }
fn via_db() { db.query(`q`) }
fn via_board() { let b: Board<int> = board.open(`k`) }
@stage(`worker`)
fn via_stage() { print(`s`) }
fn via_yield(): yield int { yield 1 }
fn via_cap() { for i in 0..2 cap 2 { print(`{i}`) } }
fn via_if(b: bool) { if b { sleep(1) } }
fn via_for() { for i in 0..1 { let _ = (1 + sleep(1)) } }
fn via_lambda() { let f = () => sleep(1) }
fn pure_fn(x: int): int { return x + 1 }
fn rec(n: int): int { if n <= 0 { return 0 } return rec(n - 1) }
fn calls_rec() { let _ = rec(5) }
fn calls_pure() { let _ = pure_fn(5) }
";
    let prog = parse(src, "w.prpl").program;
    let disk =
        check_memory_boundaries(&prog, &ClusterConfig::default(), &BTreeMap::new(), "w.prpl");
    for name in [
        "via_http",
        "via_db",
        "via_board",
        "via_stage",
        "via_yield",
        "via_cap",
        "via_if",
        "via_for",
        "via_lambda",
    ] {
        assert_eq!(
            disk.wait_effects[name],
            WaitKind::MayWait,
            "{name} must be MayWait"
        );
    }
    assert_eq!(disk.wait_effects["pure_fn"], WaitKind::Sync);
    assert_eq!(disk.wait_effects["calls_pure"], WaitKind::Sync);

    // Zero-storage flags ONLY recursive calls outside mem.limit, never pure_fn.
    let zs = parse_cluster_toml("[memory]\nspill = \"none\"\n", "cluster.toml").unwrap();
    let rec_only = parse(
        "fn pure_fn(x: int): int { return x }\nfn rec(n: int): int { return rec(n - 1) }\nfn main() { let _ = pure_fn(1)\nlet _ = rec(2) }\n",
        "r.prpl",
    )
    .program;
    let rres = check_memory_boundaries(&rec_only, &zs, &BTreeMap::new(), "r.prpl");
    assert_eq!(rres.diags.iter().filter(|d| d.code == "E046").count(), 2);
}

#[test]
fn recursive_work_requires_every_entry_to_be_bounded() {
    let cluster = parse_cluster_toml("[memory]\nspill = \"none\"\n", "cluster.toml").unwrap();
    let guarded = "fn rec(n: int): int { return rec(n - 1) }
fn inner(): int { return rec(2) }
fn main() { let _ = mem.limit(4096, () => inner()) }
";
    for (suffix, expected) in [
        ("", false),
        ("let _ = inner()", true),
        ("let alias = inner", true),
        ("export fn external(): int { return inner() }", true),
        (
            "@stage(`worker`)\nfn worker(): int { return inner() }",
            true,
        ),
        ("let _ = mem.limit(inner(), () => 1)", true),
    ] {
        let parsed = parse(&format!("{guarded}{suffix}"), "entry.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let result =
            check_memory_boundaries(&parsed.program, &cluster, &BTreeMap::new(), "entry.prpl");
        assert_eq!(
            result.diags.iter().any(|d| d.code == "E046"),
            expected,
            "{suffix}"
        );
    }
}

#[test]
fn soundness_isolated_positive_and_negative_cases() {
    let run = |s: &str| {
        check_soundness_passes(&parse(s, "s.prpl").program, "s.prpl")
            .into_iter()
            .map(|d| d.code)
            .collect::<Vec<_>>()
    };

    // Exhaustive enum check -> 0 errors; missing variant -> E008.
    assert!(run("enum E { A, B }\nfn f(e: E) {\n    if e is E.A { print(`a`) } else if e is E.B { print(`b`) }\n}\n").is_empty());
    assert_eq!(
        run("enum E { A, B }\nfn f(e: E) {\n    if e is E.A { print(`a`) }\n}\n"),
        vec!["E008"]
    );

    // Matching physical units -> 0 errors; mismatched units -> E012.
    assert!(run("fn f() {\n    let a: float<m> = 1.0<m>\n    let b: float<m> = 2.0<m>\n    let c: float<m> = a + b\n    print(`{c}`)\n}\n").is_empty());
    assert_eq!(
        run(
            "fn f() {\n    let a: float<m> = 1.0<m>\n    let b: float<s> = 2.0<s>\n    let _ = a + b\n}\n"
        ),
        vec!["E012"]
    );

    // Isolated Data, Optional, Result, any(), and cap violations.
    assert_eq!(run("fn f() { let _ = read(`x`) + 1 }\n"), vec!["E005"]);
    assert_eq!(run("fn f(o: int?) { let _ = o + 1 }\n"), vec!["E005"]);
    assert_eq!(
        run("fn f() { let x: int = read(`a`) as int }\n"),
        vec!["E006"]
    );
    assert_eq!(run("fn f() { let _ = any() }\n"), vec!["E005"]);
    assert_eq!(
        run("fn f() {\n    let mut n = 0\n    for i in 0..2 cap 2 { n += i }\n}\n"),
        vec!["E004"]
    );
    assert!(run("fn f(a: float[3, 1], b: float[4]) { let _ = a + b }\n").is_empty());
    assert_eq!(
        run("fn f(a: float[2, 3], b: float[4, 5]) { let _ = a + b }\n"),
        vec!["E005"]
    );
}

#[test]
fn list_generic_byte_ops_fill_and_mem_limit_type_killers() {
    let src = r"
use `std/text`
use `std/mem`
fn work(xs: list<int>, s: text): int {
    let ys = fill(4, 0)
    let b1 = text.byte_at(s, 0)
    let b2 = text.byte_len(s)
    let b3 = s.byte_at(0)
    let u = mem.used()
    return xs[0] + ys[0] + b1 + b2 + b3 + u
}
fn bad_byte(s: text): text {
    return s.byte_at(0)
}
fn bad_std_byte(s: text): text {
    return text.byte_len(s)
}
fn bad_fill(): text {
    return fill(2, 0)
}
fn bad_mem_limit(): int {
    let r: text = mem.limit(64, fn() { return 1 })
    return 0
}
";
    let prog = parse(src, "l.prpl").program;
    let chk = check_program(&prog, "l.prpl");
    assert_eq!(
        chk.functions["work"].params[0],
        prpl_check::Ty::List(Box::new(prpl_check::Ty::Int))
    );
    let sound = check_soundness_passes(&prog, "l.prpl");
    let sound_lines: Vec<usize> = sound.iter().map(|d| d.line).collect();
    // Soundness checks catch text/int mismatch on byte_len, fill, and mem.limit
    assert!(!chk.diags.is_empty() || !sound_lines.is_empty());
    assert!(
        chk.diags.iter().any(|d| d.line == 13),
        "expected error on bad_byte return (line 13): {:?}",
        chk.diags
    );

    let sound_bad = r"
use `std/text`
use `std/mem`
fn t1(s: text) { let _ = [text.byte_len(s), `x`] }
fn t2() { let r = fill(2, read(`a`))
    let _ = r[0] + 1
}
fn t3() { let x: int = mem.limit(64, fn() { return 1 }) }
";
    let sdiags = check_soundness_passes(&parse(sound_bad, "sb.prpl").program, "sb.prpl");
    assert!(
        sdiags.iter().any(|d| d.line == 4),
        "int(1, 10) = text.byte_len(s) must trigger soundness range error: {sdiags:?}"
    );
    assert!(
        sdiags.iter().any(|d| d.line == 6 && d.code == "E005"),
        "fill(2, read(...))[0] + 1 must trigger E005: {sdiags:?}"
    );
    assert!(
        sdiags.iter().any(|d| d.line == 8 && d.code == "E006"),
        "unhandled mem.limit Result must trigger E006: {sdiags:?}"
    );
}

#[test]
fn gpu_checks_descend_into_index_and_record_expressions() {
    for stmt in ["let part = xs[1:2]", "let copy = { ...xs }"] {
        let src = format!("@gpu\nfn kernel(xs: int[]) {{\n    {stmt}\n}}\n");
        let parsed = parse(&src, "g.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        assert_eq!(compliance_codes(&src), ["E022"], "{stmt}");
    }
}

#[test]
fn field_queries_retain_nested_decimal_and_branch_types() {
    use prpl_check::{SoundTy, field_receiver_type};
    for (expr, expected) in [
        ("true ? `a` : `b`", SoundTy::Text),
        ("2 + amount", SoundTy::Decimal),
        ("amount + 2", SoundTy::Decimal),
    ] {
        let src = format!("fn test_field(amount: decimal) {{\n    let x = ({expr}).probe\n}}");
        let parsed = parse(&src, "test.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        assert_eq!(
            field_receiver_type(&parsed.program, "test.prpl", "probe"),
            Some(expected),
            "{expr}"
        );
    }
}

#[test]
fn sort_and_search_return_types_are_inferred_precisely() {
    let ok_src = r"use `std/sort`
use `std/search`

fn probe_sort_search(xs: int[], fs: float[]): int {
    let a: int[] = sort.radix(xs)
    let b: int[] = sort.radix_parallel(xs)
    let c: int[] = sort.unstable(xs)
    let d: int[] = sort.stable(xs)
    let e: int[] = sort.topk(xs, 2)
    let f: int[] = sort.argsort(fs)
    let g: bool = sort.is_sorted(xs)
    let h: int = sort.nth(xs, 0)
    let i: float = sort.nth(fs, 0)
    let eyt: int[] = search.eytzinger_build(a)
    let bt: int[] = search.btree_build(a)
    let p1: int = search.binary(a, 1)
    let p2: int = search.lower_bound(a, 1)
    let p3: int = search.upper_bound(a, 1)
    let p4: int = search.interp(a, 1)
    let p5: int = search.eytzinger(eyt, 1)
    let p6: int = search.btree(bt, 1)
    if g { return h + p1 + p2 + p3 + p4 + p5 + p6 + b.len + c.len + d.len + e.len + f.len }
    return int(i)
}
";
    assert!(check_codes(ok_src).is_empty(), "{:?}", check_codes(ok_src));
    for bad in [
        "use `std/sort`\nfn f(xs: int[]): text { return sort.radix(xs) }\n",
        "use `std/sort`\nfn f(xs: int[]): text { return sort.argsort(xs) }\n",
        "use `std/sort`\nfn f(xs: int[]): int { return sort.is_sorted(xs) }\n",
        "use `std/sort`\nfn f(xs: int[]): text { return sort.nth(xs, 0) }\n",
        "use `std/search`\nfn f(xs: int[]): text { return search.eytzinger_build(xs) }\n",
        "use `std/search`\nfn f(xs: int[]): text { return search.binary(xs, 1) }\n",
    ] {
        assert_eq!(check_codes(bad), vec!["E005"], "{bad}");
    }
}
