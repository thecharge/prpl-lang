mod tracking;

use super::lists::check_assign_target;
use super::*;

fn mk_fn(name: &str, params: Vec<(&str, Ty)>, ret: Ty, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
    PirFn {
        name: name.to_owned(),
        params: params.into_iter().map(|(s, t)| (s.to_owned(), t)).collect(),
        ret,
        body,
        wait_kind: prpl_types::WaitKind::Sync,
        is_generator: false,
        has_quantity_signature: false,
        arrays: prpl_pir::array::ArraySignature::default(),
        is_isolated: false,
        is_gpu: false,
        is_decorator: false,
        is_checkpoint: false,
        has_rest_param: false,
        stage_name: None,
        span_name: None,
        decorators: Vec::new(),
        markers: prpl_pir::CompilerMarkers::default(),
        mut_params: vec![false; n],
        param_defaults: vec![None; n],
        param_setup_ends: vec![0; n],
    }
}

fn mk_mod(functions: Vec<PirFn>) -> PirModule {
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
        functions,
        main_stmts: Vec::new(),
        tests: Vec::new(),
        proves: Vec::new(),
        build_meta: prpl_pir::PirBuildMeta::default(),
    }
}

fn var(s: &str) -> PirExpr {
    PirExpr::Var(s.to_owned(), Ty::Int)
}

#[test]
fn test_uty_from_ty_all_variants() {
    assert_eq!(UTy::from_ty(&Ty::Int), Some(UTy::Int));
    assert_eq!(UTy::from_ty(&Ty::Float), Some(UTy::Float));
    assert_eq!(UTy::from_ty(&Ty::Bool), Some(UTy::Bool));
    assert_eq!(UTy::from_ty(&Ty::Text), Some(UTy::Text));
    assert_eq!(UTy::from_ty(&Ty::Void), Some(UTy::Void));
    assert_eq!(
        UTy::from_ty(&Ty::List(Box::new(Ty::Int))),
        Some(UTy::IntList)
    );
    assert_eq!(
        UTy::from_ty(&Ty::List(Box::new(Ty::Text))),
        Some(UTy::TextList)
    );
    assert_eq!(
        UTy::from_ty(&Ty::List(Box::new(Ty::Bool))),
        Some(UTy::BoolList)
    );
    assert_eq!(UTy::from_ty(&Ty::Unknown), None);
}

#[test]
fn only_plain_floats_use_the_scalar_bridge() {
    let mut quantity = mk_fn("distance", vec![("x", Ty::Float)], Ty::Float, vec![]);
    let mut scalar = quantity.clone();
    scalar.name = "scalar".into();
    quantity.has_quantity_signature = true;
    let module = mk_mod(vec![quantity, scalar]);
    let sigs = analyze_unboxed_fns(&module, &BTreeSet::new(), &BTreeMap::new());
    assert!(sigs.contains_key("scalar"));
    assert!(!sigs.contains_key("distance"));
}

#[test]
fn test_analyze_unboxed_eligibility_filters() {
    let ok_fn = mk_fn(
        "ok",
        vec![("x", Ty::Int)],
        Ty::Int,
        vec![PirStmt::Return(Some(var("x")))],
    );
    let mut gen_fn = ok_fn.clone();
    gen_fn.name = "gen".into();
    gen_fn.is_generator = true;
    let mut iso_fn = ok_fn.clone();
    iso_fn.name = "iso".into();
    iso_fn.is_isolated = true;
    let mut rest_fn = ok_fn.clone();
    rest_fn.name = "rest".into();
    rest_fn.has_rest_param = true;
    let mut dec_fn = ok_fn.clone();
    dec_fn.name = "dec".into();
    dec_fn.is_decorator = true;
    let mut chk_fn = ok_fn.clone();
    chk_fn.name = "chk".into();
    chk_fn.is_checkpoint = true;
    let void_param = mk_fn("vp", vec![("v", Ty::Void)], Ty::Int, vec![]);
    let ovl = mk_fn("ovl$1", vec![("x", Ty::Int)], Ty::Int, vec![]);

    let m = mk_mod(vec![
        ok_fn, gen_fn, iso_fn, rest_fn, dec_fn, chk_fn, void_param, ovl,
    ]);
    let mut overloaded = BTreeSet::new();
    overloaded.insert("ovl".to_owned());
    let sigs = analyze_unboxed_fns(&m, &overloaded, &BTreeMap::new());
    assert!(sigs.contains_key("ok"));
    for rejected in ["gen", "iso", "rest", "dec", "chk", "vp", "ovl$1"] {
        assert!(!sigs.contains_key(rejected), "{rejected} must be rejected");
    }
}

