use super::*;
use prpl_pir::lower_program;
use prpl_syntax::parse;

#[path = "ir_emit_mutation_tests.rs"]
mod mutation_tests;

#[test]
fn signature_errors_leave_output_untouched_and_allow_recovery() {
    let parsed = parse("fn id(x: int): int { return x }\n", "id.prpl");
    let checked = prpl_check::check_program(&parsed.program, "id.prpl");
    let mut module = lower_program(&parsed.program, &checked);
    let f = &mut module.functions[0];
    let mut out = String::from("; previous function\n");
    f.ret = Ty::Text;
    assert_eq!(emit_llvm_fn(&mut out, f), None);
    f.ret = Ty::Int;
    f.params.push(("other".into(), Ty::Text));
    assert_eq!(emit_params(f), None);
    assert_eq!(emit_llvm_fn(&mut out, f), None);
    assert_eq!(out, "; previous function\n");
    f.params.pop();
    assert_eq!(emit_params(f).as_deref(), Some("i64 %arg.0"));
    assert_eq!(emit_llvm_fn(&mut out, f), Some(()));
    assert!(out.contains("ret i64 %arg.0"));
}

#[test]
fn unresolved_right_operand_emits_no_instruction_and_can_be_retried() {
    let parsed = parse("fn id(x: int): int { return x }\n", "id.prpl");
    let checked = prpl_check::check_program(&parsed.program, "id.prpl");
    let module = lower_program(&parsed.program, &checked);
    let mut emitter = LlvmFnEmitter::new(&module.functions[0], None, BTreeSet::new());
    let mut out = String::new();
    let mut add = |name: &str, out: &mut String| {
        let right = PirExpr::Var(name.into(), Ty::Int);
        emitter.emit_binary(out, BinOp::Add, &PirExpr::Int(7), &right, &Ty::Int)
    };
    assert_eq!(add("missing", &mut out), None);
    assert!(out.is_empty());
    assert_eq!(add("x", &mut out), Some(("%t1".into(), "i64")));
    assert!(out.contains("@llvm.sadd.with.overflow.i64(i64 7, i64 %arg.0)"));
    assert!(out.contains("call void @llvm.trap()"));
}

#[test]
fn unsupported_index_is_never_replaced_with_zero() {
    let src = "fn get(xs: int[]): int { return xs[0] }\nfn id(x: int): int { return x }\n";
    let parsed = parse(src, "index.prpl");
    let checked = prpl_check::check_program(&parsed.program, "index.prpl");
    let pir = lower_program(&parsed.program, &checked);
    assert!(!can_emit_llvm_fn(&pir.functions[0]));
    let ir = emit_typed_llvm_ir(&pir, None);
    assert!(!ir.contains("prpl_llvm_get"));
    assert!(ir.contains("prpl_llvm_id"));
}

#[test]
fn typed_returns_and_branch_termination_are_required() {
    let parsed = parse(
        "fn choose(x: int): int { let y = x + 1\nif x < 0 { return x } else { return y } }\n",
        "choose.prpl",
    );
    let checked = prpl_check::check_program(&parsed.program, "choose.prpl");
    assert!(parsed.diags.is_empty() && checked.diags.is_empty());
    let mut module = lower_program(&parsed.program, &checked);
    let f = &mut module.functions[0];
    let mut ir = String::new();
    assert_eq!(emit_llvm_fn(&mut ir, f), Some(()));
    assert_eq!(ir.matches("ret i64").count(), 2);
    assert!(ir.contains("@llvm.sadd.with.overflow.i64(i64 %arg.0, i64 1)"));
    assert!(!ir.contains("cont."));
    f.body.clear();
    assert!(!can_emit_llvm_fn(f));
    f.body.push(PirStmt::Return(None));
    assert!(!can_emit_llvm_fn(f));
    f.ret = Ty::Void;
    assert!(can_emit_llvm_fn(f));
    f.body.clear();
    assert!(can_emit_llvm_fn(f));
    f.body.push(PirStmt::Return(Some(PirExpr::Int(1))));
    assert!(!can_emit_llvm_fn(f));
}

