//! Verify PIR lowering inserts non-coercing `CHECK_TYPE_GUARD` at unvalidated
//! introduction boundaries and elides redundant checks on immutable validated values.

use prpl_check::check_program;
use prpl_pir::{CHECK_TYPE_GUARD, PirExpr, PirStmt, lower_program, pir_verify};
use prpl_syntax::parse;

fn count_calls_expr(expr: &PirExpr, predicate: &impl Fn(&PirExpr) -> bool) -> usize {
    let mut count = usize::from(predicate(expr));
    match expr {
        PirExpr::Call { args, .. } => {
            for arg in args {
                count += count_calls_expr(arg, predicate);
            }
        }
        PirExpr::RecordLit { fields, .. } => {
            for f in fields {
                match f {
                    prpl_pir::PirRecordField::Field { value, .. }
                    | prpl_pir::PirRecordField::Spread(value) => {
                        count += count_calls_expr(value, predicate);
                    }
                }
            }
        }
        PirExpr::List { items, .. } => {
            for (_, item) in items {
                count += count_calls_expr(item, predicate);
            }
        }
        PirExpr::Lambda { body, .. } => count += count_calls_stmts(body, predicate),
        PirExpr::CheckContract { expr: inner, .. }
        | PirExpr::CheckRecord { expr: inner, .. }
        | PirExpr::CheckRange { expr: inner, .. }
        | PirExpr::As { expr: inner, .. }
        | PirExpr::Spread(inner) => count += count_calls_expr(inner, predicate),
        _ => {}
    }
    count
}

fn count_calls_stmts(stmts: &[PirStmt], predicate: &impl Fn(&PirExpr) -> bool) -> usize {
    let mut count = 0;
    for s in stmts {
        match s {
            PirStmt::Let { value, .. }
            | PirStmt::LetPattern { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::AssignTarget { value, .. }
            | PirStmt::Yield(value)
            | PirStmt::Expr(value)
            | PirStmt::Return(Some(value)) => count += count_calls_expr(value, predicate),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                count += count_calls_expr(cond, predicate);
                count += count_calls_stmts(then_body, predicate);
                count += count_calls_stmts(else_body, predicate);
            }
            _ => {}
        }
    }
    count
}

fn is_type_guard(expr: &PirExpr) -> bool {
    matches!(expr, PirExpr::Call { callee, .. } if callee == CHECK_TYPE_GUARD)
}

fn is_range_or_contract(expr: &PirExpr) -> bool {
    matches!(
        expr,
        PirExpr::CheckRange { .. } | PirExpr::CheckContract { .. }
    )
}

