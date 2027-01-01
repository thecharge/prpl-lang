//! Mutation-killing unit tests for `prpl_opt::facts`.

use prpl_opt::{EffectClass, ModuleFacts};
use prpl_pir::{
    CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirStmt, array::ArraySignature,
};
use prpl_syntax::ast::{AssignOp, BinOp, UnaryOp};
use prpl_types::{Ty, WaitKind};
use std::collections::{BTreeMap, BTreeSet};

fn empty_module(functions: Vec<PirFn>, main_stmts: Vec<PirStmt>) -> PirModule {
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
        build_meta: PirBuildMeta::default(),
    }
}

fn simple_fn(name: &str, params: Vec<(&str, Ty)>, body: Vec<PirStmt>) -> PirFn {
    let n = params.len();
    PirFn {
        name: name.to_string(),
        params: params
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        param_defaults: vec![None; n],
        param_setup_ends: vec![0; n],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: ArraySignature::default(),
        mut_params: vec![false; n],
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
        body,
    }
}

fn var_i(name: &str) -> PirExpr {
    PirExpr::Var(name.to_string(), Ty::Int)
}

fn call_i(callee: &str, args: Vec<PirExpr>) -> PirExpr {
    PirExpr::Call {
        callee: callee.to_string(),
        args,
        ret_ty: Ty::Int,
        line: 1,
    }
}

