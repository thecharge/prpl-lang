//! Pure unit tests for module-level named constant collection, evaluation, and emission.

use super::*;
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_syntax::bitwise::BitOp;
use prpl_types::Ty;

fn let_stmt(name: &str, value: PirExpr) -> PirStmt {
    PirStmt::Let {
        input: None,
        array: None,
        name: name.to_owned(),
        ty: Ty::Unknown,
        value,
    }
}

fn empty_module(main_stmts: Vec<PirStmt>, functions: Vec<PirFn>) -> PirModule {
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
        main_stmts,
        tests: Vec::new(),
        proves: Vec::new(),
        build_meta: prpl_pir::PirBuildMeta::default(),
    }
}

fn simple_fn(
    name: &str,
    params: Vec<(&str, Ty)>,
    mut_params: Vec<bool>,
    body: Vec<PirStmt>,
) -> PirFn {
    let n = params.len();
    PirFn {
        name: name.to_owned(),
        params: params.into_iter().map(|(s, t)| (s.to_owned(), t)).collect(),
        ret: Ty::Int,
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
        mut_params,
        param_defaults: vec![None; n],
        param_setup_ends: vec![0; n],
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn eval_unary_and_int_const_ops() {
    let unary_cases = [
        (
            UnaryOp::Neg,
            ModuleConst::Int(7),
            Some(ModuleConst::Int(-7)),
        ),
        (UnaryOp::Neg, ModuleConst::Int(i64::MIN), None),
        (
            UnaryOp::Complement,
            ModuleConst::Int(0),
            Some(ModuleConst::Int(-1)),
        ),
        (
            UnaryOp::Neg,
            ModuleConst::Float(1.5),
            Some(ModuleConst::Float(-1.5)),
        ),
        (UnaryOp::Neg, ModuleConst::Float(f64::INFINITY), None),
        (
            UnaryOp::Not,
            ModuleConst::Bool(true),
            Some(ModuleConst::Bool(false)),
        ),
        (UnaryOp::Not, ModuleConst::Int(1), None),
    ];
    for (op, val, expect) in unary_cases {
        assert_eq!(eval_unary_const(op, val), expect);
    }
    let int_cases = [
        (BinOp::Add, 3, 4, Some(ModuleConst::Int(7))),
        (BinOp::Add, i64::MAX, 1, None),
        (BinOp::Sub, 10, 3, Some(ModuleConst::Int(7))),
        (BinOp::Sub, i64::MIN, 1, None),
        (BinOp::Mul, 6, 7, Some(ModuleConst::Int(42))),
        (BinOp::Mul, i64::MAX, 2, None),
        (BinOp::Rem, 10, 3, Some(ModuleConst::Int(1))),
        (BinOp::Rem, 10, 0, None),
        (BinOp::Pow, 2, 10, Some(ModuleConst::Int(1024))),
        (BinOp::Pow, 2, -1, None),
        (BinOp::Pow, 2, 63, None),
        (
            BinOp::Bit(BitOp::And),
            0b1101,
            0b1011,
            Some(ModuleConst::Int(0b1001)),
        ),
        (
            BinOp::Bit(BitOp::Or),
            0b1100,
            0b0011,
            Some(ModuleConst::Int(0b1111)),
        ),
        (
            BinOp::Bit(BitOp::Xor),
            0b1100,
            0b1010,
            Some(ModuleConst::Int(0b0110)),
        ),
        (BinOp::Bit(BitOp::Shl), 1, 4, Some(ModuleConst::Int(16))),
        (BinOp::Bit(BitOp::Shl), 1, 64, None),
        (BinOp::Bit(BitOp::Shl), 1, -1, None),
        (BinOp::Bit(BitOp::Shr), -16, 2, Some(ModuleConst::Int(-4))),
        (BinOp::Bit(BitOp::Shr), 16, 64, None),
        (BinOp::Bit(BitOp::Ushr), -1, 60, Some(ModuleConst::Int(15))),
        (BinOp::Bit(BitOp::Ushr), 1, -1, None),
        (BinOp::Eq, 5, 5, Some(ModuleConst::Bool(true))),
        (BinOp::Eq, 5, 4, Some(ModuleConst::Bool(false))),
        (BinOp::Ne, 5, 4, Some(ModuleConst::Bool(true))),
        (BinOp::Ne, 5, 5, Some(ModuleConst::Bool(false))),
        (BinOp::Lt, 3, 4, Some(ModuleConst::Bool(true))),
        (BinOp::Lt, 4, 4, Some(ModuleConst::Bool(false))),
        (BinOp::Le, 4, 4, Some(ModuleConst::Bool(true))),
        (BinOp::Le, 5, 4, Some(ModuleConst::Bool(false))),
        (BinOp::Gt, 5, 4, Some(ModuleConst::Bool(true))),
        (BinOp::Gt, 4, 4, Some(ModuleConst::Bool(false))),
        (BinOp::Ge, 4, 4, Some(ModuleConst::Bool(true))),
        (BinOp::Ge, 3, 4, Some(ModuleConst::Bool(false))),
        (BinOp::Div, 4, 2, None),
    ];
    for (op, l, r, expect) in int_cases {
        assert_eq!(eval_int_bin(op, l, r), expect);
    }
}

#[test]
fn eval_float_and_bool_const_ops() {
    let float_cases = [
        (BinOp::Add, 1.5, 2.5, Some(ModuleConst::Float(4.0))),
        (BinOp::Sub, 5.0, 2.5, Some(ModuleConst::Float(2.5))),
        (BinOp::Mul, 2.0, 3.5, Some(ModuleConst::Float(7.0))),
        (BinOp::Div, 5.0, 2.0, Some(ModuleConst::Float(2.5))),
        (BinOp::Div, 1.0, 0.0, None),
        (BinOp::Eq, 1.0, 1.0, Some(ModuleConst::Bool(true))),
        (BinOp::Eq, 1.0, 2.0, Some(ModuleConst::Bool(false))),
        (BinOp::Ne, 1.0, 2.0, Some(ModuleConst::Bool(true))),
        (BinOp::Ne, 1.0, 1.0, Some(ModuleConst::Bool(false))),
        (BinOp::Lt, 1.0, 2.0, Some(ModuleConst::Bool(true))),
        (BinOp::Lt, 2.0, 2.0, Some(ModuleConst::Bool(false))),
        (BinOp::Le, 2.0, 2.0, Some(ModuleConst::Bool(true))),
        (BinOp::Le, 3.0, 2.0, Some(ModuleConst::Bool(false))),
        (BinOp::Gt, 3.0, 2.0, Some(ModuleConst::Bool(true))),
        (BinOp::Gt, 2.0, 2.0, Some(ModuleConst::Bool(false))),
        (BinOp::Ge, 2.0, 2.0, Some(ModuleConst::Bool(true))),
        (BinOp::Ge, 1.0, 2.0, Some(ModuleConst::Bool(false))),
        (BinOp::Rem, 3.0, 2.0, None),
    ];
    for (op, l, r, expect) in float_cases {
        assert_eq!(eval_float_bin(op, l, r), expect);
    }
    let bool_cases = [
        (
            BinOp::And,
            ModuleConst::Bool(true),
            ModuleConst::Bool(false),
            Some(ModuleConst::Bool(false)),
        ),
        (
            BinOp::Or,
            ModuleConst::Bool(false),
            ModuleConst::Bool(true),
            Some(ModuleConst::Bool(true)),
        ),
        (
            BinOp::Eq,
            ModuleConst::Bool(true),
            ModuleConst::Bool(true),
            Some(ModuleConst::Bool(true)),
        ),
        (
            BinOp::Eq,
            ModuleConst::Bool(true),
            ModuleConst::Bool(false),
            Some(ModuleConst::Bool(false)),
        ),
        (
            BinOp::Ne,
            ModuleConst::Bool(true),
            ModuleConst::Bool(false),
            Some(ModuleConst::Bool(true)),
        ),
        (
            BinOp::Ne,
            ModuleConst::Bool(true),
            ModuleConst::Bool(true),
            Some(ModuleConst::Bool(false)),
        ),
        (
            BinOp::Add,
            ModuleConst::Bool(true),
            ModuleConst::Bool(false),
            None,
        ),
        (
            BinOp::Add,
            ModuleConst::Int(1),
            ModuleConst::Float(1.0),
            None,
        ),
    ];
    for (op, l, r, expect) in bool_cases {
        assert_eq!(eval_binary_const(op, l, r), expect);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn collect_module_consts_excludes_mutated_rebound_and_mutable_arrays() {
    let mut_fn = simple_fn("mutator", vec![("x", Ty::Int)], vec![true], vec![]);
    let reader_fn = simple_fn(
        "reader",
        vec![("SHADOW", Ty::Int)],
        vec![false],
        vec![
            PirStmt::Assign {
                ty: Ty::Int,
                line: 1,
                name: "SHADOW".to_owned(),
                op: AssignOp::Add,
                value: PirExpr::Int(1),
            },
            PirStmt::Assign {
                ty: Ty::Int,
                line: 2,
                name: "MUT_IN_FN".to_owned(),
                op: AssignOp::Set,
                value: PirExpr::Int(9),
            },
        ],
    );
    let parsed = prpl_syntax::parse("let mut MUT_ARR: i8[2] = [1, 2]", "mut_arr.prpl");
    let checked = prpl_check::check_program(&parsed.program, "mut_arr.prpl");
    let mut_arr = prpl_pir::lower_program(&parsed.program, &checked)
        .main_stmts
        .into_iter()
        .next()
        .expect("mut_arr stmt");
    let main_stmts = vec![
        let_stmt("_", PirExpr::Int(0)),
        let_stmt("OK", PirExpr::Int(42)),
        let_stmt("SHADOW", PirExpr::Int(77)),
        let_stmt("MUT_IN_FN", PirExpr::Int(1)),
        let_stmt("PASSED_MUT", PirExpr::Int(2)),
        let_stmt("REBOUND", PirExpr::Int(3)),
        let_stmt("REBOUND", PirExpr::Int(4)),
        let_stmt(
            "IDX_MUT",
            PirExpr::List {
                items: vec![(false, PirExpr::Int(1)), (false, PirExpr::Int(2))],
                elem_ty: Ty::Int,
            },
        ),
        mut_arr,
        PirStmt::AssignTarget {
            guard: None,
            contract: None,
            line: 1,
            target: PirExpr::Index {
                base: Box::new(PirExpr::Var("IDX_MUT".to_owned(), Ty::Unknown)),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
                line: 1,
            },
            op: AssignOp::Set,
            value: PirExpr::Int(5),
        },
        PirStmt::Expr(PirExpr::Call {
            callee: "mutator".to_owned(),
            args: vec![PirExpr::Var("PASSED_MUT".to_owned(), Ty::Int)],
            ret_ty: Ty::Int,
            line: 1,
        }),
    ];
    let module = empty_module(main_stmts, vec![mut_fn, reader_fn]);
    let consts = collect_module_consts(&module);
    assert_eq!(consts.get("OK"), Some(&ModuleConst::Int(42)));
    assert_eq!(consts.get("SHADOW"), Some(&ModuleConst::Int(77)));
    for excluded in [
        "_",
        "MUT_IN_FN",
        "PASSED_MUT",
        "REBOUND",
        "IDX_MUT",
        "MUT_ARR",
    ] {
        assert!(
            !consts.contains_key(excluded),
            "{excluded} must be excluded"
        );
    }
}

#[test]
fn emit_rodata_and_extern_decls_format_all_table_types() {
    let mut consts = BTreeMap::new();
    consts.insert("B".to_owned(), ModuleConst::I8Table(vec![-128, 0, 127]));
    consts.insert("W".to_owned(), ModuleConst::I64Table(vec![i64::MIN, 500]));
    consts.insert("F".to_owned(), ModuleConst::F64Table(vec![1.5, -2.25]));
    consts.insert("S".to_owned(), ModuleConst::Int(9));
    let used: BTreeSet<String> = ["B", "W", "F", "S"]
        .into_iter()
        .map(str::to_owned)
        .collect();

    let mut internal = String::new();
    emit_rodata_decls(&mut internal, &consts, &used, false);
    assert!(internal.contains("static const int8_t _prpl_uc_i8_B[3]"));
    assert!(internal.contains("static const int64_t _prpl_uc_i64_W[2]"));
    assert!(internal.contains("INT64_MIN"));
    assert!(internal.contains("static const double _prpl_uc_f64_F[2]"));

    let mut external = String::new();
    emit_rodata_decls(&mut external, &consts, &used, true);
    assert!(external.starts_with("const int8_t _prpl_uc_i8_B[3]"));
    assert!(!external.contains("static const"));

    let mut ext_decls = String::new();
    emit_extern_decls(&mut ext_decls, &consts, &used);
    assert!(ext_decls.contains("extern const int8_t _prpl_uc_i8_B[3];"));
    assert!(ext_decls.contains("extern const int64_t _prpl_uc_i64_W[2];"));
    assert!(ext_decls.contains("extern const double _prpl_uc_f64_F[2];"));

    // 17 elements must wrap onto a new indented line at index 16.
    let mut wide = BTreeMap::new();
    wide.insert("W17".to_owned(), ModuleConst::I8Table(vec![7; 17]));
    let mut wrapped = String::new();
    emit_rodata_decls(
        &mut wrapped,
        &wide,
        &BTreeSet::from(["W17".to_owned()]),
        false,
    );
    assert!(wrapped.contains("7,\n    7"));
}

#[test]
fn eval_const_list_and_expr_rejection_paths() {
    let empty = BTreeMap::new();
    let missing = PirExpr::Var("MISSING".to_owned(), Ty::Int);
    assert_eq!(eval_const_list(&[], &empty), None);
    assert_eq!(
        eval_const_list(&[(true, PirExpr::Int(1)), (false, PirExpr::Int(2))], &empty),
        None
    );
    assert_eq!(eval_const_list(&[(false, missing.clone())], &empty), None);
    assert_eq!(
        eval_const_list(
            &[(false, PirExpr::Int(1)), (false, PirExpr::Float(2.0))],
            &empty
        ),
        None
    );
    assert_eq!(
        eval_const_expr(&PirExpr::Float(f64::INFINITY), &empty),
        None
    );
    assert_eq!(
        eval_const_expr(
            &PirExpr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(missing.clone()),
                line: 1,
            },
            &empty,
        ),
        None
    );
    assert_eq!(
        eval_const_expr(
            &PirExpr::Binary {
                op: BinOp::Add,
                left: Box::new(missing.clone()),
                right: Box::new(PirExpr::Int(1)),
                ty: Ty::Int,
                line: 1,
            },
            &empty,
        ),
        None
    );
    assert_eq!(
        eval_const_expr(
            &PirExpr::Binary {
                op: BinOp::Add,
                left: Box::new(PirExpr::Int(1)),
                right: Box::new(missing),
                ty: Ty::Int,
                line: 1,
            },
            &empty,
        ),
        None
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn seed_facts_and_const_int_expr_cover_all_shadowing_and_leaf_forms() {
    let consts = BTreeMap::from([
        ("A".to_owned(), ModuleConst::Int(1)),
        ("B".to_owned(), ModuleConst::Int(2)),
        ("C".to_owned(), ModuleConst::Int(3)),
        ("D".to_owned(), ModuleConst::Int(4)),
        ("E".to_owned(), ModuleConst::Int(5)),
        ("F".to_owned(), ModuleConst::Int(6)),
        ("G".to_owned(), ModuleConst::Int(7)),
        ("T".to_owned(), ModuleConst::I8Table(vec![1, 2, 3, 4])),
        ("S".to_owned(), ModuleConst::Text("hi".to_owned())),
    ]);
    let body = vec![
        let_stmt("A", PirExpr::Int(0)),
        PirStmt::If {
            cond: PirExpr::Bool(true),
            then_body: vec![let_stmt("B", PirExpr::Int(0))],
            else_body: vec![let_stmt("C", PirExpr::Int(0))],
        },
        PirStmt::ForRange {
            var: "D".to_owned(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(1),
            inclusive: false,
            body: vec![let_stmt("E", PirExpr::Int(0))],
        },
        PirStmt::ForEach {
            pat_names: vec!["F".to_owned()],
            iter: PirExpr::Var("T".to_owned(), Ty::Unknown),
            body: vec![],
            cap: None,
        },
        PirStmt::While {
            cond: PirExpr::Bool(false),
            body: vec![let_stmt("G", PirExpr::Int(0))],
        },
    ];
    let (mut const_lens, mut var_bounds) = (BTreeMap::new(), BTreeMap::new());
    seed_const_facts(&consts, &[], &body, &mut const_lens, &mut var_bounds);
    for shadowed in ["A", "B", "C", "D", "E", "F", "G"] {
        assert!(!var_bounds.contains_key(shadowed), "{shadowed} shadowed");
    }
    assert_eq!(const_lens.get("T"), Some(&4));

    let empty_env = BTreeMap::new();
    let shadowed_env = BTreeMap::from([("T".to_owned(), UTy::IntList)]);
    assert_eq!(
        const_int_expr(
            &PirExpr::Var("NOPE".to_owned(), Ty::Int),
            &empty_env,
            &consts
        ),
        None
    );
    assert_eq!(
        const_int_expr(&PirExpr::ListLen("NOPE".to_owned()), &empty_env, &consts),
        None
    );
    let field = |base: &str, name: &str| PirExpr::Field {
        base: base.to_owned(),
        record_name: String::new(),
        field: name.to_owned(),
        ty: Ty::Int,
    };
    assert_eq!(
        const_int_expr(&field("T", "other"), &empty_env, &consts),
        None
    );
    assert_eq!(
        const_int_expr(&field("T", "len"), &shadowed_env, &consts),
        None
    );
    assert_eq!(
        const_int_expr(&field("NOPE", "len"), &empty_env, &consts),
        None
    );

    // Exercise algo::emit_leaf_expr on const table len, const text len, and shadowed local.
    assert_eq!(
        super::super::algo::emit_leaf_expr(&PirExpr::ListLen("T".to_owned()), &empty_env, &consts),
        Some(("INT64_C(4)".to_owned(), UTy::Int))
    );
    assert_eq!(
        super::super::algo::emit_leaf_expr(
            &PirExpr::ListLen("T".to_owned()),
            &shadowed_env,
            &consts
        ),
        Some(("prpl_uv_T.len".to_owned(), UTy::Int))
    );
    assert_eq!(
        super::super::algo::emit_leaf_expr(&field("T", "len"), &empty_env, &consts),
        Some(("INT64_C(4)".to_owned(), UTy::Int))
    );
    let (s_len, s_ty) =
        super::super::algo::emit_leaf_expr(&field("S", "len"), &empty_env, &consts).unwrap();
    assert_eq!(s_ty, UTy::Int);
    assert!(s_len.contains("prpl_utf8_len") && s_len.contains("\"hi\""));
}

#[test]
fn bounds_bit_and_and_rem_const_edges_and_separate_units_externs() {
    let bounds = BTreeMap::from([
        ("ZERO".to_owned(), (0, 0)),
        ("NEG".to_owned(), (-1, -1)),
        ("VAR".to_owned(), (0, 5)),
        ("POS".to_owned(), (1, 3)),
    ]);
    let v = |s: &str| PirExpr::Var(s.to_owned(), Ty::Int);
    let bin = |op, l, r| PirExpr::Binary {
        op,
        left: Box::new(l),
        right: Box::new(r),
        ty: Ty::Int,
        line: 1,
    };
    assert_eq!(
        super::super::bounds::expr_bounds(&bin(BinOp::Bit(BitOp::And), v("X"), v("ZERO")), &bounds),
        Some((0, 0))
    );
    assert_eq!(
        super::super::bounds::expr_bounds(&bin(BinOp::Bit(BitOp::And), v("X"), v("NEG")), &bounds),
        None
    );
    assert_eq!(
        super::super::bounds::expr_bounds(&bin(BinOp::Bit(BitOp::And), v("X"), v("VAR")), &bounds),
        None
    );
    assert_eq!(
        super::super::bounds::expr_bounds(&bin(BinOp::Rem, v("VAR"), v("POS")), &bounds),
        None
    );

    // Separate units emit `extern const` in the unit and non-static `const` in entry.
    let src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/named_consts_oob.prpl"
    ));
    let parsed = prpl_syntax::parse(src, "named_consts_oob.prpl");
    let checked = prpl_check::check_program(&parsed.program, "named_consts_oob.prpl");
    let pir = prpl_pir::lower_program(&parsed.program, &checked);
    let units = crate::emit_native_units(&pir).expect("emit_native_units");
    assert!(
        units
            .entry
            .contains("\nconst int8_t _prpl_uc_i8_WEIGHTS[6]")
    );
    assert!(
        !units
            .entry
            .contains("static const int8_t _prpl_uc_i8_WEIGHTS[6]")
    );
    let read_unit = units
        .functions
        .iter()
        .find(|(n, _)| n == "read_at")
        .map(|(_, s)| s.as_str())
        .expect("separate unit for read_at");
    assert!(read_unit.contains("extern const int8_t _prpl_uc_i8_WEIGHTS[6];"));
}

#[test]
fn const_int_expr_and_seed_facts_respect_shadowing() {
    let mut consts = BTreeMap::new();
    consts.insert("N".to_owned(), ModuleConst::Int(16));
    consts.insert("T".to_owned(), ModuleConst::I8Table(vec![1, 2, 3, 4]));
    let empty_env = BTreeMap::new();
    let shadowed_env = BTreeMap::from([("N".to_owned(), UTy::Int), ("T".to_owned(), UTy::IntList)]);

    assert_eq!(
        const_int_expr(&PirExpr::Int(5), &empty_env, &consts),
        Some(5)
    );
    assert_eq!(
        const_int_expr(&PirExpr::Var("N".to_owned(), Ty::Int), &empty_env, &consts),
        Some(16)
    );
    assert_eq!(
        const_int_expr(
            &PirExpr::Var("N".to_owned(), Ty::Int),
            &shadowed_env,
            &consts
        ),
        None
    );
    assert_eq!(
        const_int_expr(&PirExpr::ListLen("T".to_owned()), &empty_env, &consts),
        Some(4)
    );
    assert_eq!(
        const_int_expr(&PirExpr::ListLen("T".to_owned()), &shadowed_env, &consts),
        None
    );
    assert_eq!(
        const_int_expr(
            &PirExpr::Field {
                base: "T".to_owned(),
                record_name: String::new(),
                field: "len".to_owned(),
                ty: Ty::Int,
            },
            &empty_env,
            &consts
        ),
        Some(4)
    );

    let mut const_lens = BTreeMap::new();
    let mut var_bounds = BTreeMap::new();
    seed_const_facts(
        &consts,
        &[("N".to_owned(), Ty::Int)],
        &[],
        &mut const_lens,
        &mut var_bounds,
    );
    assert!(!var_bounds.contains_key("N"));
    assert_eq!(const_lens.get("T"), Some(&4));
}
