//! Mutation-killing tests for `prpl-backend-cranelift`
//! (`native_eligible`, `clif_compiler`, `native_object`, and `native_lower_expr`).

use prpl_backend_cranelift::{
    check_native_eligibility, compile_native_object, compile_single_fn_with_cranelift,
    is_cranelift_eligible, link_object_bytes,
};
use prpl_check::{Ty, WaitKind};
use prpl_pir::{
    CompilerMarkers, PirBuildMeta, PirExpr, PirFn, PirModule, PirStmt, array::ArraySignature,
};
use prpl_syntax::ast::{AssignOp, BinOp};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("prpl_clif_mut_{label}_{}_{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn make_fn(name: &str, params: Vec<(&str, Ty)>, ret: Ty, body: Vec<PirStmt>) -> PirFn {
    let count = params.len();
    PirFn {
        name: name.to_owned(),
        params: params.into_iter().map(|(n, t)| (n.to_owned(), t)).collect(),
        param_defaults: vec![None; count],
        param_setup_ends: vec![0; count],
        has_rest_param: false,
        has_quantity_signature: false,
        arrays: ArraySignature::default(),
        mut_params: vec![false; count],
        ret,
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

fn let_stmt(name: &str, ty: Ty, value: PirExpr) -> PirStmt {
    PirStmt::Let {
        input: None,
        array: None,
        name: name.to_owned(),
        ty,
        value,
    }
}

fn assign_stmt(name: &str, ty: Ty, value: PirExpr) -> PirStmt {
    PirStmt::Assign {
        ty,
        line: 1,
        name: name.to_owned(),
        op: AssignOp::Set,
        value,
    }
}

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

fn module_with_globals(func: PirFn) -> PirModule {
    empty_module(
        vec![func],
        // `c` is a pure integer const; `g` is mutated at top-level so it is non-const.
        vec![
            let_stmt("c", Ty::Int, PirExpr::Int(42)),
            let_stmt("g", Ty::Int, PirExpr::Int(1)),
            assign_stmt("g", Ty::Int, PirExpr::Int(2)),
        ],
    )
}

#[test]
fn native_eligible_global_assign_and_shadowing_rules() {
    // 1. Direct assign to unshadowed non-const global `g` is rejected.
    let assign_global = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![
            assign_stmt("g", Ty::Int, PirExpr::Int(5)),
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    );
    assert!(check_native_eligibility(&module_with_globals(assign_global)).is_err());

    // 2. Assign to a local variable not in globals is accepted.
    let assign_local = make_fn(
        "f",
        vec![("x", Ty::Int)],
        Ty::Int,
        vec![
            assign_stmt("x", Ty::Int, PirExpr::Int(5)),
            PirStmt::Return(Some(PirExpr::Var("x".to_owned(), Ty::Int))),
        ],
    );
    assert!(check_native_eligibility(&module_with_globals(assign_local)).is_ok());

    // 3. Local `let g` shadows global `g` for both Assign and Var reads.
    let shadow_global = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![
            let_stmt("g", Ty::Int, PirExpr::Int(10)),
            assign_stmt("g", Ty::Int, PirExpr::Int(11)),
            PirStmt::Return(Some(PirExpr::Var("g".to_owned(), Ty::Int))),
        ],
    );
    assert!(check_native_eligibility(&module_with_globals(shadow_global)).is_ok());
}

#[test]
fn native_eligible_global_reads_and_for_range_shadowing() {
    // Reading non-const global `g` fails; reading const global `c` succeeds.
    let read_non_const = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Var("g".to_owned(), Ty::Int)))],
    );
    assert!(check_native_eligibility(&module_with_globals(read_non_const)).is_err());

    let read_const = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Var("c".to_owned(), Ty::Int)))],
    );
    assert!(check_native_eligibility(&module_with_globals(read_const)).is_ok());

    // ForRange: global in `start` fails, global in `end` fails, global in `body` fails,
    // but loop variable `g` shadowing global `g` inside `body` succeeds.
    let bad_start = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![
            PirStmt::ForRange {
                var: "i".to_owned(),
                start: PirExpr::Var("g".to_owned(), Ty::Int),
                end: PirExpr::Int(5),
                inclusive: false,
                body: vec![],
            },
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    );
    assert!(check_native_eligibility(&module_with_globals(bad_start)).is_err());

    let bad_end = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![
            PirStmt::ForRange {
                var: "i".to_owned(),
                start: PirExpr::Int(0),
                end: PirExpr::Var("g".to_owned(), Ty::Int),
                inclusive: false,
                body: vec![],
            },
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    );
    assert!(check_native_eligibility(&module_with_globals(bad_end)).is_err());

    let bad_body = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![
            PirStmt::ForRange {
                var: "i".to_owned(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(3),
                inclusive: false,
                body: vec![PirStmt::Return(Some(PirExpr::Var("g".to_owned(), Ty::Int)))],
            },
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    );
    assert!(check_native_eligibility(&module_with_globals(bad_body)).is_err());

    let shadow_loop_var = make_fn(
        "f",
        vec![],
        Ty::Int,
        vec![
            PirStmt::ForRange {
                var: "g".to_owned(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(3),
                inclusive: false,
                body: vec![PirStmt::Return(Some(PirExpr::Var("g".to_owned(), Ty::Int)))],
            },
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    );
    assert!(check_native_eligibility(&module_with_globals(shadow_loop_var)).is_ok());
}

#[test]
fn clif_compiler_eligibility_and_expr_stmt_continuation() {
    let mixed_forever = make_fn(
        "mixed",
        vec![],
        Ty::Int,
        vec![PirStmt::Forever {
            body: vec![PirStmt::Return(None), PirStmt::Skip],
        }],
    );
    assert!(!is_cranelift_eligible(&mixed_forever));

    let valid_forever = make_fn(
        "ok_loop",
        vec![],
        Ty::Int,
        vec![PirStmt::Forever {
            body: vec![PirStmt::Return(Some(PirExpr::Int(7)))],
        }],
    );
    assert!(is_cranelift_eligible(&valid_forever));

    let float_ret = make_fn(
        "flt",
        vec![],
        Ty::Int,
        vec![PirStmt::Return(Some(PirExpr::Float(1.5)))],
    );
    assert!(!is_cranelift_eligible(&float_ret));

    // PirStmt::Expr must NOT terminate the block early before PirStmt::Return(42).
    let expr_then_ret = make_fn(
        "expr_ret",
        vec![],
        Ty::Int,
        vec![
            PirStmt::Expr(PirExpr::Int(1)),
            PirStmt::Return(Some(PirExpr::Int(42))),
        ],
    );
    let art = compile_single_fn_with_cranelift(&expr_then_ret, &[]).expect("compile expr_ret");
    assert!(
        art.clif_ir.contains("42"),
        "expected return 42 in CLIF IR:\n{}",
        art.clif_ir
    );
}

#[test]
fn native_object_link_error_paths_and_temp_object_cleanup() {
    let dir = fresh_temp_dir("link_err");
    let missing_rt = dir.join("missing.a");
    let out_bin = dir.join("out_bin");
    assert!(link_object_bytes(b"", &missing_rt, &out_bin).is_err());

    let fake_rt = dir.join("libprpl_rt.a");
    fs::write(&fake_rt, b"not a real archive").expect("write fake archive");

    // Parent of out_bin is a regular file -> create_dir_all fails.
    let blocker = dir.join("blocker");
    fs::write(&blocker, b"x").expect("write blocker");
    assert!(link_object_bytes(b"", &fake_rt, &blocker.join("bin")).is_err());

    // Pre-create expected temp `.o` path as a directory -> fs::write fails.
    let obj_blocker = out_bin.with_extension(format!("clif.{}.o", std::process::id()));
    fs::create_dir(&obj_blocker).expect("dir at obj path");
    assert!(link_object_bytes(b"bad", &fake_rt, &out_bin).is_err());
    fs::remove_dir(&obj_blocker).expect("rm dir blocker");

    // Invalid object bytes -> linker fails AND temp `.o` file is cleaned up.
    assert!(link_object_bytes(b"not an elf object", &fake_rt, &out_bin).is_err());
    assert!(
        !obj_blocker.exists(),
        "temp object file must be removed after failed link"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn native_lower_expr_covers_text_float_list_and_method_errors() {
    let func = make_fn(
        "mix",
        vec![("s", Ty::Text), ("f", Ty::Float)],
        Ty::Int,
        vec![
            let_stmt(
                "m1",
                Ty::Float,
                PirExpr::Call {
                    line: 1,
                    callee: "min".to_owned(),
                    args: vec![PirExpr::Var("f".to_owned(), Ty::Float), PirExpr::Int(3)],
                    ret_ty: Ty::Float,
                },
            ),
            let_stmt(
                "m2",
                Ty::Float,
                PirExpr::Call {
                    line: 1,
                    callee: "max".to_owned(),
                    args: vec![PirExpr::Int(2), PirExpr::Var("f".to_owned(), Ty::Float)],
                    ret_ty: Ty::Float,
                },
            ),
            let_stmt(
                "xs",
                Ty::List(Box::new(Ty::Float)),
                PirExpr::List {
                    items: vec![
                        (false, PirExpr::Var("m1".to_owned(), Ty::Float)),
                        (false, PirExpr::Var("m2".to_owned(), Ty::Float)),
                        (false, PirExpr::Float(1.0)),
                        (false, PirExpr::Float(2.0)),
                        (false, PirExpr::Float(3.0)),
                    ],
                    elem_ty: Ty::Unknown,
                },
            ),
            let_stmt(
                "first",
                Ty::Float,
                PirExpr::Index {
                    line: 1,
                    base: Box::new(PirExpr::Var("xs".to_owned(), Ty::List(Box::new(Ty::Float)))),
                    index: Box::new(PirExpr::Int(0)),
                    ty: Ty::Unknown,
                },
            ),
            let_stmt(
                "n1",
                Ty::Int,
                PirExpr::MethodCall {
                    line: 1,
                    receiver: Box::new(PirExpr::Var("s".to_owned(), Ty::Text)),
                    method: "len".to_owned(),
                    args: vec![],
                    ret_ty: Ty::Int,
                },
            ),
            let_stmt("n2", Ty::Int, PirExpr::ListLen("s".to_owned())),
            PirStmt::Return(Some(PirExpr::Binary {
                line: 1,
                op: BinOp::Add,
                left: Box::new(PirExpr::Var("n1".to_owned(), Ty::Int)),
                right: Box::new(PirExpr::Var("n2".to_owned(), Ty::Int)),
                ty: Ty::Unknown,
            })),
        ],
    );
    let module = empty_module(vec![func], Vec::new());
    let art = compile_native_object(&module).expect("compile native object");
    assert!(!art.object_bytes.is_empty());
}

#[test]
fn native_lower_expr_rejects_push_with_wrong_arity() {
    // MethodCall("push") with wrong arity (0 args) must fail lowering cleanly.
    let bad_push = make_fn(
        "bad_push",
        vec![("xs", Ty::List(Box::new(Ty::Int)))],
        Ty::Int,
        vec![
            PirStmt::Expr(PirExpr::MethodCall {
                line: 1,
                receiver: Box::new(PirExpr::Var("xs".to_owned(), Ty::List(Box::new(Ty::Int)))),
                method: "push".to_owned(),
                args: vec![],
                ret_ty: Ty::Int,
            }),
            PirStmt::Return(Some(PirExpr::Int(0))),
        ],
    );
    let bad_mod = empty_module(vec![bad_push], Vec::new());
    assert!(compile_native_object(&bad_mod).is_err());
}
