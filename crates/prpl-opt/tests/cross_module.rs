//! Integration tests for Task 5.7 (`HG-1`): cross-module call/alias/purity
//! facts feeding `prpl-opt` pure inlining and range-seeded E-graph passes.

use prpl_backend_c11::{compile_c11_to_binary, emit_c11};
use prpl_check::{Ty, check_program};
use prpl_opt::{
    CrossModuleCatalog, CrossModuleFnFact, EffectClass, IntRange, optimize_pir_with_cross_module,
};
use prpl_pir::{PirExpr, PirModule, PirStmt, lower_program};
use prpl_syntax::ast::BinOp;
use prpl_syntax::parse;
use prpl_vm::{VmConfig, run_program};
use std::process::Command;
use tempfile::tempdir;

fn lower_src(src: &str, file: &str) -> (prpl_syntax::ast::Program, PirModule) {
    let parsed = parse(src, file);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, file);
    let pir = lower_program(&parsed.program, &checked);
    (parsed.program, pir)
}

fn empty_pir() -> PirModule {
    let (_, mut pir) = lower_src("let _seed = 0\n", "empty.prpl");
    pir.main_stmts.clear();
    pir
}

#[test]
fn pure_cross_module_helper_inlines_and_matches_vm_and_c11_conformance() {
    // External module defines a pure helper `scale_plus(x) = x * 3 + 5`.
    let ext_src = "fn scale_plus(x: int): int { return x * 3 + 5 }\n";
    let (_, ext_pir) = lower_src(ext_src, "ext_math.prpl");

    let mut catalog = CrossModuleCatalog::new();
    catalog.register_pir_module(&ext_pir);
    assert!(
        catalog.inline_candidate("scale_plus").is_some(),
        "pure scalar helper must be inline-eligible"
    );

    // Caller module invokes `scale_plus(7)` and prints the result.
    let caller_src = concat!(
        "fn scale_plus(x: int): int { return x * 3 + 5 }\n",
        "let v = scale_plus(7)\n",
        "print(v)\n",
    );
    let (caller_prog, mut caller_pir) = lower_src(caller_src, "caller.prpl");
    // Remove local definition to simulate cross-module call resolved via catalog.
    caller_pir.functions.retain(|f| f.name != "scale_plus");

    let (opt_pir, opt_report, cm_report) =
        optimize_pir_with_cross_module(&caller_pir, &catalog).expect("cross-module opt");
    assert_eq!(cm_report.cross_module_inlined, 1);
    assert_eq!(cm_report.cross_module_rejected_impure, 0);
    assert!(opt_report.calls_inlined >= 1);
    assert!(opt_report.constants_folded >= 2);

    // Verify optimized PIR compiles standalone without the external function definition
    // and matches the full unoptimized VM output bit-for-bit.
    let dir = tempdir().expect("tempdir");
    let bin = dir.path().join("cross_mod_inlined");
    let c_src = emit_c11(&opt_pir, None).expect("emit_c11");
    compile_c11_to_binary(&c_src, &bin).expect("compile c11");
    let exec = Command::new(&bin).output().expect("run bin");
    assert!(exec.status.success());

    let vm = run_program(&caller_prog, &VmConfig::default());
    assert_eq!(String::from_utf8_lossy(&exec.stdout), vm.stdout);
    assert_eq!(vm.stdout, "26\n");
}

