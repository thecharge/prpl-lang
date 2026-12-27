use super::*;

#[test]
fn rejected_bit_operations_and_void_arguments_have_safe_placeholders() {
    let sigs = BTreeMap::new();
    let mut ctx = test_context(&sigs);
    let env = BTreeMap::new();
    let mut allocs = false;
    assert_eq!(
        algo::check_method_call(&var("bits"), "missing", &[], &env, &sigs, &mut allocs),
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
    let fast = "prpl_uv_xs.data[prpl_uv_i]";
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
}
