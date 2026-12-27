//! Reject invalid typed IR and check termination of void functions.
use prpl_backend_llvm::{can_emit_llvm_fn, emit_typed_llvm_ir};
use prpl_check::Ty;
use prpl_pir::{PirExpr as E, PirModule, PirStmt as S};
use prpl_syntax::ast::BinOp;

fn fixture() -> PirModule {
    let source = "fn f(x: int): int { return x }\n";
    let p = prpl_syntax::parse(source, "ir.prpl").program;
    let c = prpl_check::check_program(&p, "ir.prpl");
    prpl_pir::lower_program(&p, &c)
}
fn local(ty: Ty, value: E) -> S {
    S::Let {
        input: None,
        array: None,
        name: "tmp".into(),
        ty,
        value,
    }
}
fn rejected(body: Vec<S>) {
    let mut m = fixture();
    m.functions[0].body = body;
    assert!(!can_emit_llvm_fn(&m.functions[0]));
    assert!(!emit_typed_llvm_ir(&m, None).contains("define "));
}
#[test]
fn explicit_and_implicit_void_return_each_terminate_once() {
    for body in [vec![], vec![S::Return(None)]] {
        let mut m = fixture();
        m.functions[0].ret = Ty::Void;
        m.functions[0].body = body;
        let ir = emit_typed_llvm_ir(&m, None);
        assert_eq!(ir.matches("  ret void\n").count(), 1);
    }
}
#[test]
fn inconsistent_bindings_roll_back_the_function() {
    for stmt in [
        local(Ty::Int, E::Null),
        local(Ty::Bool, E::Int(1)),
        local(Ty::Text, E::Int(1)),
    ] {
        rejected(vec![stmt, S::Return(Some(E::Int(0)))]);
    }
}
#[test]
fn condition_and_both_branches_are_checked_in_separate_scopes() {
    let ok = S::Return(Some(E::Int(7)));
    let unsupported = S::Return(Some(E::Null));
    let branch = |cond, then_body, else_body| {
        rejected(vec![S::If {
            cond,
            then_body,
            else_body,
        }]);
    };
    for cond in [E::Int(1), E::Null] {
        branch(cond, vec![ok.clone()], vec![ok.clone()]);
    }
    branch(E::Bool(true), vec![unsupported.clone()], vec![ok.clone()]);
    branch(E::Bool(false), vec![ok.clone()], vec![unsupported]);
    branch(
        E::Bool(true),
        vec![local(Ty::Int, E::Int(7)), ok],
        vec![S::Return(Some(E::Var("tmp".into(), Ty::Int)))],
    );
}
#[test]
fn unsupported_signatures_never_emit_a_definition() {
    for parameter in [false, true] {
        let mut m = fixture();
        if parameter {
            m.functions[0].params[0].1 = Ty::Text;
        } else {
            m.functions[0].ret = Ty::Text;
        }
        assert!(!can_emit_llvm_fn(&m.functions[0]));
        assert!(!emit_typed_llvm_ir(&m, None).contains("define "));
    }
}
#[test]
fn unsupported_binary_operands_leave_no_partial_ir() {
    for (op, left, right, ty) in [
        (BinOp::Add, E::Null, E::Int(1), Ty::Int),
        (BinOp::Add, E::Int(1), E::Null, Ty::Int),
        (BinOp::Add, E::Float(1.), E::Float(2.), Ty::Text),
        (BinOp::And, E::Float(1.), E::Float(2.), Ty::Float),
        (BinOp::Add, E::Int(1), E::Int(2), Ty::Text),
    ] {
        rejected(vec![S::Return(Some(E::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
            ty,
            line: 1,
        }))]);
    }
}
