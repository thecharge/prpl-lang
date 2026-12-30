use super::*;
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;

#[test]
fn has_unbounded_loop_and_coro_scope_emission() {
    let bounded = vec![PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(3),
        inclusive: false,
        body: vec![],
    }];
    assert!(!has_unbounded_loop(&bounded));
    let unbounded_while = vec![PirStmt::If {
        cond: PirExpr::Bool(true),
        then_body: vec![],
        else_body: vec![PirStmt::While {
            cond: PirExpr::Bool(true),
            body: vec![],
        }],
    }];
    assert!(has_unbounded_loop(&unbounded_while));
    let unbounded_forever = vec![PirStmt::ForRange {
        var: "i".into(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(2),
        inclusive: false,
        body: vec![PirStmt::Forever { body: vec![] }],
    }];
    assert!(has_unbounded_loop(&unbounded_forever));

    let src_bounded =
        "fn g(): yield int {\nfor i in 0..3 {\nyield i\n}\n}\nfor x in g() {\nprint(x)\n}\n";
    let parsed = parse(src_bounded, "coro_b.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "coro_b.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let c_b = crate::emit_c11(&pir, None).expect("emit bounded");
    assert!(!c_b.contains("_coro_scope_open"));

    let src_unbounded =
        "fn g(): yield int {\nfor true {\nyield 1\n}\n}\nfor x in g() {\nprint(x)\n}\n";
    let parsed2 = parse(src_unbounded, "coro_u.prpl");
    assert!(parsed2.diags.is_empty(), "{:?}", parsed2.diags);
    let checked2 = check_program(&parsed2.program, "coro_u.prpl");
    let pir2 = lower_program(&parsed2.program, &checked2);
    let c_u = crate::emit_c11(&pir2, None).expect("emit unbounded");
    assert!(c_u.contains("_coro_scope_open"));
    assert!(c_u.contains("prpl_scope_begin(&_coro_scope)"));
}
