use super::*;

#[test]
fn rejected_bit_operations_and_void_arguments_have_safe_placeholders() {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let env = BTreeMap::new();
    let mut allocs = false;
    assert_eq!(
        algo::check_method_call(
            &var("bits"),
            "missing",
            &[],
            &env,
            &sigs,
            &BTreeMap::new(),
            &mut allocs,
        ),
        None
    );
    assert_eq!(
        algo::emit_method_expr(&mut ctx, &var("bits"), "missing", &[], &env),
        ("INT64_C(0)".to_owned(), UTy::Int)
    );
    assert_eq!(algo::unbox_argument(UTy::Void, "unused"), "0");
}

#[test]
fn index_proofs_use_matching_lengths_and_pointer_ownership() {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let proven = |c: &UEmitCtx<'_>| c.is_index_proven_in_bounds(&var("xs"), &var("i"));
    assert!(!proven(&ctx));
    ctx.sym_lens.insert("xs".into(), "n".into());
    ctx.sym_loop_vars.insert("i".into(), "m".into());
    assert!(!proven(&ctx));
    ctx.sym_loop_vars.insert("i".into(), "n".into());
    assert!(proven(&ctx));
    assert_eq!(ctx.vec_data_ptr("xs"), "prpl_uv_xs.data");
    ctx.restrict_vecs.insert("xs".into());
    assert_eq!(ctx.vec_data_ptr("xs"), "prpl_ud_xs");
    assert_eq!(ctx.vec_data_ptr("ys"), "prpl_uv_ys.data");
}

fn fill(length: PirExpr, float: bool) -> PirExpr {
    let (value, ty) = if float {
        (PirExpr::Float(1.), Ty::Float)
    } else {
        (PirExpr::Int(1), Ty::Int)
    };
    PirExpr::Call {
        line: 1,
        callee: "fill".into(),
        args: vec![length, value],
        ret_ty: Ty::List(Box::new(ty)),
    }
}

#[test]
fn only_immutable_integer_fills_get_restrict_pointers() {
    let sigs = BTreeMap::new();
    for length in [var("n"), PirExpr::Int(3)] {
        for float in [true, false] {
            let mut ctx = test_context(&sigs);
            let mut out = String::new();
            let mut env = BTreeMap::from([("n".into(), UTy::Int)]);
            ctx.emit_let(&mut out, "", "xs", &fill(length.clone(), float), &mut env);
            assert_eq!(ctx.restrict_vecs.contains("xs"), !float);
            assert_eq!(out.contains("restrict prpl_ud_xs"), !float);
            if matches!(length, PirExpr::Int(_)) {
                assert_eq!(ctx.const_lens["xs"], 3);
            } else {
                assert_eq!(ctx.sym_lens["xs"], "n");
            }
        }
    }
}

#[test]
fn mutable_bindings_cannot_supply_a_constant_proof() {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let mut out = String::new();
    let mut env = BTreeMap::from([("n".into(), UTy::Int)]);
    ctx.mutated.extend(["n".into(), "xs".into()]);
    ctx.emit_let(&mut out, "", "xs", &fill(PirExpr::Int(4), false), &mut env);
    ctx.emit_let(&mut out, "", "ys", &fill(var("n"), false), &mut env);
    ctx.emit_let(&mut out, "", "n", &PirExpr::Int(5), &mut env);
    assert!(ctx.const_lens.is_empty() && ctx.sym_lens.is_empty());
    assert!(ctx.var_bounds.is_empty() && ctx.restrict_vecs.is_empty());
    ctx.emit_let(&mut out, "", "z", &PirExpr::Int(7), &mut env);
    assert_eq!(ctx.var_bounds["z"], (7, 7));
}

fn loop_access(start: i64, end: &PirExpr, inclusive: bool, mutable: bool, shadow: bool) -> String {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let mut out = String::new();
    let mut env = BTreeMap::from([("n".into(), UTy::Int), ("xs".into(), UTy::IntList)]);
    let body = [PirStmt::Return(Some(PirExpr::Index {
        line: 1,
        base: Box::new(var("xs")),
        index: Box::new(var("i")),
        ty: Ty::Int,
    }))];
    ctx.sym_lens.insert("xs".into(), "n".into());
    if mutable {
        ctx.mutated.insert("n".into());
    }
    if shadow {
        env.insert("i".into(), UTy::Bool);
        ctx.sym_loop_vars.insert("i".into(), "outer".into());
        ctx.var_bounds.insert("i".into(), (8, 9));
    }
    let previous = (
        env.clone(),
        ctx.var_bounds.clone(),
        ctx.sym_loop_vars.clone(),
    );
    ctx.emit_for_range(
        &mut out,
        "i",
        (&PirExpr::Int(start), end, inclusive),
        &body,
        &mut env,
        1,
    );
    assert_eq!((env, ctx.var_bounds, ctx.sym_loop_vars), previous);
    out
}