#[test]
fn impure_readonly_and_mutating_cross_module_callees_fail_closed() {
    let mut catalog = CrossModuleCatalog::new();
    let dummy_body = (
        vec!["x".to_owned()],
        PirExpr::Binary {
            op: BinOp::Add,
            left: Box::new(PirExpr::Var("x".to_owned(), Ty::Int)),
            right: Box::new(PirExpr::Int(1)),
            ty: Ty::Int,
            line: 1,
        },
    );

    // 1. Impure callee (even with an inline_body attached) MUST be rejected.
    catalog.insert(CrossModuleFnFact {
        name: "impure_bump".to_owned(),
        effect: EffectClass::Impure,
        readonly_params: vec![true],
        noalias_params: true,
        return_range: None,
        inline_body: Some(dummy_body.clone()),
    });
    // 2. ReadOnly callee MUST be rejected for pure inlining.
    catalog.insert(CrossModuleFnFact {
        name: "readonly_clock".to_owned(),
        effect: EffectClass::ReadOnly,
        readonly_params: vec![true],
        noalias_params: true,
        return_range: None,
        inline_body: Some(dummy_body.clone()),
    });
    // 3. Mutating/non-readonly parameter callee MUST be rejected.
    catalog.insert(CrossModuleFnFact {
        name: "mut_param_fn".to_owned(),
        effect: EffectClass::Pure,
        readonly_params: vec![false],
        noalias_params: false,
        return_range: None,
        inline_body: Some(dummy_body),
    });

    assert!(catalog.inline_candidate("impure_bump").is_none());
    assert!(catalog.inline_candidate("readonly_clock").is_none());
    assert!(catalog.inline_candidate("mut_param_fn").is_none());

    let mut module = empty_pir();
    for (idx, callee) in ["impure_bump", "readonly_clock", "mut_param_fn"]
        .into_iter()
        .enumerate()
    {
        module.main_stmts.push(PirStmt::Let {
            input: None,
            array: None,
            name: format!("r{idx}"),
            ty: Ty::Int,
            value: PirExpr::Call {
                callee: callee.to_owned(),
                args: vec![PirExpr::Int(10)],
                ret_ty: Ty::Int,
                line: idx + 1,
            },
        });
    }

    let (opt_pir, _, cm_report) =
        optimize_pir_with_cross_module(&module, &catalog).expect("fail-closed opt");
    assert_eq!(cm_report.cross_module_inlined, 0);
    assert_eq!(cm_report.cross_module_rejected_impure, 3);
    // All 3 calls must remain intact in main_stmts.
    assert_eq!(opt_pir.main_stmts.len(), 3);
    for stmt in &opt_pir.main_stmts {
        assert!(matches!(
            stmt,
            PirStmt::Let {
                value: PirExpr::Call { .. },
                ..
            }
        ));
    }
}

#[test]
fn cross_module_return_range_unlocks_egraph_power_of_two_mask_rewrite() {
    let mut catalog = CrossModuleCatalog::new();
    catalog.insert(CrossModuleFnFact {
        name: "read_byte_pure".to_owned(),
        effect: EffectClass::Pure,
        readonly_params: vec![],
        noalias_params: true,
        return_range: Some(IntRange {
            min: Some(0),
            max: Some(255),
        }),
        inline_body: None,
    });

    // let b = read_byte_pure(); let m = b % 16;  ==>  m = bits.and(b, 15)
    let mut module = empty_pir();
    module.main_stmts.push(PirStmt::Let {
        input: None,
        array: None,
        name: "b".to_owned(),
        ty: Ty::Int,
        value: PirExpr::Call {
            callee: "read_byte_pure".to_owned(),
            args: vec![],
            ret_ty: Ty::Int,
            line: 1,
        },
    });
    module.main_stmts.push(PirStmt::Let {
        input: None,
        array: None,
        name: "m".to_owned(),
        ty: Ty::Int,
        value: PirExpr::Binary {
            op: BinOp::Rem,
            left: Box::new(PirExpr::Var("b".to_owned(), Ty::Int)),
            right: Box::new(PirExpr::Int(16)),
            ty: Ty::Int,
            line: 2,
        },
    });

    let (opt_pir, _, cm_report) =
        optimize_pir_with_cross_module(&module, &catalog).expect("egraph range opt");
    assert_eq!(cm_report.cross_module_egraph_rewrites, 1);
    assert!(
        matches!(
            &opt_pir.main_stmts[1],
            PirStmt::Let {
                value: PirExpr::Call { callee, .. },
                ..
            } if callee == "bits.and"
        ),
        "expected b % 16 to rewrite to bits.and(b, 15), got {:?}",
        opt_pir.main_stmts[1]
    );
}