#[test]
fn test_check_assign_target_matrix() {
    let mut env = BTreeMap::new();
    env.insert("xs".to_owned(), UTy::IntList);
    env.insert("ts".to_owned(), UTy::TextList);
    env.insert("i".to_owned(), UTy::Int);
    env.insert("f".to_owned(), UTy::Float);
    let sigs = BTreeMap::new();
    let mut allocs = false;
    let idx_ok = PirExpr::Index {
        line: 1,
        base: Box::new(var("xs")),
        index: Box::new(var("i")),
        ty: Ty::Int,
    };
    assert!(check_assign_target(
        &idx_ok,
        AssignOp::Set,
        &PirExpr::Int(5),
        &env,
        &sigs,
        &BTreeMap::new(),
        &mut allocs
    ));
    assert!(check_assign_target(
        &idx_ok,
        AssignOp::Add,
        &PirExpr::Int(5),
        &env,
        &sigs,
        &BTreeMap::new(),
        &mut allocs
    ));
    assert!(!check_assign_target(
        &idx_ok,
        AssignOp::Div,
        &PirExpr::Int(5),
        &env,
        &sigs,
        &BTreeMap::new(),
        &mut allocs
    ));
    let bad_base = PirExpr::Index {
        line: 1,
        base: Box::new(var("ts")),
        index: Box::new(var("i")),
        ty: Ty::Text,
    };
    assert!(!check_assign_target(
        &bad_base,
        AssignOp::Set,
        &PirExpr::Int(5),
        &env,
        &sigs,
        &BTreeMap::new(),
        &mut allocs
    ));
    let bad_idx = PirExpr::Index {
        line: 1,
        base: Box::new(var("xs")),
        index: Box::new(var("f")),
        ty: Ty::Int,
    };
    assert!(!check_assign_target(
        &bad_idx,
        AssignOp::Set,
        &PirExpr::Int(5),
        &env,
        &sigs,
        &BTreeMap::new(),
        &mut allocs
    ));
    assert!(!check_assign_target(
        &idx_ok,
        AssignOp::Set,
        &var("f"),
        &env,
        &sigs,
        &BTreeMap::new(),
        &mut allocs
    ));
}

