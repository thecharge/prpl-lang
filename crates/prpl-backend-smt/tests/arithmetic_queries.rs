//! Check independent SMT exports against the diagnostic path through real Z3.
use prpl_backend_smt::{lower_program_proofs, prove_obligation_with_z3};
use z3::{SatResult, Solver};

#[test]
fn arithmetic_faults_are_in_the_standalone_query() {
    for (expression, fault) in [
        ("1 / n", Some("division by zero (F004)")),
        ("1 % n", Some("division by zero (F004)")),
        (
            "-9223372036854775808 / -1",
            Some("whole-number overflow (F002)"),
        ),
        (
            "-9223372036854775808 % -1",
            Some("whole-number overflow (F002)"),
        ),
        (
            "9223372036854775807 + 1",
            Some("whole-number overflow (F002)"),
        ),
        ("1 / (n + 1)", None),
        ("n == 0 || 1 / n == 1", None),
        ("n != 0 && 1 % n == 0", None),
    ] {
        let source = format!(
            r#"prove "check" {{
    let n: int(0, 0) = any()
    let x = {expression}
    assert(x == x)
}}"#
        );
        let parsed = prpl_syntax::parse(&source, "arith.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let mut program = parsed.program;
        let prpl_syntax::ast::Item::ProveDecl(proof) = &mut program.items[0] else {
            panic!("expected a proof")
        };
        proof.name = "label\n(check-sat)".to_owned();
        let proofs = lower_program_proofs(&program);
        let [proof] = proofs.as_slice() else {
            panic!("expected one query")
        };
        let outcome = prove_obligation_with_z3(proof);
        #[cfg(feature = "external-cvc5")]
        {
            let other = prpl_backend_smt::prove_obligation_with_cvc5(proof).unwrap();
            assert_eq!(other.proved, outcome.proved, "{expression}: {other:?}");
            if let Some(reason) = fault {
                assert!(other.counterexample.unwrap().contains(reason));
            }
        }
        assert_eq!(outcome.proved, fault.is_none(), "{expression}: {outcome:?}");
        if let Some(reason) = fault {
            assert!(
                outcome.counterexample.unwrap().contains(reason),
                "{expression}"
            );
        }
        assert_eq!(
            proof
                .smt2
                .lines()
                .filter(|line| *line == "(check-sat)")
                .count(),
            1
        );
        let solver = Solver::new();
        solver.load_smtlib2(proof.smt2.as_str()).unwrap();
        assert_eq!(
            solver.check(),
            if fault.is_some() {
                SatResult::Sat
            } else {
                SatResult::Unsat
            },
            "{expression}"
        );
    }
}

#[test]
fn literal_exponents_only_emit_the_required_products() {
    use prpl_syntax::ast::{Item, Stmt};
    for (exponent, squares, products, symbolic) in [("4", 3, 1, false), ("x", 64, 64, true)] {
        let source = format!("let answer = 3 ^ {exponent}");
        let parsed = prpl_syntax::parse(&source, "power.prpl");
        assert!(parsed.diags.is_empty());
        let Item::Stmt(Stmt::Let { value, .. }) = &parsed.program.items[0] else {
            panic!("expected a power expression");
        };
        let term = prpl_backend_smt::expr_to_smt2(value);
        assert_eq!(term.matches("(bvmul @base @base)").count(), squares);
        assert_eq!(term.matches("(bvmul @acc @base)").count(), products);
        assert_eq!(term.contains("extract"), symbolic);
    }
}
