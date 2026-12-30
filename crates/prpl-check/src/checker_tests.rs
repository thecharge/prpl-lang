//! Exercise the first checker pass before soundness diagnostics are combined.
use crate::{Ty, checker::Checker};
use prpl_syntax::parse;

fn checked(source: &str) -> crate::CheckResult {
    let parsed = parse(source, "checker.prpl");
    assert!(parsed.diags.is_empty(), "{source}: {:?}", parsed.diags);
    crate::check_program(&parsed.program, "checker.prpl")
}

#[test]
fn nested_program_runs_require_an_explicit_test_tier() {
    for (tier, count) in [("", 1), ("@integration\n", 0), ("@e2e\n", 0)] {
        let source = format!(
            r"use `std/testing`
{tier}test `tier` {{
    let jobs = [testing.run(`main.prpl`)]
    print(jobs)
}}"
        );
        let result = checked(&source);
        assert_eq!(result.diags.len(), count, "{:?}", result.diags);
        assert!(result.diags.iter().all(|d| d.code == "E043" && d.line == 3));
    }
}

#[test]
fn record_patterns_bind_fields_and_skip_discarded_rest() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/checker_tests_record_patterns_bind_fields_and_skip_discarded_r.prpl"
    ));
    let parsed = parse(source, "bindings.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut checker = Checker::new("bindings.prpl");
    checker.collect_decls(&parsed.program);
    checker.check_items(&parsed.program);
    assert_eq!(checker.lookup("number").unwrap().ty, Ty::Int);
    assert_eq!(checker.lookup("name").unwrap().ty, Ty::Text);
    assert!(checker.lookup("rest").is_some());
    assert!(checker.lookup("_").is_none());
}

#[test]
fn builtin_calls_check_each_argument_once() {
    for source in ["fill(2, 1 / 2)", "2 |> fill(1 / 2)"] {
        let result = checked(source);
        assert_eq!(result.diags.len(), 1);
        assert_eq!(result.diags[0].code, "E009");
    }
}

#[test]
fn builtin_results_propagate_into_bindings() {
    for (call, expected) in [
        ("print(1)", Ty::Void),
        ("assert(true)", Ty::Void),
        ("read(`a`)", Ty::Data),
        ("read_lines(`a`)", Ty::List(Box::new(Ty::Text))),
        ("read_chunks(`a`, 2)", Ty::List(Box::new(Ty::Text))),
        ("len([1])", Ty::Int),
        ("byte_len(`a`)", Ty::Int),
        ("div(1, 2)", Ty::Int),
        ("int(1.0)", Ty::Int),
        ("now_ms()", Ty::Int),
        ("now_ns()", Ty::Int),
        ("fill(2, true)", Ty::List(Box::new(Ty::Bool))),
        ("float(3)", Ty::Float),
        ("text(4)", Ty::Text),
        ("is_ok(1)", Ty::Bool),
        ("is_err(1)", Ty::Bool),
        ("unknown()", Ty::Unknown),
    ] {
        let parsed = parse(&format!("let answer = {call}"), "result.prpl");
        assert!(parsed.diags.is_empty(), "{call}");
        let mut checker = Checker::new("result.prpl");
        checker.check_items(&parsed.program);
        assert_eq!(checker.lookup("answer").unwrap().ty, expected, "{call}");
    }
}

#[test]
fn loop_control_and_yield_require_the_matching_scope() {
    for (source, code) in [
        ("skip", "E031"),
        ("stop", "E031"),
        ("yield 1", "E032"),
        ("for x in [1] { yield x }", "E032"),
        ("let mut n = 0\nlet f = x => { n = x }", "E003"),
        ("let mut a = []\nfor x in [1] { a = [x] }", "W003"),
    ] {
        let result = checked(source);
        assert_eq!(result.diags.len(), 1, "{source} {:?}", result.diags);
        assert_eq!(result.diags[0].code, code);
    }
    for source in [
        "fn gen(): yield int { yield 1 }",
        "let xs = for x in [1] { yield x }",
        "for x in [1] { skip }",
        "for x in [1] { stop }",
        "let mut a = []\na = [1]",
        "for x in [1] { let mut a = []\na = [x] }",
    ] {
        let result = checked(source);
        assert!(result.diags.is_empty(), "{source} {:?}", result.diags);
    }
}

#[test]
fn callbacks_do_not_inherit_return_or_generator_context() {
    let valid = "fn size(): int { let xs = filter([1], x => { return x > 0 })\nreturn 1 }";
    assert!(checked(valid).diags.is_empty());
    let wrong = checked("fn size(): int { let f = x => { return true }\nreturn false }");
    assert_eq!(wrong.diags.len(), 1);
    assert_eq!(wrong.diags[0].line, 2);
    let nested = checked("fn gen(): yield int { let f = x => { yield x }\nyield 1 }");
    assert_eq!(nested.diags.len(), 1);
    assert_eq!(nested.diags[0].code, "E032");
    assert_eq!(nested.diags[0].line, 1);
}

#[test]
fn decimal_types_and_ternary_results_are_retained_by_the_first_pass() {
    let source = "let x = decimal(5)\nlet y = 2 + x\nlet z = x + 2\nlet picked = true ? 3 : 1\nlet mixed = false ? 1 : `two`";
    let parsed = parse(source, "types.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut checker = Checker::new("types.prpl");
    checker.collect_decls(&parsed.program);
    checker.check_items(&parsed.program);
    assert!(
        checker.result.diags.is_empty(),
        "{:?}",
        checker.result.diags
    );
    for name in ["x", "y", "z"] {
        assert_eq!(checker.lookup(name).unwrap().ty, Ty::Decimal);
    }
    for name in ["decimal", "Decimal"] {
        let ty = prpl_syntax::ast::TypeExpr::Named {
            path: vec![name.into()],
            args: vec![],
        };
        assert_eq!(checker.resolve_type(&ty), Ty::Decimal);
    }
    assert_eq!(checker.lookup("picked").unwrap().ty, Ty::Int);
    assert_eq!(checker.lookup("mixed").unwrap().ty, Ty::Unknown);
    let bad = checked("let x = 1 ? 2 : 3");
    assert!(bad.diags.iter().any(|d| d.code == "E005" && d.line == 1));
    let unknown = checked("let x = missing ? 2 : 3");
    assert!(!unknown.diags.iter().any(|d| d.code == "E005"));
}

#[test]
fn extern_fn_rejects_unmarshalled_list_and_array_types() {
    for bad_sig in [
        "extern fn look(row: i8[]): int",
        "extern fn hash(data: u8[], n: usize): u32",
        "extern fn make(n: int): int[]",
        "extern fn fixed(row: i8[4]): int",
        "extern fn maybe(row: i8[]?): int",
    ] {
        let res = checked(bad_sig);
        assert!(
            res.diags.iter().any(|d| d.code == "E005"),
            "expected E005 for `{bad_sig}`, got {:?}",
            res.diags
        );
    }
    for ok_sig in [
        "extern fn c_abs(x: int): int",
        "extern fn mix(a: float, b: bool, s: text): u32",
        "extern fn opt_int(x: int?): int(0, 10)",
        "extern fn ping(n: i32)",
    ] {
        let res = checked(ok_sig);
        assert!(
            !res.diags.iter().any(|d| d.code == "E005"),
            "unexpected E005 for `{ok_sig}`: {:?}",
            res.diags
        );
        assert!(
            !res.functions.is_empty(),
            "expected extern fn signature registered for `{ok_sig}`"
        );
    }
}
