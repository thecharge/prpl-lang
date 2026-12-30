//! Table-driven unit tests for `cost_model`, `regions`, and `pco` in `prpl-opt`.

use prpl_check::{Ty, check_program};
use prpl_opt::{
    ModuleFacts, OptEvidence, OptKind, PcoLedger, RewindKind, SpecializationPlan, TargetCostModel,
    TargetKind, WorkloadShape, analyze_loop_region, analyze_restartable_block, certify_loop_rewind,
    certify_module, certify_range_bounds_target, check_static_budget, plan_dictionary_column,
    select_specialization,
};
use prpl_pir::{PirExpr, PirModule, PirPrintPart, PirStmt, lower_program};
use prpl_syntax::ast::{AssignOp, BinOp};
use prpl_syntax::parse;

fn lower(src: &str) -> PirModule {
    let parsed = parse(src, "opt_unit.prpl");
    assert!(parsed.diags.is_empty(), "parse: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "opt_unit.prpl");
    lower_program(&parsed.program, &checked)
}

fn shape(elements: usize, elem_bytes: u32, strict_float_order: bool) -> WorkloadShape {
    WorkloadShape {
        elements,
        elem_bytes,
        semantics_proved: true,
        strict_float_order,
    }
}

#[test]
fn cost_model_cpu_and_gpu_specialization_boundaries() {
    let cases = [
        (
            TargetKind::CpuScalar,
            shape(1024, 8, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::CpuAvx2,
            shape(0, 8, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::CpuAvx2,
            shape(64, 0, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::CpuAvx2,
            shape(15, 8, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::CpuAvx2,
            shape(16, 8, false),
            SpecializationPlan::CpuSimd {
                lanes: 4,
                align_bytes: 32,
            },
        ),
        (
            TargetKind::CpuAvx2,
            shape(64, 32, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::CpuAvx2,
            shape(64, 16, false),
            SpecializationPlan::CpuSimd {
                lanes: 2,
                align_bytes: 32,
            },
        ),
        (
            TargetKind::CpuAvx512,
            shape(32, 8, false),
            SpecializationPlan::CpuSimd {
                lanes: 8,
                align_bytes: 64,
            },
        ),
        (
            TargetKind::CpuNeon,
            shape(16, 8, false),
            SpecializationPlan::CpuSimd {
                lanes: 2,
                align_bytes: 16,
            },
        ),
    ];
    for (target, wl, expected) in cases {
        let model = TargetCostModel::for_target(target);
        assert_eq!(
            select_specialization(model, wl),
            expected,
            "{target:?} {wl:?}"
        );
    }
}

#[test]
fn cost_model_gpu_mcu_and_wasm_specialization_boundaries() {
    let cases = [
        (
            TargetKind::GpuCompute,
            shape(4095, 4, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::GpuCompute,
            shape(4096, 4, true),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::GpuCompute,
            shape(4096, 4, false),
            SpecializationPlan::GpuOffload { workgroup_size: 64 },
        ),
        (
            TargetKind::McuStatic,
            shape(16_384, 1, false),
            SpecializationPlan::McuStaticBuffer { bytes: 16_384 },
        ),
        (
            TargetKind::McuStatic,
            shape(16_385, 1, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::McuStatic,
            shape(usize::MAX, 2, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::WasmEdge,
            shape(256 * 65_536, 1, false),
            SpecializationPlan::WasmBounded { pages: 256 },
        ),
        (
            TargetKind::WasmEdge,
            shape(256 * 65_536 + 1, 1, false),
            SpecializationPlan::ScalarFallback,
        ),
        (
            TargetKind::WasmEdge,
            shape(usize::MAX, 2, false),
            SpecializationPlan::ScalarFallback,
        ),
    ];
    for (target, wl, expected) in cases {
        let model = TargetCostModel::for_target(target);
        assert_eq!(
            select_specialization(model, wl),
            expected,
            "{target:?} {wl:?}"
        );
    }
}

#[test]
fn cost_model_budget_dictionary_and_restartable_blocks() {
    let mcu = TargetCostModel::for_target(TargetKind::McuStatic);
    let cpu = TargetCostModel::for_target(TargetKind::CpuAvx2);
    assert_eq!(check_static_budget(mcu, 16_384, 0, None), Ok(16_384));
    assert!(check_static_budget(mcu, 16_385, 0, None).is_err());
    assert_eq!(check_static_budget(mcu, 1000, 0, Some(32_000)), Ok(1000));
    assert_eq!(
        check_static_budget(mcu, 20_000, 0, Some(32_000))
            .unwrap_err()
            .budget_bytes,
        16_384
    );
    assert_eq!(check_static_budget(cpu, 1024, 1024, None), Ok(2048));
    assert_eq!(check_static_budget(cpu, 2048, 2048, Some(4096)), Ok(4096));

    let dict_cases = [
        (10, 255, 1, 10),
        (10, 256, 2, 20),
        (10, 65_535, 2, 20),
        (10, 65_536, 0, 160),
    ];
    for (rows, distinct, code_bytes, encoded_bytes) in dict_cases {
        let plan = plan_dictionary_column(rows, distinct);
        assert_eq!(plan.code_bytes, code_bytes, "distinct={distinct}");
        assert_eq!(plan.encoded_bytes, encoded_bytes, "distinct={distinct}");
    }

    let pir = lower("fn f(x: int): int { return x }\n");
    let facts = ModuleFacts::analyze(&pir);
    let impure_expr = PirExpr::Binary {
        op: BinOp::Div,
        left: Box::new(PirExpr::Int(10)),
        right: Box::new(PirExpr::Int(2)),
        ty: Ty::Int,
        line: 1,
    };
    let ok_if = PirStmt::If {
        cond: PirExpr::Bool(true),
        then_body: vec![PirStmt::Skip],
        else_body: vec![PirStmt::Stop],
    };
    assert!(analyze_restartable_block(&[ok_if], &facts).restartable);

    let bad_blocks: Vec<(&str, PirStmt)> = vec![
        ("impure_expr", PirStmt::Expr(impure_expr.clone())),
        (
            "impure_if_cond",
            PirStmt::If {
                cond: impure_expr.clone(),
                then_body: vec![],
                else_body: vec![],
            },
        ),
        (
            "impure_if_else",
            PirStmt::If {
                cond: PirExpr::Bool(true),
                then_body: vec![],
                else_body: vec![PirStmt::Exit(None)],
            },
        ),
        ("defer", PirStmt::Defer(PirExpr::Int(1))),
        ("yield", PirStmt::Yield(PirExpr::Int(1))),
        (
            "unsupported_while",
            PirStmt::While {
                cond: PirExpr::Bool(false),
                body: vec![],
            },
        ),
    ];
    for (label, stmt) in bad_blocks {
        let plan = analyze_restartable_block(&[stmt], &facts);
        assert!(!plan.restartable, "{label} should not be restartable");
        assert!(plan.rejection_reason.is_some());
    }
}

#[test]
fn regions_handles_locals_carried_bindings_scope_and_escapes() {
    let mut pir =
        lower("fn mutator(mut xs: int[]) { xs[0] = 1 }\nfn pure_fn(x: int): int { return x }\n");
    let local_idx_body = vec![
        PirStmt::Let {
            name: "tmp".into(),
            ty: Ty::List(Box::new(Ty::Int)),
            value: PirExpr::List {
                items: vec![(false, PirExpr::Int(1))],
                elem_ty: Ty::Int,
            },
            input: None,
            array: None,
        },
        PirStmt::AssignTarget {
            target: PirExpr::Index {
                base: Box::new(PirExpr::Var("tmp".into(), Ty::List(Box::new(Ty::Int)))),
                index: Box::new(PirExpr::Int(0)),
                ty: Ty::Int,
                line: 1,
            },
            op: AssignOp::Set,
            value: PirExpr::Int(2),
            contract: None,
            guard: None,
            line: 1,
        },
        PirStmt::Assign {
            name: "outer_text".into(),
            op: AssignOp::Set,
            value: PirExpr::Text("hi".into()),
            ty: Ty::Text,
            line: 1,
        },
        PirStmt::Assign {
            name: "outer_int".into(),
            op: AssignOp::Set,
            value: PirExpr::Int(5),
            ty: Ty::Int,
            line: 1,
        },
    ];
    let arena_plan = analyze_loop_region(&pir, &local_idx_body);
    assert_eq!(arena_plan.rewind_kind, RewindKind::Arena);
    assert!(!arena_plan.escapes);
    assert!(arena_plan.carried_bindings.contains_key("outer_text"));
    assert!(!arena_plan.carried_bindings.contains_key("outer_int"));

    let scope_plan = analyze_loop_region(&pir, &[PirStmt::Return(Some(PirExpr::Int(1)))]);
    assert_eq!(scope_plan.rewind_kind, RewindKind::Scope);

    let defer_plan = analyze_loop_region(&pir, &[PirStmt::Defer(PirExpr::Int(1))]);
    assert_eq!(defer_plan.rewind_kind, RewindKind::Scope);
    assert!(certify_loop_rewind(&pir, "f", &local_idx_body).selected);
    assert!(certify_loop_rewind(&pir, "f", &[PirStmt::Defer(PirExpr::Int(0))]).selected);
    pir.main_stmts.clear();
}

#[test]
fn regions_detects_escape_patterns_and_fails_closed() {
    let pir =
        lower("fn mutator(mut xs: int[]) { xs[0] = 1 }\nfn pure_fn(x: int): int { return x }\n");
    let escape_bodies: Vec<(&str, Vec<PirStmt>)> = vec![
        (
            "outer_index_write",
            vec![PirStmt::AssignTarget {
                target: PirExpr::Index {
                    base: Box::new(PirExpr::Var("outer".into(), Ty::List(Box::new(Ty::Int)))),
                    index: Box::new(PirExpr::Int(0)),
                    ty: Ty::Int,
                    line: 1,
                },
                op: AssignOp::Set,
                value: PirExpr::Int(1),
                contract: None,
                guard: None,
                line: 1,
            }],
        ),
        (
            "lambda_escape",
            vec![PirStmt::Expr(PirExpr::Lambda {
                params: vec![],
                body: vec![],
                ret_ty: Ty::Void,
            })],
        ),
        (
            "mut_param_call",
            vec![PirStmt::Expr(PirExpr::Call {
                callee: "mutator".into(),
                args: vec![PirExpr::Var("outer".into(), Ty::List(Box::new(Ty::Int)))],
                ret_ty: Ty::Void,
                line: 1,
            })],
        ),
    ];
    for (label, body) in escape_bodies {
        let plan = analyze_loop_region(&pir, &body);
        assert_eq!(plan.rewind_kind, RewindKind::None, "{label}");
        assert!(plan.escapes, "{label}");
    }
    let esc_cert = certify_loop_rewind(
        &pir,
        "f",
        &[PirStmt::Expr(PirExpr::Lambda {
            params: vec![],
            body: vec![],
            ret_ty: Ty::Void,
        })],
    );
    assert!(!esc_cert.selected);
    assert_eq!(esc_cert.evidence, OptEvidence::Unknown);
}

#[test]
fn pco_ledger_strings_and_json_escaping() {
    for (ev, s) in [
        (OptEvidence::Proved, "Proved"),
        (OptEvidence::Bounded, "Bounded"),
        (OptEvidence::Tested, "Tested"),
        (OptEvidence::Unknown, "Unknown"),
        (OptEvidence::Failed, "Failed"),
    ] {
        assert_eq!(ev.as_str(), s);
    }
    for (k, s) in [
        (OptKind::RegionRewind, "RegionRewind"),
        (OptKind::BoundsCheckElision, "BoundsCheckElision"),
        (OptKind::PureStreamFusion, "PureStreamFusion"),
        (OptKind::StorageReuse, "StorageReuse"),
    ] {
        assert_eq!(k.as_str(), s);
    }

    let mut ledger = PcoLedger::new();
    assert!(ledger.to_json().contains("\"certificates\": []"));
    assert!(ledger.select_if_proved(
        OptKind::RegionRewind,
        "fn\"a\\b",
        "site\n\r\t\x07",
        OptEvidence::Proved,
        "ok"
    ));
    assert!(!ledger.select_if_proved(
        OptKind::BoundsCheckElision,
        "f2",
        "s2",
        OptEvidence::Bounded,
        "bounded"
    ));
    assert_eq!(ledger.selected_count(), 1);
    assert_eq!(ledger.fallback_count(), 1);
    let json = ledger.to_json();
    assert!(json.contains("fn\\\"a\\\\b"), "{json}");
    assert!(json.contains("site\\n\\r\\t\\u0007"), "{json}");
    assert!(json.contains("},\n    {"), "{json}");
}

#[test]
fn pco_range_bounds_certification_accepts_and_rejects_mutations() {
    let pir = lower(
        "fn f(xs: int[]): int {\n  let mut s = 0\n  for i in 0..len(xs) {\n    s += xs[i]\n  }\n  return s\n}\n",
    );
    let len_call = PirExpr::Call {
        callee: "len".into(),
        args: vec![PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)))],
        ret_ty: Ty::Int,
        line: 1,
    };
    let len_method = PirExpr::MethodCall {
        receiver: Box::new(PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)))),
        method: "len".into(),
        args: vec![],
        ret_ty: Ty::Int,
        line: 1,
    };
    assert_eq!(
        certify_range_bounds_target(&pir, "f", "i", &PirExpr::Int(0), &len_call, false, &[]),
        Some("xs".into())
    );
    assert_eq!(
        certify_range_bounds_target(&pir, "f", "i", &PirExpr::Int(0), &len_method, false, &[]),
        Some("xs".into())
    );
    assert_eq!(
        certify_range_bounds_target(
            &pir,
            "f",
            "i",
            &PirExpr::Int(0),
            &PirExpr::ListLen("xs".into()),
            false,
            &[]
        ),
        Some("xs".into())
    );
    // Reject non-zero start, inclusive, mutated arr, or mutated induction var.
    assert_eq!(
        certify_range_bounds_target(&pir, "f", "i", &PirExpr::Int(1), &len_call, false, &[]),
        None
    );
    assert_eq!(
        certify_range_bounds_target(&pir, "f", "i", &PirExpr::Int(0), &len_call, true, &[]),
        None
    );
    let mut_arr = vec![PirStmt::Assign {
        name: "xs".into(),
        op: AssignOp::Set,
        value: PirExpr::List {
            items: vec![],
            elem_ty: Ty::Int,
        },
        ty: Ty::List(Box::new(Ty::Int)),
        line: 1,
    }];
    assert_eq!(
        certify_range_bounds_target(&pir, "f", "i", &PirExpr::Int(0), &len_call, false, &mut_arr),
        None
    );
    let mut_i = vec![PirStmt::Assign {
        name: "i".into(),
        op: AssignOp::Add,
        value: PirExpr::Int(1),
        ty: Ty::Int,
        line: 1,
    }];
    assert_eq!(
        certify_range_bounds_target(&pir, "f", "i", &PirExpr::Int(0), &len_call, false, &mut_i),
        None
    );
}

#[test]
fn certify_module_traverses_main_loops_prints_asserts_and_streams() {
    let mut pir = lower(
        "fn f(xs: int[]): int {\n  let mut s = 0\n  for i in 0..len(xs) {\n    s += xs[i]\n  }\n  return s\n}\nlet ys = [1, 2, 3]\nprint(ys[0])\n",
    );
    pir.main_stmts.push(PirStmt::Assert {
        cond: PirExpr::Bool(true),
        message: PirExpr::Text("ok".into()),
        line: 1,
    });
    pir.main_stmts.push(PirStmt::Print(vec![PirPrintPart::Expr(
        PirExpr::Index {
            base: Box::new(PirExpr::Var("ys".into(), Ty::List(Box::new(Ty::Int)))),
            index: Box::new(PirExpr::Int(0)),
            ty: Ty::Int,
            line: 1,
        },
        Ty::Int,
    )]));
    pir.main_stmts.push(PirStmt::While {
        cond: PirExpr::Bool(false),
        body: vec![PirStmt::Stop],
    });
    pir.main_stmts.push(PirStmt::Forever {
        body: vec![PirStmt::Stop],
    });
    pir.main_stmts.push(PirStmt::Expr(PirExpr::Call {
        callee: "map".into(),
        args: vec![PirExpr::Var("ys".into(), Ty::List(Box::new(Ty::Int)))],
        ret_ty: Ty::List(Box::new(Ty::Int)),
        line: 1,
    }));
    let ledger = certify_module(&pir);
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.function == "f" && c.kind == OptKind::BoundsCheckElision && c.selected)
    );
    assert!(
        ledger.certificates.iter().any(|c| c.function == "<main>"
            && c.kind == OptKind::BoundsCheckElision
            && !c.selected)
    );
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.function == "<main>" && c.kind == OptKind::RegionRewind && c.selected)
    );
    assert!(
        ledger
            .certificates
            .iter()
            .any(|c| c.function == "<main>" && c.kind == OptKind::PureStreamFusion && c.selected)
    );
}