#[test]
#[allow(clippy::too_many_lines)]
fn test_check_stmt_let_and_assign() {
    let mut sigs = BTreeMap::new();
    sigs.insert(
        "vfn".to_owned(),
        UnboxedSig {
            params: vec![],
            mut_params: vec![],
            ret: UTy::Void,
            allocates_locals: false,
        },
    );
    let mut env = BTreeMap::from([
        ("a".to_owned(), UTy::Int),
        ("f".to_owned(), UTy::Float),
        ("b".to_owned(), UTy::Bool),
        ("xs".to_owned(), UTy::IntList),
    ]);
    let empty = BTreeMap::new();
    let mut allocs = false;
    let ok_let = PirStmt::Let {
        input: None,
        array: None,
        name: "k".into(),
        ty: Ty::Int,
        value: PirExpr::Int(1),
    };
    let bad_let = PirStmt::Let {
        input: None,
        array: None,
        name: "bad".into(),
        ty: Ty::Void,
        value: PirExpr::Call {
            line: 1,
            callee: "vfn".into(),
            args: vec![],
            ret_ty: Ty::Void,
        },
    };
    assert!(check_stmt(&ok_let, &mut env, &sigs, &empty, &mut allocs));
    assert!(!check_stmt(&bad_let, &mut env, &sigs, &empty, &mut allocs));

    let assign_cases = [
        ("a", AssignOp::Set, PirExpr::Int(2), true),
        ("a", AssignOp::Set, PirExpr::Float(1.0), false),
        ("a", AssignOp::Add, PirExpr::Int(1), true),
        ("b", AssignOp::Add, PirExpr::Bool(true), false),
        ("a", AssignOp::Add, PirExpr::Float(1.0), false),
        ("f", AssignOp::Div, PirExpr::Float(2.0), true),
        ("a", AssignOp::Div, PirExpr::Int(2), false),
        ("f", AssignOp::Div, PirExpr::Int(2), false),
    ];
    for (name, op, value, expect) in assign_cases {
        let st = PirStmt::Assign {
            ty: Ty::Unknown,
            line: 1,
            name: name.into(),
            op,
            value,
        };
        assert_eq!(
            check_stmt(&st, &mut env, &sigs, &empty, &mut allocs),
            expect
        );
    }
    let target_ok = PirStmt::AssignTarget {
        guard: None,
        contract: None,
        line: 1,
        target: PirExpr::Index {
            line: 1,
            base: Box::new(var("xs")),
            index: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
        },
        op: AssignOp::Set,
        value: PirExpr::Int(9),
    };
    assert!(check_stmt(
        &target_ok,
        &mut env,
        &sigs,
        &BTreeMap::new(),
        &mut allocs
    ));
}

#[test]
fn test_check_stmt_control_flow() {
    let sigs = BTreeMap::new();
    let mut env = BTreeMap::new();
    let mut allocs = false;
    let range = |start, end, body| PirStmt::ForRange {
        inclusive: false,
        var: "j".into(),
        start,
        end,
        body,
    };
    let cases = [
        (
            PirStmt::If {
                cond: PirExpr::Bool(true),
                then_body: vec![PirStmt::Stop],
                else_body: vec![PirStmt::Skip],
            },
            true,
        ),
        (
            PirStmt::If {
                cond: PirExpr::Int(1),
                then_body: vec![],
                else_body: vec![],
            },
            false,
        ),
        (
            range(PirExpr::Int(0), PirExpr::Int(3), vec![PirStmt::Skip]),
            true,
        ),
        (range(PirExpr::Float(0.0), PirExpr::Int(3), vec![]), false),
        (range(PirExpr::Int(0), PirExpr::Float(3.0), vec![]), false),
        (
            PirStmt::While {
                cond: PirExpr::Bool(false),
                body: vec![PirStmt::Stop],
            },
            true,
        ),
        (
            PirStmt::While {
                cond: PirExpr::Int(1),
                body: vec![],
            },
            false,
        ),
        (
            PirStmt::While {
                cond: PirExpr::Bool(true),
                body: vec![PirStmt::Expr(PirExpr::Null)],
            },
            false,
        ),
        (
            PirStmt::Forever {
                body: vec![PirStmt::Stop],
            },
            true,
        ),
        (PirStmt::Return(Some(PirExpr::Int(0))), true),
        (PirStmt::Expr(PirExpr::Int(0)), true),
    ];
    for (st, expect) in cases {
        assert_eq!(
            check_stmt(&st, &mut env, &sigs, &BTreeMap::new(), &mut allocs),
            expect
        );
    }
}

#[test]
fn test_check_binary_matrix() {
    let cases = [
        (BinOp::Add, UTy::Int, UTy::Float, None),
        (BinOp::Add, UTy::Int, UTy::Int, Some(UTy::Int)),
        (BinOp::Add, UTy::Bool, UTy::Bool, None),
        (BinOp::Div, UTy::Float, UTy::Float, Some(UTy::Float)),
        (BinOp::Div, UTy::Int, UTy::Int, None),
        (BinOp::Rem, UTy::Int, UTy::Int, Some(UTy::Int)),
        (BinOp::Rem, UTy::Float, UTy::Float, None),
        (BinOp::Eq, UTy::Text, UTy::Text, Some(UTy::Bool)),
        (BinOp::Eq, UTy::IntList, UTy::IntList, None),
        (BinOp::Lt, UTy::Float, UTy::Float, Some(UTy::Bool)),
        (BinOp::Lt, UTy::Bool, UTy::Bool, None),
        (BinOp::And, UTy::Bool, UTy::Bool, Some(UTy::Bool)),
        (BinOp::And, UTy::Int, UTy::Int, None),
    ];
    for (op, lt, rt, expect) in cases {
        assert_eq!(check_binary_ty(op, lt, rt), expect);
    }
}

