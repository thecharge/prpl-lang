//! Parameter guards must run before later defaults reference their values.
use prpl_pir::{PirExpr, PirStmt, lower_program, pir_verify};

#[test]
fn declared_retry_is_a_user_decorator() {
    let source = "@decorator\nfn retry(f: fn(int): int): fn(int): int { return f }\n@retry\nfn plus(x: int): int { return x + 1 }";
    let parsed = prpl_syntax::parse(source, "retry.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "retry.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let module = lower_program(&parsed.program, &checked);
    assert_eq!(module.functions[1].decorators, ["retry"]);
    let marked = &module.functions[0];
    assert!(marked.is_decorator);
    assert!(!marked.is_checkpoint && !marked.is_gpu && !marked.is_isolated);
    assert!(marked.stage_name.is_none() && marked.span_name.is_none());
    assert!(marked.decorators.is_empty());
    assert!(!module.functions[1].is_decorator);
}

#[test]
fn extern_integer_parameters_keep_the_scalar_abi() {
    let source = "@allow_unsafe(`native offset`)
extern fn offset(base: u64, index: isize): usize";
    let parsed = prpl_syntax::parse(source, "foreign.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "foreign.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let module = lower_program(&parsed.program, &checked);
    pir_verify(&module).unwrap();
    let ex = &module.externs[0];
    assert_eq!(ex.ret, prpl_check::Ty::Int);
    assert!(ex.params.iter().all(|(_, ty)| *ty == prpl_check::Ty::Int));
}

#[test]
fn parameter_guards_are_ordered_and_verified() {
    let source = "type Point = { x: int, y: int }
fn f(a: int(1,9), {x,y}: Point, b: int = x+y): int { return b }";
    let parsed = prpl_syntax::parse(source, "parameters.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "parameters.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let mut module = lower_program(&parsed.program, &checked);
    pir_verify(&module).unwrap();
    let f = &module.functions[0];
    assert_eq!(f.param_setup_ends, [1, 2, 2]);
    assert!(matches!(
        f.body[0],
        PirStmt::Expr(PirExpr::CheckRange { .. })
    ));
    assert!(matches!(f.body[1], PirStmt::LetPattern { .. }));
    assert!(matches!(f.statements(), [PirStmt::Return(Some(_))]));
    for ends in [vec![1, 2], vec![1, 2, 1], vec![1, 2, 4]] {
        module.functions[0].param_setup_ends = ends;
        assert!(
            pir_verify(&module)
                .unwrap_err()
                .contains("parameter bindings")
        );
    }
}