#[test]
fn symbolic_loop_bounds_are_scoped_and_exclusive() {
    let fast = "prpl_uvec_i64_get(prpl_uv_xs, prpl_uv_i)";
    for shadow in [true, false] {
        assert!(loop_access(0, &var("n"), false, false, shadow).contains(fast));
        for (start, end, inclusive, mutable) in [
            (0, var("n"), true, false),
            (1, var("n"), false, false),
            (0, var("n"), false, true),
            (0, PirExpr::Int(4), false, false),
        ] {
            let out = loop_access(start, &end, inclusive, mutable, shadow);
            assert!(!out.contains(fast), "{out}");
            assert!(out.contains("prpl_uv_xs, prpl_uv_i, 1"), "{out}");
        }
    }
    // Empty exclusive range 0..0 must not record inverted bounds (0, -1) that elide checks.
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let mut out = String::new();
    let mut env = BTreeMap::from([("xs".into(), UTy::IntList)]);
    ctx.const_lens.insert("xs".into(), 4);
    let body = [PirStmt::Return(Some(PirExpr::Index {
        line: 1,
        base: Box::new(var("xs")),
        index: Box::new(var("i")),
        ty: Ty::Int,
    }))];
    ctx.emit_for_range(
        &mut out,
        "i",
        (&PirExpr::Int(0), &PirExpr::Int(0), false),
        &body,
        &mut env,
        1,
    );
    assert!(!out.contains(fast), "{out}");

    // Negative-start constant loop must not record var_bounds for the loop variable.
    let mut neg_out = String::new();
    let neg_body = [PirStmt::Return(Some(PirExpr::Binary {
        op: BinOp::Rem,
        left: Box::new(PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(var("i")),
            right: Box::new(PirExpr::Int(5)),
            ty: Ty::Int,
            line: 2,
        }),
        right: Box::new(PirExpr::Int(3)),
        ty: Ty::Int,
        line: 2,
    }))];
    ctx.emit_for_range(
        &mut neg_out,
        "i",
        (&PirExpr::Int(-2), &PirExpr::Int(4), false),
        &neg_body,
        &mut env,
        1,
    );
    assert!(!neg_out.contains("uint64_t"), "{neg_out}");

    // Float left operand with positive var_bounds must not use unsigned integer remainder.
    ctx.var_bounds.insert("fx".into(), (0, 10));
    env.insert("fx".into(), UTy::Float);
    let float_rem = PirExpr::Binary {
        op: BinOp::Rem,
        left: Box::new(PirExpr::Var("fx".into(), Ty::Float)),
        right: Box::new(PirExpr::Int(3)),
        ty: Ty::Float,
        line: 6,
    };
    let rejected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ctx.emit_expr(&float_rem, &env)
    }));
    assert!(rejected.is_err());
}

#[test]
fn signed_remainders_survive_local_reassignment() {
    let source = |mutable: bool| {
        let mut body = vec![PirStmt::Let {
            input: None,
            array: None,
            name: "x".into(),
            ty: Ty::Int,
            value: PirExpr::Int(7),
        }];
        if mutable {
            body.push(PirStmt::Assign {
                name: "x".into(),
                ty: Ty::Int,
                op: AssignOp::Set,
                value: PirExpr::Int(-7),
                line: 4,
            });
        }
        body.push(PirStmt::Return(Some(PirExpr::Binary {
            op: BinOp::Rem,
            left: Box::new(var("x")),
            right: Box::new(PirExpr::Int(3)),
            ty: Ty::Int,
            line: 5,
        })));
        let f = mk_fn("remainder", vec![], Ty::Int, body);
        let sig = candidate_signature(&f, &BTreeSet::new()).unwrap();
        let mut out = String::new();
        emit_native_body(
            &mut out,
            &f,
            &sig,
            &BTreeMap::new(),
            &BTreeMap::new(),
            false,
        );
        out
    };
    assert!(source(false).contains("% UINT64_C(3)"));
    assert!(source(true).contains("prpl_rem_i64(prpl_uv_x, INT64_C(3), 5)"));

    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let env = BTreeMap::from([("x".into(), UTy::Int)]);
    for lower in [-1, 0] {
        ctx.var_bounds.insert("x".into(), (lower, 4));
        let (expr, ty) = ctx.emit_binary_expr(BinOp::Rem, &var("x"), &PirExpr::Int(3), 6, &env);
        assert_eq!(ty, UTy::Int);
        assert_eq!(expr.contains("prpl_rem_i64("), lower < 0);
        assert_eq!(expr.contains("% UINT64_C(3)"), lower >= 0);
    }
}