#[test]
fn test_check_expr_matrix() {
    let env = BTreeMap::from([
        ("xs".to_owned(), UTy::IntList),
        ("ts".to_owned(), UTy::TextList),
        ("s".to_owned(), UTy::Text),
    ]);
    let sigs = BTreeMap::new();
    let mut allocs = false;
    let cases = [
        (PirExpr::Int(1), Some(UTy::Int)),
        (PirExpr::Float(1.0), Some(UTy::Float)),
        (PirExpr::Bool(true), Some(UTy::Bool)),
        (PirExpr::Text("a".into()), Some(UTy::Text)),
        (var("xs"), Some(UTy::IntList)),
        (
            PirExpr::Unary {
                line: 1,
                op: UnaryOp::Neg,
                expr: Box::new(PirExpr::Int(1)),
            },
            Some(UTy::Int),
        ),
        (
            PirExpr::Unary {
                line: 1,
                op: UnaryOp::Not,
                expr: Box::new(PirExpr::Bool(true)),
            },
            Some(UTy::Bool),
        ),
        (
            PirExpr::Index {
                line: 1,
                base: Box::new(var("xs")),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
            },
            Some(UTy::Int),
        ),
        (
            PirExpr::Index {
                line: 1,
                base: Box::new(var("ts")),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Text,
            },
            Some(UTy::Text),
        ),
        (
            PirExpr::Index {
                line: 1,
                base: Box::new(var("xs")),
                index: Box::new(PirExpr::Float(0.0)),
                ty: Ty::Int,
            },
            None,
        ),
        (
            PirExpr::Call {
                line: 1,
                callee: "len".into(),
                args: vec![var("xs")],
                ret_ty: Ty::Int,
            },
            Some(UTy::Int),
        ),
        (
            PirExpr::MethodCall {
                line: 1,
                receiver: Box::new(var("text")),
                method: "byte_len".into(),
                args: vec![var("s")],
                ret_ty: Ty::Int,
            },
            Some(UTy::Int),
        ),
    ];
    let empty = BTreeMap::new();
    for (e, expect) in cases {
        assert_eq!(check_expr(&e, &env, &sigs, &empty, &mut allocs), expect);
    }
}

#[test]
fn test_check_call_matrix() {
    let env = BTreeMap::from([("xs".to_owned(), UTy::IntList), ("s".to_owned(), UTy::Text)]);
    let sigs = BTreeMap::from([(
        "add1".to_owned(),
        UnboxedSig {
            params: vec![("x".into(), UTy::Int)],
            mut_params: vec![false],
            ret: UTy::Int,
            allocates_locals: false,
        },
    )]);
    let mut allocs = false;
    let cases: [(&str, Vec<PirExpr>, Option<UTy>); 15] = [
        ("len", vec![var("xs")], Some(UTy::Int)),
        ("len", vec![PirExpr::Int(1)], None),
        ("len", vec![], None),
        (
            "div",
            vec![PirExpr::Int(4), PirExpr::Int(2)],
            Some(UTy::Int),
        ),
        ("div", vec![PirExpr::Int(4)], None),
        ("int", vec![PirExpr::Float(1.5)], Some(UTy::Int)),
        ("int", vec![PirExpr::Bool(true)], None),
        ("int", vec![], None),
        ("float", vec![PirExpr::Int(1)], Some(UTy::Float)),
        ("float", vec![PirExpr::Bool(true)], None),
        ("float", vec![], None),
        (
            "fill",
            vec![PirExpr::Int(3), PirExpr::Int(0)],
            Some(UTy::IntList),
        ),
        ("fill", vec![PirExpr::Int(3)], None),
        ("add1", vec![PirExpr::Int(1)], Some(UTy::Int)),
        ("add1", vec![PirExpr::Float(1.0)], None),
    ];
    for (callee, args, expect) in cases {
        assert_eq!(
            check_call(callee, &args, &env, &sigs, &BTreeMap::new(), &mut allocs),
            expect
        );
    }
    assert_eq!(
        check_call("add1", &[], &env, &sigs, &BTreeMap::new(), &mut allocs),
        None
    );
    assert!(allocs);
}

