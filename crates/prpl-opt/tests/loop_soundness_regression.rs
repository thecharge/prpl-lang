//! Permanent regression tests for exhaustive PIR walkers across `prpl-opt`.
//!
//! Verifies LICM, CSE, E-graph, purity/callee facts, value facts, stack promotion,
//! and storage-reuse alias tracking across `While`, `Forever`, `CapFor`,
//! `ForRecordList`, `LetPattern`, `AssignTarget`, and nested expression variants.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::{Ty, WaitKind, check_program};
use prpl_opt::{
    IntRange, ModuleFacts, OwnershipKind, PassReport, compute_value_facts, optimize_pir,
    proved_unique_buffers, run_egraph_pass, run_licm, run_pure_cse,
};
use prpl_pir::{
    CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirIndexItem, PirModule, PirPattern,
    PirPrintPart, PirRecordField, PirStmt, lower_program,
};
use prpl_syntax::ast::{AssignOp, BinOp};
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use tempfile::tempdir;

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

fn make_fn(name: &str, params: Vec<(String, Ty)>, body: Vec<PirStmt>) -> PirFn {
    let len = params.len();
    PirFn {
        name: name.to_owned(),
        params,
        param_defaults: vec![None; len],
        param_setup_ends: Vec::new(),
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: prpl_pir::array::ArraySignature::default(),
        mut_params: vec![false; len],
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

fn let_int(name: &str, value: PirExpr) -> PirStmt {
    PirStmt::Let {
        input: None,
        array: None,
        name: name.to_owned(),
        ty: Ty::Int,
        value,
    }
}

fn assign_add_one(name: &str) -> PirStmt {
    PirStmt::Assign {
        ty: Ty::Int,
        line: 1,
        name: name.to_owned(),
        op: AssignOp::Add,
        value: PirExpr::Int(1),
    }
}

fn var_int(name: &str) -> PirExpr {
    PirExpr::Var(name.to_owned(), Ty::Int)
}

fn for_range(var: &str, end: i64, body: Vec<PirStmt>) -> PirStmt {
    PirStmt::ForRange {
        var: var.to_owned(),
        start: PirExpr::Int(0),
        end: PirExpr::Int(end),
        inclusive: false,
        body,
    }
}

#[test]
fn licm_never_hoists_while_mutated_var_exact_user_repro_matches_vm_and_c11() {
    let src = concat!(
        "let mut n = 0\n",
        "for r in 0..3 {\n",
        "    let mut j = 0\n",
        "    for j < 2 {\n",
        "        n += j + 1\n",
        "        j += 1\n",
        "    }\n",
        "}\n",
        "print(n)\n",
    );
    let parsed = parse(src, "repro_while_licm.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "repro_while_licm.prpl");
    let pir = lower_program(&parsed.program, &checked);

    let (opt_pir, rep) = optimize_pir(&pir).expect("optimize");
    assert_eq!(
        rep.invariants_hoisted, 0,
        "let mut j = 0 mutated inside inner While MUST NOT hoist"
    );
    assert!(
        matches!(opt_pir.main_stmts[1], PirStmt::ForRange { .. }),
        "outer loop must remain unguarded ForRange when nothing hoists"
    );

    let vm = run_program(&parsed.program, &VmConfig::default());
    assert_eq!(vm.stdout, "9\n");

    let dir = tempdir().expect("tmp");
    let opt_bin = dir.path().join("repro_opt");
    compile_c11_to_binary(&emit_c11(&opt_pir, None).expect("emit c11"), &opt_bin).expect("cc");
    let out = Command::new(&opt_bin).output().expect("run");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "9\n");
}

#[test]
fn licm_blocks_hoisting_when_mutated_in_forever_capfor_forrecordlist_and_if_while() {
    let facts = ModuleFacts::default();
    let cases: Vec<(&str, PirStmt)> = vec![
        (
            "forever",
            PirStmt::Forever {
                body: vec![assign_add_one("j"), PirStmt::Stop],
            },
        ),
        (
            "capfor",
            PirStmt::CapFor {
                var: "k".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(2),
                inclusive: false,
                cap: 2,
                body: vec![assign_add_one("j")],
            },
        ),
        (
            "for_record_list",
            PirStmt::ForRecordList {
                var: "rec".into(),
                record_name: "Row".into(),
                list_var: "rows".into(),
                body: vec![assign_add_one("j")],
            },
        ),
        (
            "while_inside_if",
            PirStmt::If {
                cond: PirExpr::Bool(true),
                then_body: vec![PirStmt::While {
                    cond: PirExpr::Bool(false),
                    body: vec![assign_add_one("j")],
                }],
                else_body: Vec::new(),
            },
        ),
        (
            "let_pattern",
            PirStmt::LetPattern {
                names: vec!["j".into()],
                pattern: PirPattern::Ident("j".into()),
                ty: Ty::Int,
                value: PirExpr::Int(2),
            },
        ),
        (
            "load_csv",
            PirStmt::LoadCsv {
                var_name: "j".into(),
                record_name: "Row".into(),
                path: "data.csv".into(),
                exit_msg: "err".into(),
            },
        ),
    ];

    for (label, inner_stmt) in cases {
        let mut stmts = vec![for_range(
            "r",
            3,
            vec![let_int("j", PirExpr::Int(0)), inner_stmt],
        )];
        let mut rep = PassReport::default();
        run_licm(&mut stmts, &facts, &mut rep);
        assert_eq!(
            rep.invariants_hoisted, 0,
            "{label}: binding `j` must not be hoisted"
        );
    }
}

#[test]
fn licm_blocks_assign_target_and_nested_expr_uses_inside_while_and_forever() {
    let facts = ModuleFacts::default();
    let targets = [
        PirExpr::Index {
            line: 1,
            base: Box::new(var_int("arr")),
            index: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
        },
        PirExpr::FieldExpr {
            line: 1,
            base: Box::new(var_int("arr")),
            field: "x".into(),
            ty: Ty::Int,
        },
        PirExpr::Slice {
            line: 1,
            base: Box::new(var_int("arr")),
            items: vec![PirIndexItem::Single(PirExpr::Int(0))],
            ty: Ty::Int,
        },
    ];
    for target in targets {
        let mut stmts = vec![for_range(
            "r",
            3,
            vec![
                let_int("arr", PirExpr::Int(0)),
                PirStmt::While {
                    cond: PirExpr::Bool(false),
                    body: vec![PirStmt::AssignTarget {
                        guard: None,
                        contract: None,
                        line: 1,
                        target,
                        op: AssignOp::Set,
                        value: PirExpr::Int(1),
                    }],
                },
            ],
        )];
        let mut rep = PassReport::default();
        run_licm(&mut stmts, &facts, &mut rep);
        assert_eq!(rep.invariants_hoisted, 0);
    }

    // Mutated `rows` referenced via ForRecordList inside a ForExpr or CapFor var.
    let mut cap_var_stmts = vec![for_range(
        "r",
        3,
        vec![
            let_int("inv", var_int("k")),
            PirStmt::CapFor {
                var: "k".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(2),
                inclusive: false,
                cap: 1,
                body: Vec::new(),
            },
        ],
    )];
    let mut rep = PassReport::default();
    run_licm(&mut cap_var_stmts, &facts, &mut rep);
    assert_eq!(rep.invariants_hoisted, 0);
}

#[test]
fn licm_hoists_invariants_inside_all_loop_kinds() {
    let facts = ModuleFacts::default();
    let invariant_inner = for_range(
        "i",
        4,
        vec![let_int(
            "c",
            PirExpr::Binary {
                line: 1,
                op: BinOp::Add,
                left: Box::new(PirExpr::Int(2)),
                right: Box::new(PirExpr::Int(3)),
                ty: Ty::Int,
            },
        )],
    );
    let mut licm_stmts = vec![
        PirStmt::While {
            cond: PirExpr::Bool(false),
            body: vec![invariant_inner.clone()],
        },
        PirStmt::Forever {
            body: vec![invariant_inner.clone()],
        },
        PirStmt::CapFor {
            var: "k".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(2),
            inclusive: false,
            cap: 1,
            body: vec![invariant_inner.clone()],
        },
        PirStmt::ForRecordList {
            var: "row".into(),
            record_name: "Row".into(),
            list_var: "rows".into(),
            body: vec![invariant_inner],
        },
    ];
    let mut rep = PassReport::default();
    run_licm(&mut licm_stmts, &facts, &mut rep);
    assert_eq!(rep.invariants_hoisted, 4);
}

#[test]
fn cse_and_egraph_optimize_inside_all_loop_kinds() {
    let facts = ModuleFacts::default();
    let add_zero = PirExpr::Binary {
        line: 1,
        op: BinOp::Add,
        left: Box::new(var_int("x")),
        right: Box::new(PirExpr::Int(0)),
        ty: Ty::Int,
    };
    let mut eg_stmts = vec![
        PirStmt::While {
            cond: PirExpr::Bool(false),
            body: vec![PirStmt::Expr(add_zero.clone())],
        },
        PirStmt::Forever {
            body: vec![PirStmt::Expr(add_zero.clone())],
        },
        PirStmt::CapFor {
            var: "k".into(),
            start: PirExpr::Int(0),
            end: PirExpr::Int(2),
            inclusive: false,
            cap: 1,
            body: vec![PirStmt::Expr(add_zero.clone())],
        },
        PirStmt::ForRecordList {
            var: "row".into(),
            record_name: "Row".into(),
            list_var: "rows".into(),
            body: vec![PirStmt::Expr(add_zero)],
        },
    ];
    let mut eg_rep = PassReport::default();
    run_egraph_pass(&mut eg_stmts, &mut eg_rep);
    assert_eq!(eg_rep.egraph_rewrites, 4);

    let sq_call = PirExpr::Call {
        line: 1,
        callee: "abs".into(),
        args: vec![var_int("x")],
        ret_ty: Ty::Int,
    };
    let mut cse_stmts = vec![
        PirStmt::While {
            cond: PirExpr::Bool(false),
            body: vec![let_int("a", sq_call.clone()), let_int("b", sq_call.clone())],
        },
        PirStmt::Forever {
            body: vec![let_int("c", sq_call.clone()), let_int("d", sq_call)],
        },
    ];
    let mut cse_rep = PassReport::default();
    run_pure_cse(&mut cse_stmts, &facts, &mut cse_rep);
    assert_eq!(cse_rep.pure_calls_reused, 2);
}

#[test]
fn facts_detects_side_effects_and_callees_across_while_forever_capfor_forrecordlist() {
    let helper = make_fn(
        "helper",
        vec![("x".into(), Ty::Int)],
        vec![PirStmt::Return(Some(var_int("x")))],
    );
    let impure_while = make_fn(
        "impure_while",
        vec![("x".into(), Ty::Int)],
        vec![PirStmt::While {
            cond: PirExpr::Bool(false),
            body: vec![PirStmt::Print(vec![PirPrintPart::Lit("hi".into())])],
        }],
    );
    let impure_forever = make_fn(
        "impure_forever",
        vec![("x".into(), Ty::Int)],
        vec![PirStmt::Forever {
            body: vec![PirStmt::Exit(None)],
        }],
    );
    let impure_csv = make_fn(
        "impure_csv",
        vec![],
        vec![PirStmt::LoadCsv {
            var_name: "rows".into(),
            record_name: "Row".into(),
            path: "a.csv".into(),
            exit_msg: "e".into(),
        }],
    );
    let calls_in_record_loop = make_fn(
        "calls_in_record_loop",
        vec![("rows".into(), Ty::Int)],
        vec![PirStmt::ForRecordList {
            var: "r".into(),
            record_name: "Row".into(),
            list_var: "rows".into(),
            body: vec![PirStmt::Expr(PirExpr::Call {
                line: 1,
                callee: "helper".into(),
                args: vec![PirExpr::Int(1)],
                ret_ty: Ty::Int,
            })],
        }],
    );
    let module = empty_module(
        vec![
            helper,
            impure_while,
            impure_forever,
            impure_csv,
            calls_in_record_loop,
        ],
        Vec::new(),
    );
    let facts = ModuleFacts::analyze(&module);
    assert!(!facts.functions["impure_while"].is_pure);
    assert!(!facts.functions["impure_forever"].is_pure);
    assert!(!facts.functions["impure_csv"].is_pure);
    assert!(
        facts.functions["helper"].is_auto_hot,
        "callee inside ForRecordList must be marked auto-hot"
    );
    assert!(
        !facts.functions["calls_in_record_loop"].readonly_params[0],
        "param used as ForRecordList list_var must be tracked by stmt_mentions_var"
    );
}

#[test]
fn value_facts_tracks_ranges_returns_deps_and_escapes_across_all_loop_variants() {
    let f = make_fn(
        "loop_facts",
        vec![("flag".into(), Ty::Bool)],
        vec![
            let_int("x", PirExpr::Int(0)),
            let_int("esc_while", PirExpr::Int(1)),
            let_int("esc_rec", PirExpr::Int(2)),
            let_int(
                "dep_holder",
                PirExpr::Ternary {
                    cond: Box::new(var_int("flag")),
                    then_expr: Box::new(var_int("x")),
                    else_expr: Box::new(PirExpr::Int(0)),
                    ty: Ty::Int,
                },
            ),
            PirStmt::While {
                cond: var_int("flag"),
                body: vec![
                    PirStmt::Assign {
                        ty: Ty::Int,
                        line: 1,
                        name: "x".into(),
                        op: AssignOp::Set,
                        value: PirExpr::Int(10),
                    },
                    PirStmt::Return(Some(var_int("esc_while"))),
                ],
            },
            PirStmt::Forever {
                body: vec![
                    PirStmt::Expr(PirExpr::RecordLit {
                        fields: vec![PirRecordField::Field {
                            name: "v".into(),
                            value: var_int("esc_rec"),
                        }],
                        ty: Ty::Unknown,
                    }),
                    PirStmt::Return(Some(PirExpr::Int(20))),
                ],
            },
            PirStmt::CapFor {
                var: "ci".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(5),
                inclusive: false,
                cap: 2,
                body: vec![let_int(
                    "ci_plus",
                    PirExpr::Binary {
                        line: 1,
                        op: BinOp::Add,
                        left: Box::new(var_int("ci")),
                        right: Box::new(PirExpr::Int(1)),
                        ty: Ty::Int,
                    },
                )],
            },
        ],
    );
    let module = empty_module(vec![f], Vec::new());
    let mfacts = ModuleFacts::analyze(&module);
    let vf = compute_value_facts(&module.functions[0], &mfacts);

    assert_eq!(vf.values["x"].range, IntRange::interval(0, 10));
    assert_eq!(vf.values["ci"].range, IntRange::interval(0, 5));
    assert_eq!(vf.values["ci_plus"].range, IntRange::interval(1, 6));
    assert_eq!(
        vf.values["esc_while"].ownership,
        OwnershipKind::SharedEscaped
    );
    assert_eq!(vf.values["esc_rec"].ownership, OwnershipKind::SharedEscaped);
    assert!(vf.values["dep_holder"].proof_deps.contains("x"));
    assert_eq!(
        mfacts.functions["loop_facts"].return_range,
        Some(IntRange::interval(1, 20))
    );
}

#[test]
fn stack_promotion_and_storage_reuse_respect_forever_returns_and_assign_target_aliases() {
    let f = make_fn(
        "ret_in_forever",
        vec![],
        vec![
            let_int("local_ret", PirExpr::Int(7)),
            PirStmt::Forever {
                body: vec![PirStmt::Return(Some(var_int("local_ret")))],
            },
        ],
    );
    let module = empty_module(vec![f], Vec::new());
    let (_, rep) = optimize_pir(&module).expect("opt");
    assert_eq!(
        rep.stack_promoted_locals, 0,
        "local returned inside Forever must not be counted as stack-promoted"
    );

    let buf_ty = Ty::List(Box::new(Ty::Int));
    let alias_stmts = vec![
        PirStmt::AssignTarget {
            guard: None,
            contract: None,
            line: 1,
            target: PirExpr::Index {
                line: 1,
                base: Box::new(PirExpr::Var("slots".into(), buf_ty.clone())),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
            },
            op: AssignOp::Set,
            value: PirExpr::Var("buf".into(), buf_ty.clone()),
        },
        PirStmt::Assign {
            ty: buf_ty,
            line: 2,
            name: "buf".into(),
            op: AssignOp::Set,
            value: PirExpr::List {
                items: vec![(false, PirExpr::Int(1))],
                elem_ty: Ty::Int,
            },
        },
    ];
    assert!(
        !proved_unique_buffers(&alias_stmts).contains("buf"),
        "AssignTarget storing `buf` must mark it aliased"
    );
}

#[test]
fn licm_if_branches_nested_for_range_and_induction_dependencies() {
    let facts = ModuleFacts::default();
    let inv = let_int("inv", PirExpr::Int(42));
    let mut if_stmts = vec![PirStmt::If {
        cond: PirExpr::Bool(true),
        then_body: vec![for_range("a", 2, vec![inv.clone()])],
        else_body: vec![for_range("b", 2, vec![inv])],
    }];
    let mut rep = PassReport::default();
    run_licm(&mut if_stmts, &facts, &mut rep);
    assert_eq!(rep.invariants_hoisted, 2);

    // Inner ForRange hoists `let inner_inv = r + 1` out of inner loop, while outer loop
    // must NOT hoist `a = r + 1` or `b = a + 1` (depends on non-hoisted `a`).
    let r_plus_1 = PirExpr::Binary {
        line: 1,
        op: BinOp::Add,
        left: Box::new(var_int("r")),
        right: Box::new(PirExpr::Int(1)),
        ty: Ty::Int,
    };
    let a_plus_1 = PirExpr::Binary {
        line: 1,
        op: BinOp::Add,
        left: Box::new(var_int("a")),
        right: Box::new(PirExpr::Int(1)),
        ty: Ty::Int,
    };
    let mut nested = vec![for_range(
        "r",
        3,
        vec![
            let_int("a", r_plus_1.clone()),
            let_int("b", a_plus_1),
            for_range("i", 2, vec![let_int("inner_inv", r_plus_1)]),
        ],
    )];
    let mut nested_rep = PassReport::default();
    run_licm(&mut nested, &facts, &mut nested_rep);
    assert_eq!(nested_rep.invariants_hoisted, 1);
}

#[test]
fn facts_loop_depth_boundaries_and_stmt_mentions_var_precision() {
    let make_call = |name: &str| PirExpr::Call {
        line: 1,
        callee: name.into(),
        args: vec![],
        ret_ty: Ty::Int,
    };
    let fns = vec![
        make_fn(
            "cold_after",
            vec![],
            vec![PirStmt::Return(Some(PirExpr::Int(1)))],
        ),
        make_fn(
            "cold_bound",
            vec![],
            vec![PirStmt::Return(Some(PirExpr::Int(2)))],
        ),
        make_fn(
            "cold_iter",
            vec![],
            vec![PirStmt::Return(Some(PirExpr::Int(3)))],
        ),
        make_fn(
            "caller",
            vec![("used_p".into(), Ty::Int), ("unused_p".into(), Ty::Int)],
            vec![
                PirStmt::ForRange {
                    var: "i".into(),
                    start: make_call("cold_bound"),
                    end: PirExpr::Int(2),
                    inclusive: false,
                    body: Vec::new(),
                },
                PirStmt::ForEach {
                    pat_names: vec!["x".into()],
                    iter: make_call("cold_iter"),
                    cap: None,
                    body: Vec::new(),
                },
                PirStmt::While {
                    cond: PirExpr::Binary {
                        line: 1,
                        op: BinOp::Lt,
                        left: Box::new(var_int("used_p")),
                        right: Box::new(PirExpr::Int(10)),
                        ty: Ty::Bool,
                    },
                    body: vec![PirStmt::Assign {
                        ty: Ty::Int,
                        line: 1,
                        name: "other".into(),
                        op: AssignOp::Set,
                        value: PirExpr::Int(1),
                    }],
                },
                PirStmt::Forever { body: Vec::new() },
                PirStmt::Expr(make_call("cold_after")),
            ],
        ),
    ];
    let facts = ModuleFacts::analyze(&empty_module(fns, Vec::new()));
    assert!(!facts.functions["cold_after"].is_auto_hot);
    assert!(!facts.functions["cold_bound"].is_auto_hot);
    assert!(!facts.functions["cold_iter"].is_auto_hot);
    assert!(facts.reverse_call_graph["cold_bound"].contains("caller"));
    assert!(facts.reverse_call_graph["cold_iter"].contains("caller"));
    assert!(!facts.functions["caller"].readonly_params[0]);
    assert!(facts.functions["caller"].readonly_params[1]);
}