fn lower_lines(lines: &[&str]) -> prpl_pir::PirModule {
    let src = lines.join("\n");
    let parsed = parse(&src, "pir_check.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "pir_check.prpl");
    let pir = lower_program(&parsed.program, &checked);
    pir_verify(&pir).expect("PIR verification must pass");
    pir
}

#[test]
fn pir_enforces_checks_and_elides_redundant_validated_returns() {
    let source = include_str!("../../../tests/language/refinement_contracts.prpl");
    let parsed = parse(source, "refinement_contracts.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "refinement_contracts.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    pir_verify(&pir).expect("PIR verification must pass");

    let find_fn = |name: &str| pir.functions.iter().find(|f| f.name == name).unwrap();
    assert_eq!(
        count_calls_stmts(&find_fn("get_name").body, &is_type_guard),
        1
    );
    assert_eq!(
        count_calls_stmts(&find_fn("make_name").body, &is_type_guard),
        1
    );
    assert_eq!(
        count_calls_stmts(&find_fn("make_name").body, &is_range_or_contract),
        0
    );
    assert_eq!(
        count_calls_stmts(&find_fn("produce_window").body, &is_type_guard),
        1
    );
    assert_eq!(
        count_calls_stmts(find_fn("identity_window").statements(), &is_type_guard),
        0
    );
    assert_eq!(
        count_calls_stmts(find_fn("build_account").statements(), &is_type_guard),
        1
    );
    assert!(count_calls_stmts(&find_fn("iso_mut_window").body, &is_type_guard) >= 2);
}

#[test]
fn pir_covers_yield_rest_optional_and_call_elision_boundaries() {
    let pir = lower_lines(&[
        "type Even = int check(v => v % 2 == 0, `even`)",
        "type Even2 = int check(v => v % 2 == 0, `even2`)",
        "type Small = int(1, 10)",
        "enum MyErr { Bad }",
        "fn gen_even(x: int): yield Even { yield x }",
        "fn gen_even_ok(x: Even): yield Even { yield x }",
        "fn gen_small(x: int): yield Small { yield x }",
        "fn ret_small(x: int): Small { return x }",
        "fn fallible_even(ok: bool, x: int): Even or MyErr { if !ok { return MyErr.Bad }\n return x }",
        "fn opt_rest(a?: Even, ...xs: Even): int { return xs.len }",
        "fn call_elide(raw: int): Even { let e: Even = raw\n return e }",
        "fn call_other(raw: int): Even2 { let e: Even2 = raw\n return e }",
        "fn caller_elide(raw: int): Even { let e: Even = call_elide(raw)\n return e }",
        "fn caller_mismatch(raw: int): Even { let e: Even = call_other(raw)\n return e }",
        "fn caller_fallible(raw: int): Even { let r = fallible_even(true, raw) or 0\n let e: Even = r\n return e }",
    ]);
    let find_fn = |name: &str| pir.functions.iter().find(|f| f.name == name).unwrap();
    let count_tg = |name: &str| count_calls_stmts(find_fn(name).statements(), &is_type_guard);
    let count_rc =
        |name: &str| count_calls_stmts(find_fn(name).statements(), &is_range_or_contract);

    assert_eq!((count_tg("gen_even"), count_rc("gen_even")), (1, 0));
    assert_eq!(count_tg("gen_even_ok"), 0);
    assert_eq!((count_tg("gen_small"), count_rc("gen_small")), (0, 1));
    assert_eq!((count_tg("ret_small"), count_rc("ret_small")), (0, 1));
    assert_eq!(
        (
            count_tg("caller_elide"),
            count_tg("caller_mismatch"),
            count_tg("caller_fallible")
        ),
        (0, 1, 1)
    );

    let opt_rest = find_fn("opt_rest");
    let schemas: Vec<String> = opt_rest
        .body
        .iter()
        .filter_map(|s| match s {
            PirStmt::Expr(PirExpr::Call { callee, args, .. }) if callee == CHECK_TYPE_GUARD => {
                match args.get(1) {
                    Some(PirExpr::Text(name)) => Some(name.clone()),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    assert_eq!(schemas, vec!["Even?", "Even[]"]);
}

#[test]
fn pir_covers_mut_assign_pattern_spread_lambda_and_container_boundaries() {
    let pir = lower_lines(&[
        "type Even = int check(v => v % 2 == 0, `even`)",
        "type Even2 = int check(v => v % 2 == 0, `even2`)",
        "type Small = int(1, 10)",
        "type Boxed = { v: Even, tag: int }",
        "type IndexedCheck = { [k: text]: Even }",
        "type UnionCheck = int | Even",
        "type Wrap<T> = { item: T }",
        "type Node = { next?: Node }",
        "type TwoEvens = { a: Even, b: Even }",
        "type Money<cur: text> = { amount: int, cur: text } check(m => m.cur == cur, `cur`)",
        "fn mut_assigns(raw: int): int {",
        "    let mut m: Even = raw",
        "    let imm: Even = raw",
        "    let mut plain: int = 0",
        "    plain = 1",
        "    let mut sm: Small = 5",
        "    sm = 6",
        "    let mut r: { x: Small } = { x: 5 }",
        "    r = { x: 6 }",
        "    m = imm",
        "    m = raw",
        "    m += 2",
        "    return m + sm + r.x",
        "}",
        "fn patterns_and_records(raw: int, raw_box: { v: int, tag: int }, base: Boxed): int {",
        "    let imm: Even = raw",
        "    let other: Even2 = raw",
        "    let _: Even = raw",
        "    let n: Node = {}",
        "    let b_ok: Boxed = { v: imm, tag: 1 }",
        "    let b_other: Boxed = { v: other, tag: 1 }",
        "    let b_spread: Boxed = { ...base, v: imm }",
        "    let two_bad: TwoEvens = { a: imm, b: raw }",
        "    let { v }: Boxed = b_ok",
        "    let { v: v2 }: Boxed = raw_box",
        "    return v + v2 + b_other.tag + b_spread.tag + two_bad.a",
        "}",
        "fn lambdas(raw: int): int {",
        "    let f1 = (x: Even) => { let y: Even = x\n return y }",
        "    let f2 = (x: Small) => x",
        "    return f1(raw) + f2(raw)",
        "}",
        "fn container_checks(a: IndexedCheck, b: UnionCheck, c: Wrap<Even>, d: Money<`EUR`>): int { return 0 }",
    ]);
    let find_fn = |name: &str| pir.functions.iter().find(|f| f.name == name).unwrap();
    assert_eq!(
        count_calls_stmts(find_fn("mut_assigns").statements(), &is_type_guard),
        4
    );
    assert!(count_calls_stmts(find_fn("mut_assigns").statements(), &is_range_or_contract) >= 4);
    assert_eq!(
        count_calls_stmts(find_fn("patterns_and_records").statements(), &is_type_guard),
        7
    );
    assert_eq!(
        count_calls_stmts(find_fn("lambdas").statements(), &is_type_guard),
        1
    );
    assert_eq!(
        count_calls_stmts(find_fn("lambdas").statements(), &is_range_or_contract),
        1
    );
    assert_eq!(
        count_calls_stmts(&find_fn("container_checks").body, &is_type_guard),
        4
    );
}