#[test]
fn test_check_method_call_matrix() {
    let env = BTreeMap::from([("s".to_owned(), UTy::Text)]);
    let sigs = BTreeMap::new();
    let mut allocs = false;
    let cases: [(&str, &str, Vec<PirExpr>, Option<UTy>); 8] = [
        ("text", "byte_len", vec![var("s")], Some(UTy::Int)),
        ("text", "byte_len", vec![PirExpr::Int(0)], None),
        (
            "text",
            "byte_at",
            vec![var("s"), PirExpr::Int(0)],
            Some(UTy::Int),
        ),
        ("text", "byte_at", vec![var("s")], None),
        (
            "bits",
            "and",
            vec![PirExpr::Int(1), PirExpr::Int(2)],
            Some(UTy::Int),
        ),
        ("bits", "and", vec![PirExpr::Int(1)], None),
        ("bits", "not", vec![PirExpr::Int(1)], Some(UTy::Int)),
        ("bits", "not", vec![PirExpr::Bool(true)], None),
    ];
    for (m, f, args, expect) in cases {
        assert_eq!(
            algo::check_method_call(
                &var(m),
                f,
                &args,
                &env,
                &sigs,
                &BTreeMap::new(),
                &mut allocs,
            ),
            expect
        );
    }
}

#[test]
fn test_emit_boxed_bridge_cmark_cases() {
    let cases = [
        (vec![("ts".into(), UTy::TextList)], UTy::Text, false),
        (vec![("xs".into(), UTy::IntList)], UTy::Int, true),
        (vec![("x".into(), UTy::Int)], UTy::Int, false),
    ];
    for (params, ret, expect_cmark) in cases {
        let mut_params = vec![false; params.len()];
        let sig = UnboxedSig {
            params,
            mut_params,
            ret,
            allocates_locals: false,
        };
        let mut out = String::new();
        emit_boxed_bridge(&mut out, "f", &sig, false);
        assert_eq!(out.contains("prpl_arena_mark_t _cmark"), expect_cmark);
    }
}

fn statements_with_branches() -> Vec<PirStmt> {
    vec![
        PirStmt::Let {
            input: None,
            array: None,
            name: "k".into(),
            ty: Ty::Float,
            value: PirExpr::Float(2.5),
        },
        PirStmt::Assign {
            ty: Ty::Float,
            line: 1,
            name: "k".into(),
            op: AssignOp::Add,
            value: PirExpr::Float(1.0),
        },
        PirStmt::AssignTarget {
            guard: None,
            contract: None,
            line: 1,
            target: PirExpr::Index {
                line: 1,
                base: Box::new(var("xs")),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
            },
            op: AssignOp::Set,
            value: PirExpr::Unary {
                line: 1,
                op: UnaryOp::Neg,
                expr: Box::new(PirExpr::Int(3)),
            },
        },
        PirStmt::If {
            cond: PirExpr::Binary {
                op: BinOp::Eq,
                left: Box::new(var("s")),
                right: Box::new(PirExpr::Text("x".into())),
                ty: Ty::Bool,
                line: 1,
            },
            then_body: vec![PirStmt::Expr(PirExpr::Binary {
                op: BinOp::Ne,
                left: Box::new(var("s")),
                right: Box::new(PirExpr::Text("y".into())),
                ty: Ty::Bool,
                line: 1,
            })],
            else_body: vec![PirStmt::Expr(PirExpr::Bool(false))],
        },
        PirStmt::If {
            cond: PirExpr::Binary {
                op: BinOp::Eq,
                left: Box::new(PirExpr::Int(1)),
                right: Box::new(PirExpr::Int(1)),
                ty: Ty::Bool,
                line: 1,
            },
            then_body: vec![PirStmt::Skip],
            else_body: vec![],
        },
    ]
}

