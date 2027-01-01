//! Mutation-killing tests for `prpl-backend-smt` (`validate` and `solver`).

use prpl_backend_smt::{ValidationResult, validate_fn_refinement};
use prpl_check::{Ty, WaitKind};
use prpl_pir::{CompilerMarkers, PirExpr, PirFn, PirStmt, array::ArraySignature};
use prpl_syntax::ast::BinOp;

fn make_int_fn(name: &str, ret_expr: PirExpr) -> PirFn {
    PirFn {
        name: name.to_owned(),
        params: vec![("x".to_owned(), Ty::Int)],
        param_defaults: vec![None],
        param_setup_ends: vec![0],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: ArraySignature::default(),
        mut_params: vec![false],
        ret: Ty::Int,
        wait_kind: WaitKind::Sync,
        is_generator: false,
        is_isolated: false,
        is_gpu: false,
        is_checkpoint: false,
        stage_name: None,
        span_name: None,
        decorators: Vec::new(),
        is_decorator: false,
        markers: CompilerMarkers::default(),
        body: vec![PirStmt::Return(Some(ret_expr))],
    }
}

fn call_int(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        line: 1,
        callee: callee.to_owned(),
        args,
        ret_ty: Ty::Int,
    }
}

#[test]
fn validate_refinement_rejects_wrong_arity_div_and_unknown_call() {
    let x = || PirExpr::Var("x".to_owned(), Ty::Int);
    let valid_div = make_int_fn("f", call_int("div", vec![x(), PirExpr::Int(2)]));
    let direct_div = make_int_fn(
        "f",
        PirExpr::Binary {
            line: 1,
            op: BinOp::Div,
            left: Box::new(x()),
            right: Box::new(PirExpr::Int(2)),
            ty: Ty::Int,
        },
    );
    assert_eq!(
        validate_fn_refinement(&valid_div, &direct_div),
        ValidationResult::Proven
    );

    // `div` with 1 arg must be rejected as Unsupported, not panic on `&args[1]`.
    let one_arg_div = make_int_fn("f", call_int("div", vec![x()]));
    assert!(matches!(
        validate_fn_refinement(&one_arg_div, &direct_div),
        ValidationResult::Unsupported(_)
    ));

    // Non-`div` 2-arg call must also be rejected as Unsupported.
    let other_two_arg = make_int_fn("f", call_int("other_fn", vec![x(), PirExpr::Int(2)]));
    assert!(matches!(
        validate_fn_refinement(&other_two_arg, &direct_div),
        ValidationResult::Unsupported(_)
    ));
}
