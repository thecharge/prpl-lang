use super::super::*;
use prpl_opt::{OptCertificate, OptEvidence, OptKind, PcoLedger};
use prpl_pir::{CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirPrintPart, PirStmt};
use prpl_syntax::ast::{AssignOp, BinOp};
use prpl_types::Ty;

fn empty_module() -> PirModule {
    PirModule {
        records: BTreeMap::new(),
        record_field_c_types: BTreeMap::new(),
        record_field_arrays: BTreeMap::new(),
        type_checks: BTreeMap::new(),
        enums: BTreeMap::new(),
        packed_records: BTreeSet::new(),
        record_aligns: BTreeMap::new(),
        imports: Vec::new(),
        externs: Vec::new(),
        functions: Vec::new(),
        main_stmts: Vec::new(),
        tests: Vec::new(),
        proves: Vec::new(),
        build_meta: PirBuildMeta::default(),
    }
}

fn make_fn(name: &str, params: Vec<(&str, Ty)>, ret: Ty, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
    PirFn {
        name: name.to_owned(),
        params: params.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        param_defaults: vec![None; n],
        param_setup_ends: vec![0; n],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: prpl_pir::array::ArraySignature::default(),
        mut_params: vec![false; n],
        ret,
        wait_kind: prpl_types::WaitKind::Sync,
        is_generator: false,
        is_isolated: false,
        is_gpu: false,
        is_checkpoint: false,
        stage_name: None,
        span_name: None,
        decorators: Vec::new(),
        is_decorator: false,
        markers: CompilerMarkers::default(),
        body,
    }
}

fn let_stmt(name: &str, ty: Ty, value: PirExpr) -> PirStmt {
    PirStmt::Let {
        input: None,
        array: None,
        name: name.to_owned(),
        ty,
        value,
    }
}

fn proved_cert(function: &str, kind: OptKind) -> OptCertificate {
    OptCertificate {
        kind,
        function: function.to_owned(),
        site: "site#0".to_owned(),
        evidence: OptEvidence::Proved,
        selected: true,
        reason: "proved".to_owned(),
    }
}

#[test]
fn overflow_intrinsics_and_string_table_exact_formatting() {
    let mut empty_ov = OverflowIntrinsics::default();
    let mut out = String::new();
    empty_ov.emit_declarations(&mut out);
    assert_eq!(out, "");
    empty_ov.add("declare void @llvm.trap()");
    empty_ov.emit_declarations(&mut out);
    assert_eq!(out, "declare void @llvm.trap()\n\n");

    let mut empty_tbl = StringTable::default();
    let mut tbl_out = String::new();
    empty_tbl.emit_globals(&mut tbl_out);
    assert_eq!(tbl_out, "");

    assert_eq!(empty_tbl.intern("dup"), ("@.prpl.str.0".to_owned(), 3));
    assert_eq!(empty_tbl.intern("dup"), ("@.prpl.str.0".to_owned(), 3));
    let special = "\x1f ~\"\\\x7fA";
    assert_eq!(
        empty_tbl.intern(special),
        ("@.prpl.str.1".to_owned(), special.len())
    );
    empty_tbl.emit_globals(&mut tbl_out);
    let expected = concat!(
        "@.prpl.str.1 = private unnamed_addr constant [8 x i8] c\"\\1F ~\\22\\5C\\7FA\\00\"\n",
        "@.prpl.str.0 = private unnamed_addr constant [4 x i8] c\"dup\\00\"\n\n",
    );
    assert_eq!(tbl_out, expected);
}