fn test_context(sigs: &BTreeMap<String, UnboxedSig>) -> UEmitCtx<'_> {
    static NO_CONSTS: std::sync::LazyLock<BTreeMap<String, consts::ModuleConst>> =
        std::sync::LazyLock::new(BTreeMap::new);
    UEmitCtx {
        sigs,
        module_consts: &NO_CONSTS,
        ret: UTy::Int,
        has_mark: false,
        has_cd: true,
        mut_scalars: Vec::new(),
        tmp_id: 0,
        declarations: String::new(),
        mutated: BTreeSet::new(),
        const_lens: BTreeMap::new(),
        sym_lens: BTreeMap::new(),
        sym_loop_vars: BTreeMap::new(),
        pco_bounds: BTreeMap::new(),
        restrict_vecs: BTreeSet::new(),
        var_bounds: BTreeMap::new(),
    }
}

#[test]
fn test_emit_stmts_and_indent_exact() {
    let mut env = BTreeMap::from([("s".to_owned(), UTy::Text), ("xs".to_owned(), UTy::IntList)]);
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    assert_eq!(ctx.fresh("t"), "_t1");
    assert_eq!(ctx.fresh("t"), "_t2");

    let mut out = String::new();
    ctx.emit_block(&mut out, &statements_with_branches(), &mut env, 1);
    for needle in [
        "    double prpl_uv_k = 2.5;",
        "    prpl_uv_k += 1.0;",
        "    { int64_t at = pv_resolve_idx(INT64_C(0), prpl_uv_xs.len, 1); if (at >= 0) prpl_uv_xs.data[at] = prpl_neg_i64(INT64_C(3), 1); }",
        "memcmp(_left3.ptr, _right4.ptr",
        "        (void)((!(_left5 = prpl_uv_s",
        "    } else {\n        (void)(false);",
        "if ((bool)(((INT64_C(1)) == (INT64_C(1))))) {\n        continue;\n    }",
    ] {
        assert!(out.contains(needle), "missing `{needle}` in:\n{out}");
    }
}

#[test]
fn test_emit_loops_indent_exact() {
    let mut env = BTreeMap::new();
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let mut out = String::new();
    let loops = vec![
        PirStmt::ForRange {
            inclusive: false,
            var: "j".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(2),
            body: vec![PirStmt::Skip],
        },
        PirStmt::While {
            cond: PirExpr::Bool(false),
            body: vec![PirStmt::Stop],
        },
        PirStmt::Forever {
            body: vec![PirStmt::Stop],
        },
    ];
    ctx.emit_block(&mut out, &loops, &mut env, 1);
    for needle in [
        "for (int64_t prpl_first_prpl_uv_j = INT64_C(0), prpl_last_prpl_uv_j = INT64_C(2), prpl_uv_j = prpl_first_prpl_uv_j; prpl_uv_j < prpl_last_prpl_uv_j; ++prpl_uv_j) {\n        continue;",
        "while ((bool)(false)) {\n        break;",
        "for (;;) {\n        break;",
    ] {
        assert!(out.contains(needle), "missing `{needle}` in:\n{out}");
    }
}

