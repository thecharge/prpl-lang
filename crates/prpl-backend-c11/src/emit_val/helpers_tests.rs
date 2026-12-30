use super::*;
use prpl_check::{Ty, check_program};
use prpl_pir::lower_program;
use prpl_syntax::parse;

fn lower_fn(src: &str) -> (PirModule, PirFn) {
    let parsed = parse(src, "helpers.prpl");
    assert!(parsed.diags.is_empty(), "{src}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "helpers.prpl");
    let module = lower_program(&parsed.program, &checked);
    let func = module.functions[0].clone();
    (module, func)
}

#[test]
fn fn_has_loop_size_prefix_and_marker_attr_matrix() {
    let (_, mut plain) = lower_fn("fn f(x: int): int {\nreturn x\n}\n");
    assert!(!fn_has_loop(&plain));
    assert_eq!(boxed_size_prefix(&plain), "PRPL_MINSIZE ");
    assert_eq!(marker_c_attr(&plain), "");

    plain.markers.is_hot = true;
    assert_eq!(boxed_size_prefix(&plain), "");
    assert_eq!(marker_c_attr(&plain), "__attribute__((hot)) ");

    plain.markers.is_hot = false;
    plain.markers.inferred_hot = true;
    assert_eq!(boxed_size_prefix(&plain), "");
    assert_eq!(marker_c_attr(&plain), "__attribute__((hot)) ");

    plain.markers.inferred_hot = false;
    plain.markers.is_cold = true;
    assert_eq!(boxed_size_prefix(&plain), "PRPL_MINSIZE ");
    assert_eq!(marker_c_attr(&plain), "__attribute__((cold)) ");

    plain.markers.is_cold = false;
    plain.markers.inferred_cold = true;
    assert_eq!(marker_c_attr(&plain), "__attribute__((cold)) ");

    let (_, loopy) = lower_fn("fn f(): int {\nfor i in 0..2 {\nlet _ = i\n}\nreturn 0\n}\n");
    assert!(fn_has_loop(&loopy));
    assert_eq!(boxed_size_prefix(&loopy), "");
}

#[test]
fn scratch_rewind_guards_reject_non_scalar_mut_generator_stage_and_captured() {
    let (m_ok, f_ok) = lower_fn("fn f(x: int): int {\nreturn x + 1\n}\n");
    assert!(fn_can_rewind_scratch(&m_ok, &f_ok));

    let mut f_gen = f_ok.clone();
    f_gen.is_generator = true;
    assert!(!fn_can_rewind_scratch(&m_ok, &f_gen));

    let mut f_mut = f_ok.clone();
    f_mut.mut_params = vec![true];
    assert!(!fn_can_rewind_scratch(&m_ok, &f_mut));

    let mut f_stage = f_ok.clone();
    f_stage.stage_name = Some("s".into());
    assert!(!fn_can_rewind_scratch(&m_ok, &f_stage));

    let mut f_unk = f_ok.clone();
    f_unk.params = vec![("x".into(), Ty::Unknown)];
    assert!(!fn_can_rewind_scratch(&m_ok, &f_unk));

    let mut f_data = f_ok.clone();
    f_data.params = vec![("x".into(), Ty::Data)];
    assert!(!fn_can_rewind_scratch(&m_ok, &f_data));

    let (m_txt, f_txt) = lower_fn("fn f(x: text): text {\nreturn x\n}\n");
    assert!(!fn_can_rewind_scratch(&m_txt, &f_txt));

    let (m_cap, f_cap) = lower_fn("let g = 1\nfn f(): int {\nreturn g\n}\n");
    assert!(!fn_can_rewind_scratch(&m_cap, &f_cap));

    assert!(returns_are_pure_scalar(&[PirStmt::Return(Some(
        PirExpr::Int(1)
    ))]));
    assert!(!returns_are_pure_scalar(&[PirStmt::Return(Some(
        PirExpr::Text("a".into())
    ))]));
}

#[test]
fn can_rewind_loop_distinguishes_pure_body_from_defer_return_and_yield() {
    let (m, _) = lower_fn("fn f(): int {\nreturn 1\n}\n");
    assert!(can_rewind_loop(&m, None, &[PirStmt::Expr(PirExpr::Int(1))]));
    assert!(!body_retains_loop_alloc(
        &m,
        &[PirStmt::Expr(PirExpr::Int(1))]
    ));
    assert!(!can_rewind_loop(
        &m,
        None,
        &[PirStmt::Defer(PirExpr::Int(1))]
    ));
    assert!(body_retains_loop_alloc(
        &m,
        &[PirStmt::Return(Some(PirExpr::Int(1)))]
    ));
    assert!(body_retains_loop_alloc(
        &m,
        &[PirStmt::Yield(PirExpr::Int(1))]
    ));
}