#[test]
fn typed_ir_emits_string_globals_and_executable_ir_propagates_errors_and_intrinsics() {
    let mut module = empty_module();
    let print_fn = make_fn(
        "say",
        vec![],
        Ty::Void,
        vec![PirStmt::Print(vec![PirPrintPart::Lit("hi".to_owned())])],
    );
    let add_fn = make_fn(
        "add",
        vec![("a", Ty::Int), ("b", Ty::Int)],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Binary {
            line: 1,
            op: BinOp::Add,
            left: Box::new(PirExpr::Var("a".to_owned(), Ty::Int)),
            right: Box::new(PirExpr::Var("b".to_owned(), Ty::Int)),
            ty: Ty::Int,
        }))],
    );
    module.functions = vec![print_fn, add_fn];
    let typed = emit_typed_llvm_ir(&module, None);
    assert!(typed.contains("@.prpl.str.0 = private unnamed_addr constant [3 x i8] c\"hi\\00\""));

    let exec = emit_executable_llvm_ir(&module, None).expect("exec ir");
    assert!(exec.contains("declare { i64, i1 } @llvm.sadd.with.overflow.i64(i64, i64)"));
    assert!(exec.contains("declare void @llvm.trap()"));
    assert!(!exec.contains("@prpl_llvm_main"));

    let mut bad_fn_mod = empty_module();
    bad_fn_mod
        .functions
        .push(make_fn("bad", vec![], Ty::Text, vec![]));
    let err = emit_executable_llvm_ir(&bad_fn_mod, None).expect_err("bad fn must fail");
    assert!(err.contains("bad"));

    let mut bad_main_mod = empty_module();
    bad_main_mod
        .main_stmts
        .push(PirStmt::Return(Some(PirExpr::Int(1))));
    let err = emit_executable_llvm_ir(&bad_main_mod, None).expect_err("bad main must fail");
    assert!(err.contains("main"));
}

#[test]
fn executable_main_dispatch_checks_name_arity_and_return_type() {
    let mut void_main = empty_module();
    void_main
        .functions
        .push(make_fn("main", vec![], Ty::Void, vec![]));
    let ir = emit_executable_llvm_ir(&void_main, None).expect("void main");
    assert!(ir.contains("  call void @prpl_llvm_main()\n"));

    let mut int_main = empty_module();
    int_main.functions.push(make_fn(
        "main",
        vec![],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Int(7)))],
    ));
    let ir = emit_executable_llvm_ir(&int_main, None).expect("int main");
    assert!(ir.contains(" = call i64 @prpl_llvm_main()\n"));

    let mut param_main = empty_module();
    param_main.functions.push(make_fn(
        "main",
        vec![("x", Ty::Int)],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Var("x".to_owned(), Ty::Int)))],
    ));
    let ir = emit_executable_llvm_ir(&param_main, None).expect("param main");
    assert!(!ir.contains("call i64 @prpl_llvm_main"));
    assert!(!ir.contains("call void @prpl_llvm_main"));
}

#[test]
fn purity_attrs_pco_fn_scoping_and_storage_reuse_gating() {
    let mut f = make_fn(
        "work",
        vec![],
        Ty::Int,
        vec![
            PirStmt::Return(Some(PirExpr::Int(0))),
            PirStmt::Assign {
                ty: Ty::List(Box::new(Ty::Int)),
                line: 2,
                name: "buf".to_owned(),
                op: AssignOp::Set,
                value: PirExpr::List {
                    items: vec![(false, PirExpr::Int(1))],
                    elem_ty: Ty::Int,
                },
            },
        ],
    );
    assert_eq!(llvm_fn_attrs(&f, None), vec!["nounwind"]);
    f.markers.inferred_pure = true;
    assert_eq!(llvm_fn_attrs(&f, None), vec!["nounwind", "memory(none)"]);

    let mut other_unproved = PcoLedger::new();
    other_unproved.certificates.push(OptCertificate {
        kind: OptKind::RegionRewind,
        function: "other".to_owned(),
        site: "s0".to_owned(),
        evidence: OptEvidence::Unknown,
        selected: false,
        reason: "unknown".to_owned(),
    });
    assert!(pco_allows_fn_attrs(Some(&other_unproved), "work"));
    assert!(!pco_allows_fn_attrs(Some(&other_unproved), "other"));

    let mut out_blocked = String::new();
    let mut used = OverflowIntrinsics::default();
    let mut strings = StringTable::default();
    assert_eq!(
        emit_llvm_fn_with_context(
            &mut out_blocked,
            None,
            Some(&other_unproved),
            &f,
            &mut used,
            &mut strings,
        ),
        Some(())
    );
    assert!(!out_blocked.contains("storage_reuse=1"));

    let mut proved_reuse = PcoLedger::new();
    proved_reuse
        .certificates
        .push(proved_cert("work", OptKind::StorageReuse));
    let mut out_allowed = String::new();
    assert_eq!(
        emit_llvm_fn_with_context(
            &mut out_allowed,
            None,
            Some(&proved_reuse),
            &f,
            &mut used,
            &mut strings,
        ),
        Some(())
    );
    assert!(out_allowed.contains("storage_reuse=1"));
}