#[test]
fn operators_require_matching_operands_and_results() {
    let parsed = parse("fn id(x: int): int { return x }\n", "id.prpl");
    let checked = prpl_check::check_program(&parsed.program, "id.prpl");
    let module = lower_program(&parsed.program, &checked);
    let mut emitter = LlvmFnEmitter::new(&module.functions[0], None, BTreeSet::new());
    let int = PirExpr::Int(3);
    let float = PirExpr::Float(3.0);
    let flag = PirExpr::Bool(false);
    for (lhs, rhs, op, ty) in [
        (&int, &float, BinOp::Eq, Ty::Bool),
        (&int, &int, BinOp::Add, Ty::Bool),
        (&float, &float, BinOp::Add, Ty::Bool),
        (&flag, &flag, BinOp::Add, Ty::Int),
        (&int, &int, BinOp::And, Ty::Bool),
    ] {
        assert!(
            emitter
                .emit_binary(&mut String::new(), op, lhs, rhs, &ty)
                .is_none()
        );
    }
    for (operand, ty, ops) in [
        (&int, Ty::Int, &[BinOp::Add, BinOp::Sub, BinOp::Mul][..]),
        (
            &int,
            Ty::Bool,
            &[
                BinOp::Eq,
                BinOp::Ne,
                BinOp::Lt,
                BinOp::Le,
                BinOp::Gt,
                BinOp::Ge,
            ],
        ),
        (
            &flag,
            Ty::Bool,
            &[BinOp::And, BinOp::Or, BinOp::Eq, BinOp::Ne],
        ),
    ] {
        for op in ops {
            let (_, actual) = emitter
                .emit_binary(&mut String::new(), *op, operand, operand, &ty)
                .unwrap();
            assert_eq!(Some(actual), llvm_ty(&ty));
        }
    }
}

#[test]
fn signatures_and_branch_names_separate_distinct_programs() {
    let parsed = parse("fn id(x: int): int { return x }\n", "id.prpl");
    let checked = prpl_check::check_program(&parsed.program, "id.prpl");
    let mut module = lower_program(&parsed.program, &checked);
    let f = &mut module.functions[0];
    assert_eq!(sanitize_sym("pkg.name_2"), "pkg_name_2");
    for (element, expected) in [
        (Ty::Int, Some("ptr")),
        (Ty::Float, Some("ptr")),
        (Ty::Text, None),
    ] {
        assert_eq!(llvm_ty(&Ty::List(Box::new(element))), expected);
    }
    let mut emitter = LlvmFnEmitter::new(f, None, BTreeSet::new());
    assert_ne!(emitter.fresh_lbl("then"), emitter.fresh_lbl("then"));
    f.markers.is_cold = true;
    let mut ir = String::new();
    assert_eq!(emit_llvm_fn(&mut ir, f), Some(()));
    assert!(ir.contains(" cold {"));
    f.is_generator = true;
    assert!(!can_emit_llvm_fn(f));
    f.is_generator = false;
    f.is_isolated = true;
    assert!(!can_emit_llvm_fn(f));
    f.is_isolated = false;
    f.stage_name = Some("worker".into());
    assert!(!can_emit_llvm_fn(f));
}

#[test]
fn floating_and_unary_operations_emit_the_requested_instruction() {
    let parsed = parse("fn id(x: float): float { return x }\n", "id.prpl");
    let checked = prpl_check::check_program(&parsed.program, "id.prpl");
    let module = lower_program(&parsed.program, &checked);
    let mut emitter = LlvmFnEmitter::new(&module.functions[0], None, BTreeSet::new());
    for (op, operand, instruction) in [
        (UnaryOp::Not, PirExpr::Bool(false), "xor i1 false, true"),
        (
            UnaryOp::Neg,
            PirExpr::Float(1.0),
            "fneg double 0x3FF0000000000000",
        ),
    ] {
        let mut out = String::new();
        emitter.emit_unary(&mut out, op, &operand).unwrap();
        assert!(out.contains(instruction), "{out}");
    }
    for (op, instruction, result) in [
        (BinOp::Add, "fadd", "double"),
        (BinOp::Sub, "fsub", "double"),
        (BinOp::Mul, "fmul", "double"),
        (BinOp::Div, "fdiv", "double"),
        (BinOp::Lt, "fcmp olt", "i1"),
        (BinOp::Le, "fcmp ole", "i1"),
        (BinOp::Gt, "fcmp ogt", "i1"),
        (BinOp::Ge, "fcmp oge", "i1"),
        (BinOp::Eq, "fcmp oeq", "i1"),
        (BinOp::Ne, "fcmp one", "i1"),
    ] {
        let mut out = String::new();
        let (_, ty) = emit_float_bin(&mut out, "%v", op, "%a", "%b").unwrap();
        assert_eq!(ty, result);
        assert_eq!(out, format!("  %v = {instruction} double %a, %b\n"));
    }
}