#[test]
fn affected_by_change_includes_scc_peers_and_callers_and_main_hot() {
    let f_a = simple_fn(
        "a",
        vec![],
        vec![PirStmt::Return(Some(call_i("b", vec![])))],
    );
    let f_b = simple_fn(
        "b",
        vec![],
        vec![PirStmt::Return(Some(call_i("a", vec![])))],
    );
    let f_c = simple_fn(
        "c",
        vec![],
        vec![PirStmt::Return(Some(call_i("a", vec![])))],
    );
    let f_d = simple_fn("d", vec![], vec![PirStmt::Return(Some(PirExpr::Int(1)))]);

    let pir = empty_module(
        vec![f_a, f_b, f_c, f_d],
        vec![PirStmt::ForRange {
            var: "i".to_string(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(10),
            inclusive: false,
            body: vec![PirStmt::Expr(call_i("d", vec![]))],
        }],
    );

    let facts = ModuleFacts::analyze(&pir);
    let aff = facts.affected_by_change(&["a"]);
    assert!(aff.contains("a"));
    assert!(aff.contains("b"));
    assert!(aff.contains("c"));
    assert!(!aff.contains("d"));
    // Called inside loop in main_stmts -> auto-hot
    assert!(facts.functions["d"].is_auto_hot);
    assert!(!facts.functions["c"].is_auto_hot);
}

#[test]
fn annotate_hot_cold_and_all_idiom_mask_bits() {
    let mut f_leaf = simple_fn(
        "leaf",
        vec![],
        vec![PirStmt::Return(Some(PirExpr::Int(42)))],
    );
    f_leaf.markers.is_hot = true;
    f_leaf.markers.is_cold = true; // is_hot overrides is_cold

    let mut f_cold_loop = simple_fn(
        "cold_loop",
        vec![],
        vec![
            PirStmt::ForRange {
                var: "i".to_string(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(4),
                inclusive: false,
                body: vec![PirStmt::Expr(call_i("dot_i8", vec![]))],
            },
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    );
    f_cold_loop.markers.is_cold = true;

    let f_simd_method = simple_fn(
        "simd_method",
        vec![("x", Ty::Int)],
        vec![PirStmt::Return(Some(PirExpr::MethodCall {
            receiver: Box::new(var_i("x")),
            method: "matmul".to_string(),
            args: vec![],
            ret_ty: Ty::Int,
            line: 1,
        }))],
    );

    let f_rec = simple_fn(
        "rec",
        vec![],
        vec![PirStmt::Return(Some(call_i("rec", vec![])))],
    );

    let mut f_may_wait = simple_fn(
        "may_wait",
        vec![],
        vec![PirStmt::Return(Some(PirExpr::Int(1)))],
    );
    f_may_wait.wait_kind = WaitKind::MayWait;

    let mut pir = empty_module(
        vec![f_leaf, f_cold_loop, f_simd_method, f_rec, f_may_wait],
        vec![],
    );
    let facts = ModuleFacts::analyze(&pir);
    assert_eq!(
        facts.functions["may_wait"].effect,
        Some(EffectClass::Impure)
    );
    facts.annotate(&mut pir);

    let by_name = |name: &str| pir.functions.iter().find(|f| f.name == name).unwrap();
    let leaf = by_name("leaf");
    assert!(leaf.markers.cluster_id.is_some());
    assert_eq!(leaf.markers.idiom_mask, CompilerMarkers::IDIOM_PURE_LEAF);

    let cl = by_name("cold_loop").markers.idiom_mask;
    assert!(by_name("cold_loop").markers.cluster_id.is_none());
    assert_ne!(cl & CompilerMarkers::IDIOM_LOOP, 0);
    assert_ne!(cl & CompilerMarkers::IDIOM_IO_COLD, 0);
    assert_ne!(cl & CompilerMarkers::IDIOM_SIMD_PACKED, 0);
    assert_eq!(cl & CompilerMarkers::IDIOM_PURE_LEAF, 0);

    let sm = by_name("simd_method").markers.idiom_mask;
    assert_ne!(sm & CompilerMarkers::IDIOM_SIMD_PACKED, 0);
    assert_eq!(sm & CompilerMarkers::IDIOM_LOOP, 0);

    let rc = by_name("rec").markers.idiom_mask;
    assert_ne!(rc & CompilerMarkers::IDIOM_RECURSIVE, 0);
    assert_eq!(rc & CompilerMarkers::IDIOM_PURE_LEAF, 0);
    assert_eq!(
        by_name("may_wait").markers.idiom_mask & CompilerMarkers::IDIOM_PURE_LEAF,
        0
    );
}

#[test]
fn param_escape_and_mutation_analysis_covers_all_stmt_and_expr_forms() {
    let list_ty = Ty::List(Box::new(Ty::Int));
    let idx = |arr: &str| PirExpr::Index {
        base: Box::new(PirExpr::Var(arr.to_string(), list_ty.clone())),
        index: Box::new(PirExpr::Int(0)),
        ty: Ty::Int,
        line: 1,
    };
    let sink = |arg: PirExpr| call_i("unknown_sink", vec![arg]);

    let fns = vec![
        // AssignTarget: mutates target (p)
        simple_fn(
            "esc_assign_tgt",
            vec![("p", list_ty.clone())],
            vec![PirStmt::AssignTarget {
                target: PirExpr::Var("p".to_string(), list_ty.clone()),
                op: AssignOp::Set,
                value: PirExpr::Int(1),
                contract: None,
                guard: None,
                line: 1,
            }],
        ),
        // AssignTarget: escapes via value (p)
        simple_fn(
            "esc_assign_val",
            vec![("p", Ty::Int)],
            vec![PirStmt::AssignTarget {
                target: idx("other"),
                op: AssignOp::Set,
                value: var_i("p"),
                contract: None,
                guard: None,
                line: 1,
            }],
        ),
        // AssignTarget: neither target nor value uses p -> readonly!
        simple_fn(
            "ro_assign_other",
            vec![("p", Ty::Int)],
            vec![PirStmt::AssignTarget {
                target: idx("other"),
                op: AssignOp::Set,
                value: PirExpr::Int(1),
                contract: None,
                guard: None,
                line: 1,
            }],
        ),
        simple_fn(
            "esc_expr",
            vec![("p", Ty::Int)],
            vec![PirStmt::Expr(sink(var_i("p")))],
        ),
    ];
    let pir = empty_module(fns, vec![]);
    let facts = ModuleFacts::analyze(&pir);
    for esc in ["esc_assign_tgt", "esc_assign_val", "esc_expr"] {
        assert!(!facts.is_param_readonly(esc, 0), "{esc}");
    }
    assert!(facts.is_param_readonly("ro_assign_other", 0));
}

#[test]
fn param_escape_for_range_and_for_each_forms() {
    let list_ty = Ty::List(Box::new(Ty::Int));
    let sink = |arg: PirExpr| call_i("unknown_sink", vec![arg]);
    let fns = vec![
        simple_fn(
            "esc_for_end",
            vec![("p", Ty::Int)],
            vec![PirStmt::ForRange {
                var: "i".to_string(),
                start: PirExpr::Int(0),
                end: sink(var_i("p")),
                inclusive: false,
                body: vec![],
            }],
        ),
        // ForEach iter escapes p
        simple_fn(
            "esc_foreach_iter",
            vec![("p", Ty::Int)],
            vec![PirStmt::ForEach {
                pat_names: vec!["x".to_string()],
                iter: sink(var_i("p")),
                cap: None,
                body: vec![],
            }],
        ),
        // ForEach body escapes p
        simple_fn(
            "esc_foreach_body",
            vec![("p", Ty::Int)],
            vec![PirStmt::ForEach {
                pat_names: vec!["x".to_string()],
                iter: PirExpr::Var("xs".to_string(), list_ty.clone()),
                cap: None,
                body: vec![PirStmt::Return(Some(var_i("p")))],
            }],
        ),
    ];
    let pir = empty_module(fns, vec![]);
    let facts = ModuleFacts::analyze(&pir);
    for esc in ["esc_for_end", "esc_foreach_iter", "esc_foreach_body"] {
        assert!(!facts.is_param_readonly(esc, 0), "{esc}");
    }
}

#[test]
fn param_escape_memlimit_unary_binary_list_and_check_record() {
    let sink = |arg: PirExpr| call_i("unknown_sink", vec![arg]);
    let fns = vec![
        simple_fn(
            "esc_memlimit",
            vec![("p", Ty::Int)],
            vec![PirStmt::MemLimit {
                limit_bytes: 1024,
                body: vec![PirStmt::Return(Some(var_i("p")))],
            }],
        ),
        simple_fn(
            "ro_memlimit",
            vec![("p", Ty::Int)],
            vec![PirStmt::MemLimit {
                limit_bytes: 1024,
                body: vec![PirStmt::Return(Some(PirExpr::Int(1)))],
            }],
        ),
        // Unary / Binary / RecordLit / As
        simple_fn(
            "esc_unary",
            vec![("p", Ty::Int)],
            vec![PirStmt::Expr(PirExpr::Unary {
                line: 1,
                op: UnaryOp::Neg,
                expr: Box::new(sink(var_i("p"))),
            })],
        ),
        simple_fn(
            "ro_unary",
            vec![("p", Ty::Int)],
            vec![PirStmt::Expr(PirExpr::Unary {
                line: 1,
                op: UnaryOp::Neg,
                expr: Box::new(var_i("p")),
            })],
        ),
    ];
    let pir = empty_module(fns, vec![]);
    let facts = ModuleFacts::analyze(&pir);
    assert!(!facts.is_param_readonly("esc_memlimit", 0));
    assert!(!facts.is_param_readonly("esc_unary", 0));
    assert!(facts.is_param_readonly("ro_memlimit", 0));
    assert!(facts.is_param_readonly("ro_unary", 0));
}

#[test]
fn param_escape_binary_list_and_check_record() {
    let sink = |arg: PirExpr| call_i("unknown_sink", vec![arg]);
    let fns = vec![
        simple_fn(
            "esc_binary_r",
            vec![("p", Ty::Int)],
            vec![PirStmt::Expr(PirExpr::Binary {
                op: BinOp::Add,
                left: Box::new(PirExpr::Int(1)),
                right: Box::new(sink(var_i("p"))),
                ty: Ty::Int,
                line: 1,
            })],
        ),
        simple_fn(
            "esc_list",
            vec![("p", Ty::Int)],
            vec![PirStmt::Expr(PirExpr::List {
                elem_ty: Ty::Int,
                items: vec![(false, PirExpr::Int(1)), (false, var_i("p"))],
            })],
        ),
        simple_fn(
            "esc_check_rec",
            vec![("p", Ty::Int)],
            vec![PirStmt::Return(Some(PirExpr::CheckRecord {
                expr: Box::new(var_i("p")),
                ranges: vec![],
                line: 1,
            }))],
        ),
        simple_fn(
            "ro_check_rec",
            vec![("p", Ty::Int)],
            vec![PirStmt::Expr(PirExpr::CheckRecord {
                expr: Box::new(var_i("p")),
                ranges: vec![],
                line: 1,
            })],
        ),
    ];

    let pir = empty_module(fns, vec![]);
    let facts = ModuleFacts::analyze(&pir);

    for esc in ["esc_binary_r", "esc_list", "esc_check_rec"] {
        assert!(!facts.is_param_readonly(esc, 0), "{esc}");
    }
    assert!(facts.is_param_readonly("ro_check_rec", 0));
}