#[test]
fn assign_sub_mul_expr_stmt_and_if_env_restoration() {
    let f = make_fn("f", vec![("x", Ty::Int)], Ty::Int, vec![]);
    let mut strings = StringTable::default();
    let mut em = LlvmFnEmitter::new(&f, None, BTreeSet::new()).with_strings(&mut strings);
    let mut out = String::new();
    assert_eq!(
        em.emit_let(&mut out, "a", &PirExpr::Int(5), &Ty::Int),
        Some(())
    );
    assert_eq!(
        em.emit_let(&mut out, "d", &PirExpr::Float(1.0), &Ty::Float),
        Some(())
    );
    assert_eq!(
        em.emit_assign(&mut out, "a", AssignOp::Sub, &PirExpr::Int(2)),
        Some(())
    );
    assert_eq!(
        em.emit_assign(&mut out, "a", AssignOp::Mul, &PirExpr::Int(3)),
        Some(())
    );
    assert!(out.contains("@llvm.ssub.with.overflow.i64"));
    assert!(out.contains("@llvm.smul.with.overflow.i64"));
    assert_eq!(
        em.emit_assign(&mut out, "d", AssignOp::Sub, &PirExpr::Float(1.0)),
        None
    );
    assert_eq!(
        em.emit_non_term_stmt(&mut out, &PirStmt::Expr(PirExpr::Int(1))),
        Some(())
    );

    let mut no_str = LlvmFnEmitter::new(&f, None, BTreeSet::new());
    let mut out2 = String::new();
    assert_eq!(
        no_str.emit_let(&mut out2, "a", &PirExpr::Int(5), &Ty::Int),
        Some(())
    );
    assert_eq!(
        no_str.emit_assign(&mut out2, "a", AssignOp::Sub, &PirExpr::Int(1)),
        None
    );
    assert_eq!(
        no_str.emit_non_term_stmt(&mut out2, &PirStmt::Expr(PirExpr::Int(1))),
        None
    );

    let shadow_if = PirStmt::If {
        cond: PirExpr::Bool(true),
        then_body: vec![let_stmt("x", Ty::Int, PirExpr::Int(99))],
        else_body: vec![PirStmt::Return(Some(PirExpr::Var("x".to_owned(), Ty::Int)))],
    };
    let mut em_if = LlvmFnEmitter::new(&f, None, BTreeSet::new());
    let mut out_if = String::new();
    assert_eq!(em_if.emit_stmts(&mut out_if, &[shadow_if]), Some(false));
    assert!(out_if.contains("ret i64 %arg.0"));
}