#[test]
fn execute_typed_binary_expressions_and_keep_parameter_names_local() {
    let source = concat!(
        "fn same(a: bool, b: bool): bool { return a == b }\n",
        "fn different(a: bool, b: bool): bool { return a != b }\n",
        "fn above(x: float): bool { return x > 0.00000003 }\n",
        "fn plus(entry: int, t0: int): int { return entry + t0 }\n",
    );
    let parsed = parse(source, "typed.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "typed.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let module = lower_program(&parsed.program, &checked);
    assert!(module.functions.iter().all(can_emit_llvm_fn));
    let ir = emit_typed_llvm_ir(&module, None);
    let dir = tempfile::tempdir().unwrap();
    let ll = dir.path().join("typed.ll");
    let harness = dir.path().join("caller.c");
    let program = dir
        .path()
        .join("caller")
        .with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::write(&ll, &ir).unwrap();
    std::fs::write(
        &harness,
        r"
#include <stdbool.h>
#include <stdint.h>
extern bool prpl_llvm_same(bool, bool);
extern bool prpl_llvm_different(bool, bool);
extern bool prpl_llvm_above(double);
extern int64_t prpl_llvm_plus(int64_t, int64_t);
int main(void) {
for (int a = 0; a <= 1; ++a) {
    for (int b = 0; b <= 1; ++b) {
        if (prpl_llvm_same(a, b) != (a == b)) return 1;
        if (prpl_llvm_different(a, b) != (a != b)) return 2;
    }
}
if (prpl_llvm_above(3e-8) || !prpl_llvm_above(3.1e-8)) return 3;
return prpl_llvm_plus(38, 4) == 42 ? 0 : 4;
}
",
    )
    .unwrap();
    let status = prpl_backend::toolchain::command("zig")
        .unwrap()
        .args(["cc", "-Wno-override-module"])
        .arg(ll)
        .arg(harness)
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap();
    assert!(status.success(), "invalid LLVM IR:\n{ir}");
    let execution = std::process::Command::new(program).status().unwrap();
    assert!(execution.success(), "typed operations failed: {execution}");
}

#[test]
fn emits_valid_llvm_ir_with_markers_and_compiles_with_zig_cc() {
    let src = concat!(
        "@hot @pure @noalias @align(64)\n",
        "fn abs_i64(x: int): int {\n",
        "    if x < 0 { return -x }\n",
        "    return x\n",
        "}\n",
    );
    let parsed = parse(src, "hot.prpl");
    let checked = prpl_check::check_program(&parsed.program, "hot.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let ir = emit_typed_llvm_ir(&pir, None);
    assert!(ir.contains("define i64 @prpl_llvm_abs_i64(i64 %arg.0) nounwind memory(none) hot"));
    assert!(ir.contains("icmp slt i64 %arg.0, 0"));
    assert!(ir.contains("@llvm.ssub.with.overflow.i64"));

    // Verify with embedded LLVM 19 (`zig cc -c`) when available.
    if let Ok(dir) = tempfile::tempdir() {
        let ll = dir.path().join("hot.ll");
        let obj = dir.path().join("hot.o");
        std::fs::write(&ll, &ir).expect("write ll");
        if let Ok(mut cmd) = prpl_backend::toolchain::command("zig") {
            let status = cmd
                .args(["cc", "-c", "-O3"])
                .arg(&ll)
                .arg("-o")
                .arg(&obj)
                .status();
            if let Ok(st) = status {
                assert!(st.success(), "zig cc rejected emitted LLVM IR:\n{ir}");
            }
        }
    }
}

#[test]
fn checked_integer_overflow_traps_in_direct_llvm_ir() {
    let src = concat!(
        "fn add_i(a: int, b: int): int { return a + b }\n",
        "fn sub_i(a: int, b: int): int { return a - b }\n",
        "fn mul_i(a: int, b: int): int { return a * b }\n",
        "fn neg_i(a: int): int { return -a }\n",
    );
    let parsed = parse(src, "ov.prpl");
    let checked = prpl_check::check_program(&parsed.program, "ov.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let ir = emit_typed_llvm_ir(&pir, None);
    assert!(ir.contains("@llvm.sadd.with.overflow.i64"));
    assert!(ir.contains("@llvm.ssub.with.overflow.i64"));
    assert!(ir.contains("@llvm.smul.with.overflow.i64"));
    assert!(ir.contains("declare void @llvm.trap()"));

    let dir = tempfile::tempdir().unwrap();
    let ll = dir.path().join("ov.ll");
    let harness = dir.path().join("ov_driver.c");
    let bin = dir
        .path()
        .join("ov_driver")
        .with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::write(&ll, &ir).unwrap();
    std::fs::write(
        &harness,
        r"
#include <stdint.h>
#include <limits.h>
#include <stdlib.h>
extern int64_t prpl_llvm_add_i(int64_t, int64_t);
extern int64_t prpl_llvm_sub_i(int64_t, int64_t);
extern int64_t prpl_llvm_mul_i(int64_t, int64_t);
extern int64_t prpl_llvm_neg_i(int64_t);
int main(int argc, char **argv) {
int mode = argc > 1 ? atoi(argv[1]) : 0;
if (mode == 0) {
    if (prpl_llvm_add_i(INT64_MAX - 1, 1) != INT64_MAX) return 1;
    if (prpl_llvm_sub_i(INT64_MIN + 1, 1) != INT64_MIN) return 2;
    if (prpl_llvm_mul_i(6, 7) != 42) return 3;
    if (prpl_llvm_neg_i(42) != -42) return 4;
    return 0;
}
if (mode == 1) return (int)prpl_llvm_add_i(INT64_MAX, 1);
if (mode == 2) return (int)prpl_llvm_sub_i(INT64_MIN, 1);
if (mode == 3) return (int)prpl_llvm_mul_i(INT64_MAX, 2);
if (mode == 4) return (int)prpl_llvm_neg_i(INT64_MIN);
return 99;
}
",
    )
    .unwrap();
    let status = prpl_backend::toolchain::command("zig")
        .unwrap()
        .args(["cc", "-Wno-override-module"])
        .arg(&ll)
        .arg(&harness)
        .arg("-o")
        .arg(&bin)
        .status()
        .unwrap();
    assert!(status.success(), "zig cc failed to compile:\n{ir}");

    assert!(
        std::process::Command::new(&bin)
            .arg("0")
            .status()
            .unwrap()
            .success()
    );
    for trap_mode in ["1", "2", "3", "4"] {
        let st = std::process::Command::new(&bin)
            .arg(trap_mode)
            .status()
            .unwrap();
        assert!(
            !st.success(),
            "expected overflow trap for mode {trap_mode}, got {st}"
        );
    }
}

fn compile_pir(src: &str) -> PirModule {
    let parsed = parse(src, "test.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = prpl_check::check_program(&parsed.program, "test.prpl");
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    lower_program(&parsed.program, &checked)
}

#[test]
fn overflow_intrinsic_declarations_match_used_ops_and_header() {
    let id_ir = emit_typed_llvm_ir(
        &compile_pir("fn id(x: int): int { return x }\n"),
        Some("x86_64-linux-gnu"),
    );
    assert!(id_ir.starts_with("; Generated by PRPL direct typed LLVM IR backend (Stage 4)\n"));
    assert!(id_ir.contains("target triple = \"x86_64-linux-gnu\"\n\n"));
    assert!(!id_ir.contains("@llvm.sadd.with.overflow.i64"));
    assert!(!id_ir.contains("@llvm.ssub.with.overflow.i64"));
    assert!(!id_ir.contains("@llvm.smul.with.overflow.i64"));
    assert!(!id_ir.contains("declare void @llvm.trap()"));

    let cases = [
        (
            "fn f(a: int, b: int): int { return a + b }\n",
            "sadd",
            ["ssub", "smul"],
        ),
        (
            "fn f(a: int, b: int): int { return a - b }\n",
            "ssub",
            ["sadd", "smul"],
        ),
        (
            "fn f(a: int, b: int): int { return a * b }\n",
            "smul",
            ["sadd", "ssub"],
        ),
    ];
    for (src, present, absent) in cases {
        let ir = emit_typed_llvm_ir(&compile_pir(src), None);
        assert!(ir.contains(&format!(
            "declare {{ i64, i1 }} @llvm.{present}.with.overflow.i64(i64, i64)\n"
        )));
        assert!(ir.contains("declare void @llvm.trap()\n\n"));
        for other in absent {
            assert!(!ir.contains(&format!("@llvm.{other}.with.overflow.i64")));
        }
    }
}

#[test]
fn pointer_param_attributes_handle_readonly_and_alignment() {
    let mut m = compile_pir("fn f(xs: int[]): int { return 0 }\n");
    let f = &mut m.functions[0];
    f.markers.is_noalias = false;
    f.markers.align_bytes = None;
    f.markers.readonly_params = vec![false];
    assert_eq!(emit_params(f).as_deref(), Some("ptr %arg.0"));

    f.markers.readonly_params = vec![true];
    assert_eq!(
        emit_params(f).as_deref(),
        Some("ptr readonly align 32 %arg.0")
    );

    f.markers.is_noalias = true;
    f.markers.align_bytes = Some(64);
    assert_eq!(
        emit_params(f).as_deref(),
        Some("ptr noalias readonly align 64 %arg.0")
    );
}

#[test]
fn pco_cert_predicates_and_comments_require_all_conditions() {
    let mut ledger = PcoLedger::default();
    let base = prpl_opt::OptCertificate {
        function: "target".into(),
        kind: OptKind::RegionRewind,
        site: "s0".into(),
        selected: true,
        evidence: OptEvidence::Proved,
        reason: String::new(),
    };
    let mut bad_fn = base.clone();
    bad_fn.function = "other".into();
    let mut bad_kind = base.clone();
    bad_kind.kind = OptKind::BoundsCheckElision;
    let mut not_selected = base.clone();
    not_selected.selected = false;
    let mut unproved = base.clone();
    unproved.evidence = OptEvidence::Unknown;

    ledger.certificates.extend([bad_fn, not_selected, unproved]);
    assert!(!has_proved_cert(&ledger, "target", OptKind::RegionRewind));
    assert!(!has_proved_cert(
        &ledger,
        "target",
        OptKind::BoundsCheckElision
    ));

    let mut out = String::new();
    emit_pco_fn_comment(&mut out, Some(&ledger), "target", 0);
    assert!(out.is_empty());

    emit_pco_fn_comment(&mut out, Some(&ledger), "target", 2);
    assert!(out.contains("region_rewind=false bounds_elision=false storage_reuse=2"));

    out.clear();
    ledger.certificates.push(bad_kind);
    assert!(!has_proved_cert(&ledger, "target", OptKind::RegionRewind));
    assert!(has_proved_cert(
        &ledger,
        "target",
        OptKind::BoundsCheckElision
    ));
    emit_pco_fn_comment(&mut out, Some(&ledger), "target", 0);
    assert!(out.contains("region_rewind=false bounds_elision=true storage_reuse=0"));

    out.clear();
    ledger.certificates.clear();
    ledger.certificates.push(base);
    assert!(has_proved_cert(&ledger, "target", OptKind::RegionRewind));
    emit_pco_fn_comment(&mut out, Some(&ledger), "target", 0);
    assert!(out.contains("region_rewind=true bounds_elision=false storage_reuse=0"));
}

#[test]
fn let_and_assign_error_paths_are_rejected() {
    let m = compile_pir("fn f(x: int): int { return x }\n");
    let mut emitter = LlvmFnEmitter::new(&m.functions[0], None, BTreeSet::new());
    let mut out = String::new();
    assert!(
        emitter
            .emit_let(&mut out, "x", &PirExpr::Int(1), &Ty::Int)
            .is_some()
    );
    assert!(!emitter.env.contains_key("x"));
    assert!(
        emitter
            .emit_let(&mut out, "fval", &PirExpr::Float(1.0), &Ty::Float)
            .is_some()
    );

    let bad_assigns = [
        ("missing", AssignOp::Set, PirExpr::Int(1)),
        ("x", AssignOp::Set, PirExpr::Var("missing".into(), Ty::Int)),
        ("x", AssignOp::Set, PirExpr::Float(1.0)),
        ("fval", AssignOp::Add, PirExpr::Float(1.0)),
        ("x", AssignOp::Sub, PirExpr::Int(1)),
    ];
    for (name, op, expr) in bad_assigns {
        assert_eq!(emitter.emit_assign(&mut out, name, op, &expr), None);
    }
    assert!(
        emitter
            .emit_assign(&mut out, "x", AssignOp::Set, &PirExpr::Int(2))
            .is_some()
    );
    assert!(
        emitter
            .emit_assign(&mut out, "x", AssignOp::Add, &PirExpr::Int(3))
            .is_some()
    );
    assert!(out.contains("@llvm.sadd.with.overflow.i64"));
}

#[test]
fn if_branch_slots_do_not_leak_and_binary_checks_result_type() {
    let m = compile_pir("fn f(x: int): int { return x }\n");
    let mut emitter = LlvmFnEmitter::new(&m.functions[0], None, BTreeSet::new());
    let leak_if = PirStmt::If {
        cond: PirExpr::Bool(true),
        then_body: vec![PirStmt::Let {
            name: "branch_only".into(),
            value: PirExpr::Int(1),
            ty: Ty::Int,
            input: None,
            array: None,
        }],
        else_body: vec![PirStmt::Return(Some(PirExpr::Var(
            "branch_only".into(),
            Ty::Int,
        )))],
    };
    assert_eq!(emitter.emit_stmts(&mut String::new(), &[leak_if]), None);
    for bad_ty in [Ty::Int, Ty::Text] {
        assert_eq!(
            emitter.emit_binary(
                &mut String::new(),
                BinOp::Lt,
                &PirExpr::Int(1),
                &PirExpr::Int(2),
                &bad_ty
            ),
            None
        );
    }
    assert_eq!(
        emitter.emit_expr(&mut String::new(), &PirExpr::Bool(true)),
        Some(("true".into(), "i1"))
    );
}

#[test]
fn for_range_enforces_rewind_gating_and_rejects_invalid_loops() {
    let m = compile_pir(
        "fn sum_arr(xs: int[], n: int): int {\n  let mut acc = 0\n  for i in 0..n {\n    acc += i\n  }\n  return acc\n}\n",
    );
    let (ir, _ledger) = emit_typed_llvm_ir_with_pco(&m, None);
    assert!(
        ir.contains("!llvm.loop !0 ; pco.region_rewind=proved"),
        "{ir}"
    );

    let mut no_ctx_ir = String::new();
    assert!(emit_llvm_fn(&mut no_ctx_ir, &m.functions[0]).is_some());
    assert!(!no_ctx_ir.contains("!llvm.loop !0"), "{no_ctx_ir}");

    let mut em = LlvmFnEmitter::new(&m.functions[0], Some(&m), BTreeSet::new());
    assert_eq!(
        em.emit_stmts(
            &mut String::new(),
            &[PirStmt::ForRange {
                var: "i".into(),
                start: PirExpr::Int(0),
                end: PirExpr::Int(5),
                inclusive: true,
                body: vec![],
            }]
        ),
        None
    );
    for (start, end, body) in [
        (PirExpr::Bool(false), PirExpr::Int(5), vec![]),
        (PirExpr::Int(0), PirExpr::Bool(true), vec![]),
        (
            PirExpr::Int(0),
            PirExpr::Var("missing".into(), Ty::Int),
            vec![],
        ),
        (
            PirExpr::Int(0),
            PirExpr::Int(5),
            vec![PirStmt::Return(Some(PirExpr::Int(1)))],
        ),
        (
            PirExpr::Int(0),
            PirExpr::Int(5),
            vec![PirStmt::Expr(PirExpr::Int(1))],
        ),
    ] {
        assert_eq!(
            em.emit_for_range(&mut String::new(), "k", &start, &end, false, &body),
            None
        );
    }
}

#[test]
fn for_range_restores_outer_slots_and_bounds() {
    let m = compile_pir("fn sum_arr(xs: int[], n: int): int { return n }\n");
    let mut em = LlvmFnEmitter::new(&m.functions[0], Some(&m), BTreeSet::new());
    let mut out = String::new();
    assert!(
        em.emit_for_range(
            &mut out,
            "fresh_iv",
            &PirExpr::Int(0),
            &PirExpr::Int(2),
            false,
            &[]
        )
        .is_some()
    );
    assert!(!em.slots.contains_key("fresh_iv"));

    assert!(
        em.emit_let(&mut out, "outer_i", &PirExpr::Int(42), &Ty::Int)
            .is_some()
    );
    let outer_slot = em.slots.get("outer_i").cloned().unwrap();
    em.proved_bounds.insert("outer_i".into(), "xs".into());
    assert!(
        em.emit_for_range(
            &mut out,
            "outer_i",
            &PirExpr::Int(0),
            &PirExpr::Int(2),
            false,
            &[]
        )
        .is_some()
    );
    assert_eq!(em.slots.get("outer_i"), Some(&outer_slot));
    assert_eq!(
        em.proved_bounds.get("outer_i").map(String::as_str),
        Some("xs")
    );
}

#[test]
fn proved_index_emits_gep_and_rejects_unproved_or_mismatched_types() {
    let m = compile_pir("fn sum_arr(xs: int[], n: int): int { return n }\n");
    let mut em = LlvmFnEmitter::new(&m.functions[0], Some(&m), BTreeSet::new());
    let mut out = String::new();
    assert!(
        em.emit_let(&mut out, "outer_i", &PirExpr::Int(42), &Ty::Int)
            .is_some()
    );
    em.proved_bounds.insert("outer_i".into(), "xs".into());

    let xs = PirExpr::Var("xs".into(), Ty::List(Box::new(Ty::Int)));
    let idx = PirExpr::Var("outer_i".into(), Ty::Int);
    let mut gep_out = String::new();
    let (val_reg, val_ty) = em
        .emit_proved_index(&mut gep_out, &xs, &idx, &Ty::Int)
        .unwrap();
    assert_eq!(val_ty, "i64");
    assert!(val_reg.starts_with("%t"));
    assert!(
        gep_out.contains("getelementptr inbounds i64, ptr %arg.0, i64"),
        "{gep_out}"
    );
    assert!(gep_out.contains("; pco.bounds_elision=proved"), "{gep_out}");
    assert!(gep_out.contains("= load i64, ptr "), "{gep_out}");

    assert_eq!(
        em.emit_proved_index(&mut out, &xs, &PirExpr::Int(0), &Ty::Int),
        None
    );
    assert_eq!(em.emit_proved_index(&mut out, &xs, &idx, &Ty::Text), None);
    em.proved_bounds.insert("outer_i".into(), "other".into());
    assert_eq!(em.emit_proved_index(&mut out, &xs, &idx, &Ty::Int), None);
    em.env.insert("not_ptr".into(), ("%np".into(), "i64"));
    em.proved_bounds.insert("outer_i".into(), "not_ptr".into());
    assert_eq!(
        em.emit_proved_index(
            &mut out,
            &PirExpr::Var("not_ptr".into(), Ty::Int),
            &idx,
            &Ty::Int
        ),
        None
    );
    em.proved_bounds.insert("bad_idx".into(), "xs".into());
    em.env.insert("bad_idx".into(), ("%bi".into(), "double"));
    assert_eq!(
        em.emit_proved_index(
            &mut out,
            &xs,
            &PirExpr::Var("bad_idx".into(), Ty::Float),
            &Ty::Int
        ),
        None
    );
}
