//! Exact values must survive checking on either side of a dictionary boundary.
use prpl_check::check_program_with_soundness;
use prpl_syntax::parse;

#[test]
fn narrow_both_branches_and_after_a_return() {
    let source = "type Success = { kind: `ok`, count: int }\ntype Failure = { kind: `error`, problem: text }\ntype Reply = Success | Failure\nfn show(item: Reply): int {\n    if item.kind == `ok` { return item.count }\n    print(item.problem)\n    return 0\n}\nlet good: Reply = { kind: `ok`, count: 8 }\nprint(show(good))";
    for comparison in [
        "item.kind == `ok`",
        "`ok` == item[`kind`]",
        "item.kind != `error`",
    ] {
        let valid = source.replace("item.kind == `ok`", comparison);
        assert!(errors(&valid).is_empty(), "{valid}: {:?}", errors(&valid));
        for invalid in [
            valid.replace("return item.count", "return item.problem"),
            valid.replace("print(item.problem)", "print(item.count)"),
            valid.replace("kind: `ok`, count: 8", "kind: `maybe`, count: 8"),
        ] {
            assert!(!errors(&invalid).is_empty(), "{invalid}");
        }
    }
}

fn errors(source: &str) -> Vec<prpl_diag::Diagnostic> {
    let output = parse(source, "record.prpl");
    assert!(output.diags.is_empty(), "{:?}", output.diags);
    check_program_with_soundness(&output.program, "record.prpl").diags
}

#[test]
fn literal_bindings_parameters_and_returns() {
    for (good, bad) in [
        ("`value`", "`other`"),
        ("true", "false"),
        ("false", "true"),
        ("-1", "0"),
        ("0", "1"),
        ("9007199254740993", "9007199254740992"),
    ] {
        for expression in [
            "let accepted: Tag = INPUT",
            "fn get(): Tag { return INPUT }",
            "fn take(v: Tag) { print(v) }\ntake(INPUT)",
            "type Row = { tag: Tag }\nlet row: Row = { tag: INPUT }",
        ] {
            let code = format!("type Tag = {good}\n{expression}");
            let rejected = code.replace("INPUT", bad);
            assert!(
                errors(&rejected).iter().any(|d| d.code == "E005"),
                "{rejected}: {:?}",
                errors(&rejected)
            );
            let fixed = code.replace("INPUT", good);
            assert!(errors(&fixed).is_empty(), "{fixed}: {:?}", errors(&fixed));
        }
    }
}

#[test]
fn constraints_have_two_exact_ranges_in_both_orders() {
    for pair in [
        "[k: text]: int,\n    `key_name`: `value`",
        "`key_name`: `value`,\n    [k: text]: int",
    ] {
        let code = format!("type Row = {{ {pair} }}");
        let diags = errors(&code);
        assert_eq!(diags.len(), 2);
        let mut spans = diags
            .iter()
            .map(|d| {
                assert_eq!(d.code, "E005");
                let span = d.span.unwrap();
                &code[span.start..span.end]
            })
            .collect::<Vec<_>>();
        spans.sort_unstable();
        assert_eq!(spans, ["[k: text]", "`key_name`"]);
        assert!(errors(&code.replace(": int", ": int | `value`")).is_empty());
    }
}

#[test]
fn narrow_known_keys_and_require_recovery_for_absence() {
    let base = "type R = { [k: text]: int | `value`, key_name: `value`, retries?: int }\nlet mut r: R = { key_name: `value` }\n";
    for stmt in [
        "r[`key_name`] = 8",
        "r.key_name = 8",
        "r[`retries`] = `value`",
        "let x: int = r[`retries`]",
        "let x: int = r[`key_name`]",
        "let x: int = r[42]",
        "let x: int = r[`missing`]",
        "r[`unknown`] = true",
    ] {
        assert!(!errors(&format!("{base}{stmt}")).is_empty(), "{stmt}");
    }
    for stmt in [
        "r[`key_name`] = `value`",
        "r[`retries`] = 8",
        "let x: int? = r[`retries`]",
        "let x: `value` = r[`key_name`]",
        "let x: `value` = r.key_name",
        "let x: (int | `value`)? = r[`missing`]",
    ] {
        assert!(
            errors(&format!("{base}{stmt}")).is_empty(),
            "{stmt}: {:?}",
            errors(&format!("{base}{stmt}"))
        );
    }
}