#[test]
fn test_emit_index_and_methods_exact() {
    let env = BTreeMap::from([
        ("s".to_owned(), UTy::Text),
        ("xs".to_owned(), UTy::IntList),
        ("ts".to_owned(), UTy::TextList),
    ]);
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let text_idx = PirExpr::Index {
        line: 1,
        base: Box::new(var("ts")),
        index: Box::new(PirExpr::Int(0)),
        ty: Ty::Text,
    };
    assert_eq!(ctx.emit_expr(&text_idx, &env).1, UTy::Text);
    let int_idx = PirExpr::Index {
        line: 1,
        base: Box::new(var("xs")),
        index: Box::new(PirExpr::Int(0)),
        ty: Ty::Int,
    };
    assert_eq!(ctx.emit_expr(&int_idx, &env).1, UTy::Int);

    // A zero divisor must reach the runtime fault handler even for a known numerator.
    let (remainder, ty) = lists::emit_binary_expr(
        &mut ctx,
        BinOp::Rem,
        &PirExpr::Int(7),
        &PirExpr::Int(0),
        19,
        &env,
    );
    assert_eq!(ty, UTy::Int);
    assert!(remainder.starts_with("prpl_rem_i64("), "{remainder}");
    assert!(remainder.ends_with(", 19)"), "{remainder}");

    let method_checks = [
        ("text", "byte_len", vec![var("s")], ".len"),
        (
            "text",
            "byte_at",
            vec![var("s"), PirExpr::Int(0)],
            "prpl_utext_byte_at(",
        ),
        ("bits", "and", vec![PirExpr::Int(1), PirExpr::Int(2)], "&"),
        ("bits", "or", vec![PirExpr::Int(1), PirExpr::Int(2)], "|"),
        ("bits", "xor", vec![PirExpr::Int(1), PirExpr::Int(2)], "^"),
        ("bits", "not", vec![PirExpr::Int(1)], "~"),
        ("bits", "shl", vec![PirExpr::Int(1), PirExpr::Int(2)], "<<"),
        ("bits", "shr", vec![PirExpr::Int(8), PirExpr::Int(1)], ">>"),
        (
            "bits",
            "wrap_add",
            vec![PirExpr::Int(1), PirExpr::Int(2)],
            "+",
        ),
        (
            "bits",
            "wrap_sub",
            vec![PirExpr::Int(1), PirExpr::Int(2)],
            "-",
        ),
        (
            "bits",
            "wrap_mul",
            vec![PirExpr::Int(2), PirExpr::Int(3)],
            "*",
        ),
    ];
    for (m, f, args, needle) in method_checks {
        let call = PirExpr::MethodCall {
            line: 1,
            receiver: Box::new(var(m)),
            method: f.into(),
            args,
            ret_ty: Ty::Int,
        };
        let (code, _) = ctx.emit_expr(&call, &env);
        assert!(code.contains(needle), "{m}.{f} missing {needle}: {code}");
    }
}

#[test]
fn print_specialization_supports_interpolated_scalars_and_rejects_empty_or_null() {
    use prpl_pir::PirPrintPart;
    let n = PirPrintPart::Expr(PirExpr::Int(7), Ty::Int);
    let flag = PirPrintPart::Expr(PirExpr::Bool(false), Ty::Bool);
    let bad = PirPrintPart::Expr(PirExpr::Null, Ty::Unknown);
    for (parts, allowed) in [
        (vec![n.clone()], true),
        (vec![n.clone(), n], true),
        (vec![flag], true),
        (vec![PirPrintPart::Lit("notice".into())], true),
        (vec![bad], false),
        (vec![], false),
    ] {
        let print = PirStmt::Print(parts);
        for body in [
            PirStmt::If {
                cond: PirExpr::Bool(false),
                then_body: vec![],
                else_body: vec![print.clone()],
            },
            PirStmt::ForRange {
                inclusive: false,
                var: "i".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(1),
                body: vec![print.clone()],
            },
        ] {
            let function = mk_fn("show", vec![], Ty::Void, vec![body]);
            let signatures =
                analyze_unboxed_fns(&mk_mod(vec![function]), &BTreeSet::new(), &BTreeMap::new());
            assert_eq!(signatures.contains_key("show"), allowed, "{print:?}");
        }
    }
}

