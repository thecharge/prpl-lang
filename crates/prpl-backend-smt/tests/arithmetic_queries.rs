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
            r"prove `check` {{
    let n: int(0, 0) = any()
    let x = {expression}
    assert(x == x)
}}"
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

fn check_status(program: &str, expected: prpl_backend_smt::ProofStatus) {
    let parsed = prpl_syntax::parse(program, "verdict.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let obligations = lower_program_proofs(&parsed.program);
    assert_eq!(obligations.len(), 1);
    let result = prove_obligation_with_z3(&obligations[0]);
    assert_eq!(
        result.status, expected,
        "{program}: {:?}",
        result.counterexample
    );
    assert_eq!(
        result.proved,
        expected == prpl_backend_smt::ProofStatus::Proved
    );
    #[cfg(feature = "external-cvc5")]
    {
        let other = prpl_backend_smt::prove_obligation_with_cvc5(&obligations[0]).unwrap();
        assert_eq!(
            other.status, expected,
            "{program}: {:?}",
            other.counterexample
        );
    }
}

#[test]
fn the_loop_bound_is_a_reachability_query() {
    use prpl_backend_smt::ProofStatus::{Bounded, Counterexample, Proved};
    for (loop_body, status) in [
        ("for i in 0..0 { x += 1 }\nassert(x == 0)", Proved),
        ("for i in 0..2 { x += 1 }\nassert(x == 2)", Proved),
        ("for i in 0..3 { x += 1 }\nassert(x == 3)", Bounded),
        ("for x < 2 { x += 1 }\nassert(x == 2)", Proved),
        ("for x < 3 { x += 1 }\nassert(x == 3)", Bounded),
        (
            "for i in 0..2 { for j in 0..3 { x += 1 } }\nassert(x == 6)",
            Bounded,
        ),
        (
            "for i in 0..2 { for j in 0..2 { x += 1 } }\nassert(x == 4)",
            Proved,
        ),
        (
            "for i in 0..9 { assert(i == 0) }\nassert(false)",
            Counterexample,
        ),
        ("assert(false)\nfor i in 0..3 { x += 1 }", Counterexample),
        (
            "for i in 0..4 { x += 1 }\nassume(x == 4)\nassert(true)",
            Bounded,
        ),
        (
            "if false { for i in 0..9 { x += 1 } }\nassert(x == 0)",
            Proved,
        ),
        (
            "for i in 0..4 { x += 1 }\nassert(x + 9223372036854775807 > 0)",
            Bounded,
        ),
    ] {
        check_status(
            &format!("@bound(2)\nprove `prefix` {{\nlet mut x = 0\n{loop_body}\n}}"),
            status,
        );
    }
}

#[test]
fn symbolic_input_width_survives_aliases_and_nested_fields() {
    use prpl_backend_smt::ProofStatus::{Counterexample, Proved, Unreachable};
    let source = r"type Byte = u8
type Row = { count: int(2, 4), deltas: i16[2], code: Byte }
prove `row` {
    let r: Row = any()
    let x: u32 = any()
    let r__count: int = any()
    assume(r__count == 6)
    assert(r.count >= 2 && r.count <= 4 && r.code <= 255)
    assert(r.deltas[0] >= -32768 && r.deltas[1] <= 32767)
    assert(x <= 4294967295 && x >= 0)
}";
    check_status(source, Proved);
    check_status(&source.replace("<= 255", "< 255"), Counterexample);
    check_status(&source.replace(">= -32768", "> -32768"), Counterexample);
    check_status(
        &source.replace("r__count == 6", "r.count == 6"),
        Unreachable,
    );
    let parsed = prpl_syntax::parse(source, "widths.prpl");
    let obligations = lower_program_proofs(&parsed.program);
    for width in [8, 16, 32] {
        assert!(obligations[0].smt2.contains(&format!("(_ BitVec {width})")));
    }
}

#[test]
fn symbolic_inputs_must_have_a_supported_domain() {
    use prpl_backend_smt::ProofStatus::Unknown;
    for ty in [
        "text",
        "int[]",
        "int?",
        "int[99999999]",
        "Label",
        "Maybe",
        "WithText",
    ] {
        let source = format!(
            r"enum Label {{ On, Off }}
type Maybe = {{ count?: int }}
type WithText = {{ name: text }}
prove `unsupported` {{
    let a: {ty} = any()
    let b: {ty} = any()
    assert(a != b)
}}"
        );
        check_status(&source, Unknown);
        check_status(&source.replace("a != b", "true"), Unknown);
    }
}

#[test]
fn symbolic_loops_respect_ranges_returns_and_path_conditions() {
    use prpl_backend_smt::ProofStatus::{Bounded, Proved};
    let src = r"fn choose(n: int): int {
    for i in 0..n { if i == 1 { return i } }
    return 0
}
@bound(2)
prove `early return` {
    let n: int(2, 100) = any()
    assert(choose(n) == 1)
}";
    check_status(src, Proved);
    check_status(
        &src.replace("i == 1", "i == 2"),
        prpl_backend_smt::ProofStatus::Counterexample,
    );
    check_status(
        &src.replace("i == 1", "i == 2").replace("2, 100", "3, 100"),
        Bounded,
    );
    let edge = r"prove `near end` {
    let n: int(9223372036854775806, 9223372036854775807) = any()
    let mut x = 0
    for i in n..9223372036854775807 { x += 1 }
    assert(x <= 1)
}";
    check_status(edge, Proved);
    let nested = r"@bound(2)
prove `assumptions restrict trip counts` {
    let n: int(0, 100) = any()
    assume(n <= 2)
    let mut x = 0
    for i in 0..n { for x < n { x += 1 } }
    assert(x == n)
}";
    check_status(nested, Proved);
    check_status(&nested.replace("<= 2", "<= 3"), Bounded);
}

#[test]
fn unreachable_inputs_and_empty_assertion_sets_are_distinct() {
    use prpl_backend_smt::ProofStatus::{Counterexample, Empty, Proved, Unreachable};
    for (body, status) in [
        ("", Empty),
        ("assume(n >= 1)", Empty),
        ("if false { assert(false) }", Empty),
        ("assume(n >= 4)\nassert(false)", Unreachable),
        ("assume(n >= 2)\nassume(n < 2)\nassert(true)", Unreachable),
        ("if n > 1 { assume(n == 0) }\nassert(n <= 1)", Proved),
        (
            "if n > 1 { assume(n == 0) }\nassert(n == 1)",
            Counterexample,
        ),
        ("if n > 1 { assert(n > 0) }", Proved),
    ] {
        check_status(
            &format!("prove `input` {{\nlet n: int(0, 3) = any()\n{body}\n}}"),
            status,
        );
    }
}
