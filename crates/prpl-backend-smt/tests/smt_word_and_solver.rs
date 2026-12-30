#![forbid(unsafe_code)]
//! Targeted tests for wide words, SMT-LIB formatting, statement lowering, and bound validation.

use prpl_backend_smt::{
    ProofStatus, SmtObligation, ValidationResult, expr_to_smt2, prove_obligation_with_z3,
    prove_pir_module, validate_fn_refinement,
};
use prpl_check::{Ty, check_program};
use prpl_pir::{PirExpr, PirModule, PirProve, PirStmt, PirWord, lower_program};
use prpl_syntax::ast::{BinOp, Expr};
use prpl_syntax::bitwise::{IntFormat, Width};
use prpl_syntax::parse;

fn u64_format() -> IntFormat {
    IntFormat {
        width: Width::Double,
        signed: false,
    }
}

fn empty_module() -> PirModule {
    let parsed = parse("", "empty.prpl");
    let checked = check_program(&parsed.program, "empty.prpl");
    lower_program(&parsed.program, &checked)
}

fn single_proof_module(name: &str, body: Vec<PirStmt>) -> PirModule {
    let mut module = empty_module();
    module.proves.push(PirProve {
        name: name.to_owned(),
        bound: None,
        body,
        line: 1,
    });
    module
}

fn assert_stmt(cond: PirExpr) -> PirStmt {
    PirStmt::Assert {
        cond,
        message: PirExpr::Null,
        line: 1,
    }
}

#[test]
fn expr_to_smt2_formats_wide_int_all_512_bits() {
    let expr = Expr::WideInt {
        limbs: [1, 2, 3, 4, 5, 6, 7, 8],
        unit: None,
        line: 1,
    };
    let rendered = expr_to_smt2(&expr);
    assert_eq!(
        rendered,
        "#x00000000000000080000000000000007000000000000000600000000000000050000000000000004000000000000000300000000000000020000000000000001"
    );
}

#[test]
fn u64_wide_word_accepts_only_zero_upper_limbs_and_non_negative() {
    let ok_word = PirExpr::Word {
        format: u64_format(),
        operation: PirWord::Wide([42, 0, 0, 0, 0, 0, 0, 0], false),
        line: 1,
    };
    let ok_mod = single_proof_module(
        "wide fits u64",
        vec![assert_stmt(PirExpr::Binary {
            op: BinOp::Eq,
            left: Box::new(ok_word),
            right: Box::new(PirExpr::Word {
                format: u64_format(),
                operation: PirWord::Magnitude(42),
                line: 1,
            }),
            ty: Ty::Bool,
            line: 1,
        })],
    );
    let ok_out = prove_pir_module(&ok_mod);
    assert_eq!(ok_out[0].status, ProofStatus::Proved);

    for (label, limbs, negative) in [
        ("high limb 1", [42, 1, 0, 0, 0, 0, 0, 0], false),
        ("high limb 2", [42, 0, 1, 0, 0, 0, 0, 0], false),
        ("all high nonzero", [42, 1, 1, 1, 1, 1, 1, 1], false),
        ("negative wide", [42, 0, 0, 0, 0, 0, 0, 0], true),
    ] {
        let bad_word = PirExpr::Word {
            format: u64_format(),
            operation: PirWord::Wide(limbs, negative),
            line: 1,
        };
        let bad_mod = single_proof_module(
            label,
            vec![assert_stmt(PirExpr::Binary {
                op: BinOp::Eq,
                left: Box::new(bad_word),
                right: Box::new(PirExpr::Word {
                    format: u64_format(),
                    operation: PirWord::Magnitude(42),
                    line: 1,
                }),
                ty: Ty::Bool,
                line: 1,
            })],
        );
        let out = prove_pir_module(&bad_mod);
        assert_eq!(out[0].status, ProofStatus::Unknown, "case {label}");
    }
}

#[test]
fn skip_and_stop_remain_proved_while_other_statements_are_unsupported() {
    let ok_mod = single_proof_module(
        "skip and stop",
        vec![
            PirStmt::Skip,
            PirStmt::Stop,
            assert_stmt(PirExpr::Bool(true)),
        ],
    );
    assert_eq!(prove_pir_module(&ok_mod)[0].status, ProofStatus::Proved);

    let bad_mod = single_proof_module(
        "unsupported yield",
        vec![
            PirStmt::Yield(PirExpr::Int(1)),
            assert_stmt(PirExpr::Bool(true)),
        ],
    );
    assert_eq!(prove_pir_module(&bad_mod)[0].status, ProofStatus::Unknown);
}

#[test]
fn div_with_wrong_arity_is_rejected_without_panicking_in_validate() {
    let parsed = parse("fn f(x: int): int { return x }", "f.prpl");
    let checked = check_program(&parsed.program, "f.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let mut bad = pir.functions[0].clone();
    bad.body = vec![PirStmt::Return(Some(PirExpr::Call {
        callee: "div".to_owned(),
        args: vec![PirExpr::Int(10)],
        ret_ty: Ty::Int,
        line: 1,
    }))];
    let res = validate_fn_refinement(&bad, &pir.functions[0]);
    assert!(matches!(res, ValidationResult::Unsupported(_)));
}

fn raw_obligation(name: &str, smt_body: &str, uses_float: bool) -> SmtObligation {
    SmtObligation {
        line: 1,
        assumptions_check_smt2: None,
        bound_check_smt2: None,
        reachability_smt2: None,
        unsupported: None,
        name: name.to_owned(),
        obligation_count: 1,
        unroll_bound: 8,
        smt2: smt_body.to_owned(),
        overflow_check_smt2: None,
        zero_check_smt2: None,
        assertion_check_smt2: smt_body.to_owned(),
        vars: Vec::new(),
        uses_float,
        has_checked_signed_arith: false,
    }
}

#[test]
fn solver_handles_float_equality_without_fp_ops_and_array_proofs() {
    let float_only = raw_obligation(
        "float_only",
        "(declare-const x Float64)\n(assert (not (= x x)))\n",
        true,
    );
    let fp_out = prove_obligation_with_z3(&float_only);
    assert_eq!(fp_out.status, ProofStatus::Proved);

    let array_only = raw_obligation(
        "array_only",
        "(declare-const a (Array (_ BitVec 64) (_ BitVec 64)))\n(assert (not (= a a)))\n",
        false,
    );
    let arr_out = prove_obligation_with_z3(&array_only);
    assert_eq!(arr_out.status, ProofStatus::Proved);
}