#[test]
fn bitwise_infix_and_complement_stay_unboxed() {
    use prpl_syntax::bitwise::BitOp;
    let ops = [
        (BitOp::And, "PRPL_AND"),
        (BitOp::Or, "PRPL_OR"),
        (BitOp::Xor, "PRPL_XOR"),
        (BitOp::Shl, "PRPL_SHL"),
        (BitOp::Shr, "PRPL_SHR"),
        (BitOp::Ushr, "PRPL_USHR"),
    ];
    for (op, symbol) in ops {
        assert_eq!(
            check_binary_ty(BinOp::Bit(op), UTy::Int, UTy::Int),
            Some(UTy::Int)
        );
        assert_eq!(
            check_binary_ty(BinOp::Bit(op), UTy::Float, UTy::Float),
            None
        );
        let body = vec![PirStmt::Return(Some(PirExpr::Binary {
            op: BinOp::Bit(op),
            left: Box::new(PirExpr::Unary {
                op: UnaryOp::Complement,
                expr: Box::new(var("a")),
                line: 1,
            }),
            right: Box::new(var("b")),
            ty: Ty::Int,
            line: 1,
        }))];
        let f = mk_fn("mix", vec![("a", Ty::Int), ("b", Ty::Int)], Ty::Int, body);
        let m = mk_mod(vec![f.clone()]);
        let sigs = analyze_unboxed_fns(&m, &BTreeSet::new(), &BTreeMap::new());
        assert!(sigs.contains_key("mix"), "{op:?} must stay unboxed");
        let mut out = String::new();
        emit_native_body(&mut out, &f, &sigs["mix"], &sigs, &BTreeMap::new(), false);
        assert!(out.contains("prpl_ufn_mix"), "{out}");
        assert!(out.contains("prpl_pattern(~(uint64_t)"), "{out}");
        assert!(out.contains(symbol), "missing {symbol}: {out}");
    }
}

#[test]
fn alpha86_bounds_helpers_kill_mutants() {
    let sym = PirExpr::Call {
        callee: "fill".into(),
        args: vec![var("n"), PirExpr::Int(0)],
        ret_ty: Ty::List(Box::new(Ty::Int)),
        line: 1,
    };
    assert_eq!(bounds::fill_sym_len(&sym).as_deref(), Some("n"));
    let not_fill = PirExpr::Call {
        callee: "other".into(),
        args: vec![var("n"), PirExpr::Int(0)],
        ret_ty: Ty::List(Box::new(Ty::Int)),
        line: 1,
    };
    assert_eq!(bounds::fill_sym_len(&not_fill), None);
    let one_arg = PirExpr::Call {
        callee: "fill".into(),
        args: vec![var("n")],
        ret_ty: Ty::List(Box::new(Ty::Int)),
        line: 1,
    };
    assert_eq!(bounds::fill_sym_len(&one_arg), None);

    let mut b = BTreeMap::new();
    b.insert("x".into(), (10_i64, 20_i64));
    b.insert("neg".into(), (-5_i64, 5_i64));
    b.insert("zero".into(), (0_i64, 4_i64));
    let div_e = PirExpr::Call {
        callee: "div".into(),
        args: vec![var("x"), PirExpr::Int(4)],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(bounds::expr_bounds(&div_e, &b), Some((2, 5)));
    let bad_div = PirExpr::Call {
        callee: "div".into(),
        args: vec![var("x")],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(bounds::expr_bounds(&bad_div, &b), None);
    let other_call = PirExpr::Call {
        callee: "foo".into(),
        args: vec![var("x"), PirExpr::Int(4)],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(bounds::expr_bounds(&other_call, &b), None);

    let shl_zero = PirExpr::MethodCall {
        receiver: Box::new(PirExpr::Var("bits".into(), Ty::Unknown)),
        method: "shl".into(),
        args: vec![var("zero"), PirExpr::Int(2)],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(bounds::expr_bounds(&shl_zero, &b), Some((0, 16)));
    let shl_neg = PirExpr::MethodCall {
        receiver: Box::new(PirExpr::Var("bits".into(), Ty::Unknown)),
        method: "shl".into(),
        args: vec![var("neg"), PirExpr::Int(2)],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(bounds::expr_bounds(&shl_neg, &b), None);
    let shl_oob = PirExpr::MethodCall {
        receiver: Box::new(PirExpr::Var("bits".into(), Ty::Unknown)),
        method: "shl".into(),
        args: vec![var("zero"), PirExpr::Int(63)],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(bounds::expr_bounds(&shl_oob, &b), None);
}