#[test]
fn for_range_bounds_gating_and_restoration() {
    let list_ty = Ty::List(Box::new(Ty::Int));
    let len_call = PirExpr::Call {
        line: 1,
        callee: "len".to_owned(),
        args: vec![PirExpr::Var("xs".to_owned(), list_ty.clone())],
        ret_ty: Ty::Int,
    };
    let idx_expr = PirExpr::Index {
        line: 1,
        base: Box::new(PirExpr::Var("xs".to_owned(), list_ty.clone())),
        index: Box::new(PirExpr::Var("i".to_owned(), Ty::Int)),
        ty: Ty::Int,
    };
    let loop_stmt = PirStmt::ForRange {
        var: "i".to_owned(),
        start: PirExpr::Int(0),
        end: len_call,
        inclusive: false,
        body: vec![let_stmt("v", Ty::Int, idx_expr)],
    };
    let mut module = empty_module();
    module.functions.push(make_fn(
        "len",
        vec![("xs", list_ty.clone())],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Int(4)))],
    ));
    module.functions.push(make_fn(
        "sum_xs",
        vec![("xs", list_ty)],
        Ty::Int,
        vec![
            PirStmt::ForRange {
                var: "i".to_owned(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(4),
                inclusive: false,
                body: vec![],
            },
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    ));
    let mut ir = String::new();
    assert_eq!(emit_llvm_fn(&mut ir, &module.functions[1]), Some(()));
    assert!(ir.contains("icmp slt i64") && !ir.contains("icmp sle i64"));

    let mut em = LlvmFnEmitter::new(&module.functions[1], Some(&module), BTreeSet::new());
    let bad_start = PirExpr::Text("bad".into());
    assert_eq!(
        em.emit_for_range(
            &mut String::new(),
            "i",
            &bad_start,
            &PirExpr::Int(1),
            false,
            &[]
        ),
        None
    );

    let empty_ledger = PcoLedger::new();
    let mut em_no = LlvmFnEmitter::new(&module.functions[1], Some(&module), BTreeSet::new())
        .with_ledger(Some(&empty_ledger));
    assert_eq!(
        em_no.emit_non_term_stmt(&mut String::new(), &loop_stmt),
        None
    );

    let mut proved_ledger = PcoLedger::new();
    proved_ledger
        .certificates
        .push(proved_cert("sum_xs", OptKind::BoundsCheckElision));
    let mut em_ok = LlvmFnEmitter::new(&module.functions[1], Some(&module), BTreeSet::new())
        .with_ledger(Some(&proved_ledger));
    let mut ok_ir = String::new();
    assert_eq!(em_ok.emit_non_term_stmt(&mut ok_ir, &loop_stmt), Some(()));
    assert!(ok_ir.contains("getelementptr inbounds i64"));
    assert!(!em_ok.proved_bounds.contains_key("i"));
}

#[test]
fn proved_index_missing_base_or_idx_returns_none() {
    let list_ty = Ty::List(Box::new(Ty::Int));
    let f = make_fn("sum_xs", vec![("xs", list_ty.clone())], Ty::Int, vec![]);
    let mut bad_idx = LlvmFnEmitter::new(&f, None, BTreeSet::new());
    bad_idx
        .proved_bounds
        .insert("i".to_owned(), "missing_arr".to_owned());
    let bad_base = PirExpr::Index {
        line: 1,
        base: Box::new(PirExpr::Var("missing_arr".to_owned(), list_ty.clone())),
        index: Box::new(PirExpr::Var("i".to_owned(), Ty::Int)),
        ty: Ty::Int,
    };
    assert_eq!(bad_idx.emit_expr(&mut String::new(), &bad_base), None);

    bad_idx
        .proved_bounds
        .insert("missing_i".to_owned(), "xs".to_owned());
    let bad_i = PirExpr::Index {
        line: 1,
        base: Box::new(PirExpr::Var("xs".to_owned(), list_ty)),
        index: Box::new(PirExpr::Var("missing_i".to_owned(), Ty::Int)),
        ty: Ty::Int,
    };
    assert_eq!(bad_idx.emit_expr(&mut String::new(), &bad_i), None);
}

#[test]
fn print_and_assert_error_paths() {
    let f = make_fn("caller", vec![], Ty::Void, vec![]);
    let mut no_str = LlvmFnEmitter::new(&f, None, BTreeSet::new());
    let lit = PirPrintPart::Lit("a".into());
    assert_eq!(no_str.emit_print(&mut String::new(), &[lit]), None);
    let missing_var = PirExpr::Var("m".into(), Ty::Int);
    let expr_part = PirPrintPart::Expr(missing_var, Ty::Int);
    assert_eq!(no_str.emit_print(&mut String::new(), &[expr_part]), None);

    let msg = PirExpr::Text("e".into());
    let missing_cond = PirExpr::Var("m".into(), Ty::Bool);
    assert_eq!(
        no_str.emit_assert(&mut String::new(), &missing_cond, &msg),
        None
    );
    assert_eq!(
        no_str.emit_assert(&mut String::new(), &PirExpr::Int(1), &msg),
        None
    );
    assert_eq!(
        no_str.emit_assert(&mut String::new(), &PirExpr::Bool(true), &msg),
        None
    );
}

fn call_test_module() -> PirModule {
    let mut module = empty_module();
    let two_int = vec![("a", Ty::Int), ("b", Ty::Int)];
    module
        .functions
        .push(make_fn("first", two_int.clone(), Ty::Int, vec![]));
    module
        .functions
        .push(make_fn("second", two_int, Ty::Int, vec![]));
    module
        .functions
        .push(make_fn("noop", vec![], Ty::Void, vec![]));
    module
        .functions
        .push(make_fn("bad_param", vec![("s", Ty::Text)], Ty::Int, vec![]));
    module
        .functions
        .push(make_fn("bad_ret", vec![("a", Ty::Int)], Ty::Text, vec![]));
    module
}

#[test]
fn call_pow_and_void_dispatch() {
    let f = make_fn("caller", vec![], Ty::Void, vec![]);
    let module = call_test_module();
    let mut em = LlvmFnEmitter::new(&f, Some(&module), BTreeSet::new());

    let mut out = String::new();
    let pow_args = [PirExpr::Int(2), PirExpr::Int(3)];
    assert!(em.emit_call(&mut out, "pow", &pow_args, &Ty::Int).is_some());
    assert!(out.contains("call i64 @prpl_rt_pow_i64(i64 2, i64 3)"));

    let mut sec_out = String::new();
    let args_12 = [PirExpr::Int(1), PirExpr::Int(2)];
    assert!(
        em.emit_call(&mut sec_out, "second", &args_12, &Ty::Int)
            .is_some()
    );
    assert!(sec_out.contains("@prpl_llvm_second(i64 1, i64 2)"));
    assert!(!sec_out.contains("@prpl_llvm_first"));

    let mut void_out = String::new();
    assert_eq!(
        em.emit_call(&mut void_out, "noop", &[], &Ty::Void),
        Some((String::new(), "void"))
    );
    assert_eq!(void_out, "  call void @prpl_llvm_noop()\n");
}

#[test]
fn call_error_paths_return_none() {
    let f = make_fn("caller", vec![], Ty::Void, vec![]);
    let module = call_test_module();
    let args_12 = [PirExpr::Int(1), PirExpr::Int(2)];
    let mut em_none = LlvmFnEmitter::new(&f, None, BTreeSet::new());
    assert_eq!(
        em_none.emit_call(&mut String::new(), "first", &args_12, &Ty::Int),
        None
    );

    let mut em = LlvmFnEmitter::new(&f, Some(&module), BTreeSet::new());
    let cases: [(&str, Vec<PirExpr>, Ty); 7] = [
        ("pow", vec![PirExpr::Int(2)], Ty::Int),
        ("missing", vec![], Ty::Int),
        ("first", vec![PirExpr::Int(1)], Ty::Int),
        (
            "first",
            vec![PirExpr::Var("x".into(), Ty::Int), PirExpr::Int(2)],
            Ty::Int,
        ),
        ("first", vec![PirExpr::Float(1.0), PirExpr::Int(2)], Ty::Int),
        ("bad_param", vec![PirExpr::Int(1)], Ty::Int),
        ("bad_ret", vec![PirExpr::Int(1)], Ty::Text),
    ];
    for (callee, args, ret_ty) in cases {
        assert_eq!(
            em.emit_call(&mut String::new(), callee, &args, &ret_ty),
            None
        );
    }
}