#[test]
fn scalar_reference_calls_take_only_the_mutable_address() {
    let sig = UnboxedSig {
        params: vec![("delta".into(), UTy::Int), ("total".into(), UTy::Int)],
        mut_params: vec![false, true],
        ret: UTy::Int,
        allocates_locals: false,
    };
    let sigs = BTreeMap::from([("bump".into(), sig)]);
    let mut ctx = test_context(&sigs);
    let env = BTreeMap::from([("x".into(), UTy::Int), ("y".into(), UTy::Int)]);
    assert_eq!(
        ctx.emit_call_expr("bump", &[var("x"), var("y")], &env, 1),
        ("prpl_ufn_bump(prpl_uv_x, &prpl_uv_y)".to_owned(), UTy::Int)
    );
}

#[test]
fn direct_stores_stop_at_the_last_proven_integer_index() {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let env = BTreeMap::from([("xs".into(), UTy::IntList), ("i".into(), UTy::Int)]);
    ctx.const_lens.insert("xs".into(), 4);
    let target = PirExpr::Index {
        base: Box::new(var("xs")),
        index: Box::new(var("i")),
        ty: Ty::Int,
        line: 42,
    };
    for (hi, fast) in [(3, true), (4, false)] {
        ctx.var_bounds.insert("i".into(), (0, hi));
        let mut out = String::new();
        lists::emit_index_assignment(
            &mut ctx,
            &mut out,
            "",
            &target,
            AssignOp::Set,
            &PirExpr::Int(9),
            &env,
        );
        assert_eq!(
            out.contains("prpl_uv_xs.data[prpl_uv_i] = INT64_C(9);"),
            fast
        );
        assert_eq!(
            out.contains("pv_resolve_idx(prpl_uv_i, prpl_uv_xs.len, 42)"),
            !fast
        );
    }
    // Generation-tagged booleans require the accessor, even for an in-range index.
    let flags = BTreeMap::from([("xs".into(), UTy::BoolList)]);
    let read = lists::emit_index_expr(&mut ctx, &var("xs"), &PirExpr::Int(0), 11, &flags);
    assert_eq!(
        read,
        (
            "prpl_uvec_bool_at(prpl_uv_xs, INT64_C(0), 11)".into(),
            UTy::Bool
        )
    );
}

#[test]
fn only_nonempty_nonnegative_integer_ranges_prove_index_safety() {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let mut env = BTreeMap::from([("xs".into(), UTy::IntList)]);
    ctx.const_lens.insert("xs".into(), 4);
    let body = [PirStmt::Return(Some(PirExpr::Index {
        line: 6,
        base: Box::new(var("xs")),
        index: Box::new(var("i")),
        ty: Ty::Int,
    }))];
    for (lo, hi, inclusive, fast) in [
        (0, 4, false, true),
        (0, 4, true, false),
        (3, 3, true, true),
        (3, 2, true, false),
        (-1, 2, false, false),
    ] {
        let mut out = String::new();
        ctx.emit_for_range(
            &mut out,
            "i",
            (&PirExpr::Int(lo), &PirExpr::Int(hi), inclusive),
            &body,
            &mut env,
            1,
        );
        assert_eq!(
            out.contains("prpl_uvec_i64_get(prpl_uv_xs, prpl_uv_i)"),
            fast,
            "{out}"
        );
        assert_eq!(out.contains("prpl_uvec_i64_at("), !fast, "{out}");
        assert!(!ctx.var_bounds.contains_key("i"));
    }
}

#[test]
fn typed_search_pairs_use_the_matching_native_kernel() {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let mut allocates = false;
    for method in ["binary", "lower_bound", "upper_bound", "interp"] {
        for (ty, needle, suffix) in [
            (UTy::IntList, UTy::Int, "i64"),
            (UTy::FloatList, UTy::Float, "f64"),
        ] {
            let env = BTreeMap::from([("xs".into(), ty), ("key".into(), needle)]);
            let args = [var("xs"), var("key")];
            let search = var("search");
            assert_eq!(
                algo::check_method_call(
                    &search,
                    method,
                    &args,
                    &env,
                    &sigs,
                    &BTreeMap::new(),
                    &mut allocates,
                ),
                Some(UTy::Int)
            );
            assert_eq!(
                algo::emit_method_expr(&mut ctx, &search, method, &args, &env),
                (
                    format!("prpl_usearch_{method}_{suffix}(prpl_uv_xs, prpl_uv_key)"),
                    UTy::Int
                )
            );
            let bad = [var("xs"), PirExpr::Bool(true)];
            assert_eq!(
                algo::check_method_call(
                    &search,
                    method,
                    &bad,
                    &env,
                    &sigs,
                    &BTreeMap::new(),
                    &mut allocates,
                ),
                None
            );
            assert!(!allocates);
        }
    }
}
