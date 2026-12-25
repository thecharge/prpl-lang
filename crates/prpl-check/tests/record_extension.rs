//! Account composition exercises both the parser and the checker.
use prpl_check::{check_program, check_soundness_passes};
use prpl_syntax::parse;
const ACCOUNT: &str = include_str!("../../../examples/account_types/main.prpl");

fn errors(source: &str) -> Vec<String> {
    let output = parse(source, "account.prpl");
    let mut diags = output.diags;
    diags.extend(check_program(&output.program, "account.prpl").diags);
    diags.extend(check_soundness_passes(&output.program, "account.prpl"));
    diags.into_iter().map(|d| d.message).collect()
}

#[test]
fn accepts_account_and_checks_parent_arguments() {
    assert_eq!(errors(ACCOUNT), Vec::<String>::new());
    assert!(!errors(&ACCOUNT.replace("display(user)", "display(home)")).is_empty());
    assert!(!errors(&ACCOUNT.replace("return entry.city", "return 42")).is_empty());
    assert!(
        !errors(&ACCOUNT.replace(
            "if entry is Address { return entry.city }",
            "return entry.city"
        ))
        .is_empty()
    );
    assert!(!errors(&ACCOUNT.replace("addresses: contacts", "addresses: 7")).is_empty());
    assert!(!errors(&ACCOUNT.replace("id: 7, name:", "name:")).is_empty());
}

#[test]
fn resolves_spreads_intersections_and_omissions() {
    let source = "type Both = Left & { ...Right, id: null }\ntype Left = { ...Base }\ntype Right = { ...Base }\ntype Base = { id: int }\nlet value: Both = { id: null }";
    assert!(errors(source).is_empty());
    assert!(!errors(&source.replace("id: null }\n", "id: text }\n")).is_empty());
    for src in [
        "type L = { ...R }\ntype R = { ...L }",
        "type L = { ...Missing }",
        "type A = { x: int }\ntype B = Omit<A, missing>",
        "type A = { x: int }\ntype B = Omit<A>",
        "type A = { ...int }",
    ] {
        assert!(!errors(src).is_empty(), "{src}");
    }
}

#[test]
fn record_composition_uses_source_order_and_keeps_base_types() {
    let base = "type A = { id: int, name: text }\ntype B = { id: bool }\n";
    for ty in ["{ ...A, ...B }", "A & B", "{ id: text, ...A, ...B }"] {
        let valid = format!("{base}type C = {ty}\nlet c: C = {{ id: true, name: `Ada` }}");
        assert!(errors(&valid).is_empty(), "{valid}");
        assert!(!errors(&valid.replace("id: true", "id: 42")).is_empty());
        assert!(
            !errors(&format!(
                "{valid}\nfn id(a: A): int {{ return a.id }}\nprint(id(c))"
            ))
            .is_empty()
        );
    }
    let valid =
        format!("{base}type C = A & {{ ...Omit<B, id>, name?: text }}\nlet c: C = {{ id: 7 }}");
    assert!(errors(&valid).is_empty());
    assert!(!errors(&valid.replace("id: 7", "id: false")).is_empty());
}

#[test]
fn unused_union_alias_cannot_change_list_inference() {
    let base = "type A = { city: text }\ntype B = { email: text }\nlet a: A = { city: `Sofia` }\nlet b: B = { email: `a@example.org` }\nlet contacts = [a, b]";
    assert!(errors(base).is_empty());
    assert!(errors(&format!("{base}\ntype Unused = A | B")).is_empty());
}

#[test]
fn checks_inline_contacts_and_rejects_unsupported_shape_tests() {
    assert!(
        errors("type Contacts = Address | Typo\ntype Address = { city: text }")
            .iter()
            .any(|error| error.contains("unresolved union member Typo"))
    );
    let inline = ACCOUNT.replace(
        "[home, mail]",
        r"[{ city: `Sofia`, verified: true }, { email: `hello@example.org`, verified: false }]",
    );
    assert_eq!(errors(&inline), Vec::<String>::new());
    let unsupported = ACCOUNT.replace("entry is Address", "entry is Account");
    assert!(
        errors(&unsupported)
            .iter()
            .any(|e| e.contains("unsupported record type test"))
    );
}

#[test]
fn omitted_fields_and_incompatible_returns_are_rejected() {
    let source = "type Person = { id: int, name: text }\ntype Summary = Omit<Person, id>\nfn name(p: Summary): text { return p.name }";
    assert!(errors(source).is_empty());
    assert!(
        errors(&source.replace("return p.name", "return p.id"))
            .iter()
            .any(|error| error.contains("has no field id"))
    );
    let invalid =
        "type A = { name: text }\ntype B = A & { name: null }\nfn person(b: B): A { return b }";
    assert!(
        errors(invalid)
            .iter()
            .any(|e| e.contains("return does not match"))
    );
    assert!(!errors(&ACCOUNT.replace("id: 9, name: null,", "id: 9,")).is_empty());
}

#[test]
fn composed_record_results_can_propagate_the_declared_error() {
    let source = "enum Fault { Missing }\ntype Base = { id: int }\ntype A = { ...Base }\nfn fetch(): A or Fault { return Fault.Missing }\nfn forward(): A or Fault { return fetch() }";
    assert!(errors(source).is_empty());
}

#[test]
fn lists_keep_all_record_alternatives_and_reject_scalar_elements() {
    let source = r"
type A = { city: text }
type B = { email: text }
type C = { phone: text }
let a: A = { city: `Sofia` }
let b: B = { email: `hello` }
let c: C = { phone: `123` }
let contacts = [a, b, c]
";
    assert!(errors(source).is_empty());
    assert!(!errors(&source.replace("[a, b, c]", "[a, 42]")).is_empty());
    assert!(!errors(&source.replace("[a, b, c]", "[a, b, c, 42]")).is_empty());
}

#[test]
fn result_propagation_checks_error_and_success_types() {
    let source = r"
enum Fault { Missing }
enum Other { Missing }
type A = { id: int }
type B = { name: text }
fn read_a(): A or Fault { return { id: 1 } }
fn forward(): A or Fault {
    let result = read_a()
    if result is Fault { return result }
    return result
}
fn passthrough(): A or Fault { return read_a() }
";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
    for (from, to) in [
        ("forward(): A or Fault", "forward(): A or Other"),
        ("passthrough(): A or Fault", "passthrough(): B or Fault"),
        ("passthrough(): A or Fault", "passthrough(): A or Other"),
    ] {
        assert!(!errors(&source.replace(from, to)).is_empty(), "{to}");
    }
}

#[test]
fn codec_signatures_check_inputs_results_and_import_scope() {
    let source = r"use `std/data`
fn encode(x: int): text or ValidationError { return data.format(x, `json`) }
fn decode(s: text): Data or ValidationError { return data.parse(s, `json`) }
";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
    for (before, after) in [
        ("data.parse(s,", "data.parse(7,"),
        ("data.format(x, `json`)", "data.format(x, 42)"),
        ("data.parse(s, `json`)", "data.parse(s)"),
    ] {
        let diags = errors(&source.replace(before, after));
        assert!(
            diags
                .iter()
                .any(|d| d.contains("invalid arguments to data.")),
            "{after}: {diags:?}"
        );
    }
    for (before, after) in [
        ("text or ValidationError", "int or ValidationError"),
        ("Data or ValidationError", "int or ValidationError"),
    ] {
        assert!(
            !errors(&source.replace(before, after)).is_empty(),
            "{after}"
        );
    }
    let local = "fn local(data: int): int { return data.parse(7) }";
    assert!(
        !errors(local)
            .iter()
            .any(|d| d.contains("invalid arguments to data.parse"))
    );
}

#[test]
fn forwarding_a_list_cast_requires_a_compatible_fallible_return() {
    let source = "fn rows(value: Data): int[] or ValidationError { return value as int[] }";
    assert!(errors(source).is_empty());
    assert!(!errors(&source.replace(": int[] or ValidationError", ": int[]")).is_empty());
    assert!(!errors(&source.replace("as int[]", "as bool[]")).is_empty());
}

#[test]
fn optional_fields_are_covariant_inside_generic_record_arguments() {
    let source = "type R = { value?: int }\ntype Box<T> = { item: T }\nfn item<T>(b: Box<T>): T { return b.item }\nfn forward(r: R): R { let b: Box<R> = { item: r }\nreturn item(b) }";
    assert!(errors(source).is_empty(), "{:?}", errors(source));
    for field in ["value: int", "value?: text"] {
        let wrong = format!(
            "type Other = {{ {field} }}\n{}",
            source.replace("forward(r: R): R", "forward(r: R): Other")
        );
        assert!(!errors(&wrong).is_empty(), "{wrong}");
    }
}

#[test]
fn integer_aliases_check_bounds_at_bindings_assignments_and_returns() {
    let source = "type Seats = int(1, 100)\ntype Quantity = Seats\n";
    for body in [
        "let mut n: Quantity = 1\nn = 100",
        "let mut n = 1\nn = 2",
        "fn capacity(): Quantity { return 100 }",
    ] {
        assert!(errors(&format!("{source}{body}")).is_empty(), "{body}");
    }
    for body in [
        "let n: Quantity = -1",
        "let n: Quantity = 101",
        "let mut n: Quantity = 1\nn = 0",
        "let n: Quantity = true",
        "fn capacity(): Quantity { return 101 }",
    ] {
        assert!(!errors(&format!("{source}{body}")).is_empty(), "{body}");
    }
}

#[test]
fn checker_exposes_the_receiver_of_the_requested_field_only() {
    use prpl_check::{SoundTy, field_receiver_type};
    let src = "type Contact = { city: text }\nfn city(c: Contact): text { return c.city }\nlet n = 42\nprint(n.other)";
    let program = parse(src, "test.prpl").program;
    assert!(
        matches!(field_receiver_type(&program, "test.prpl", "city"), Some(SoundTy::Record { name: Some(name), .. }) if name == "Contact")
    );
    assert_eq!(field_receiver_type(&program, "test.prpl", "absent"), None);
}

#[test]
fn declared_text_refinements_check_literal_lengths_and_patterns() {
    let schema = r"use `std/regex`
type Size = text(2, 4, `length rule`)
type Code = Size check(s => regex.is_match(`^[a-z]+$`, s), `format rule`)
type Row = { code?: Code }
";
    for (literal, message) in [
        ("ab", None),
        ("abcd", None),
        ("abcde", Some("length rule")),
        ("a", Some("length rule")),
        ("🌍", Some("length rule")),
        ("🌍é", Some("format rule")),
        ("ab1", Some("format rule")),
    ] {
        for binding in [
            format!("let x: Code = `{literal}`"),
            format!("let rows: Row[] = [{{ code: `{literal}` }}]"),
        ] {
            let messages = errors(&format!("{schema}{binding}"));
            assert_eq!(
                messages,
                message.into_iter().collect::<Vec<_>>(),
                "{binding}"
            );
        }
    }
    let loop_errs = errors("type Loop = Loop?\nlet value: Loop = `ok`");
    assert!(
        loop_errs.iter().any(|e| e.contains("cyclic type alias")),
        "{loop_errs:?}"
    );
}

#[test]
fn recursive_json_alias_preserves_the_packaged_jq_comparisons() {
    let source = include_str!("../../../examples/prpl_jq/main.prpl");
    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn literal_refinements_follow_optional_types_and_respect_predicate_scope() {
    let source = r"type Code = text(2, 4, `length rule`)
let absent: Code? = null
let code: Code? = ``";
    assert!(errors(source).iter().any(|e| e == "length rule"));
    let numeric = errors("let n: int(100, 200) = `abc`");
    assert!(!numeric.is_empty());
    assert!(!numeric.iter().any(|e| e.contains("text length")));

    let prefix = r"use `std/regex`
type Code = text check(s => ";
    for predicate in [
        r#"regex.is_match("never", "fixed")"#,
        r#"predicate.is_match("never", s)"#,
        r#"regex.is_match("never", other)"#,
    ] {
        let src = format!("{prefix}{predicate}, `dynamic predicate`)\nlet code: Code = `sample`");
        assert!(
            !errors(&src).iter().any(|e| e == "dynamic predicate"),
            "{predicate}"
        );
    }
    let no_import = r"type C = text check(s => regex.is_match(`^a$`, s), `regex rule`)
let c: C = `b`";
    assert!(!errors(no_import).iter().any(|e| e == "regex rule"));
}

#[test]
fn value_parameters_bind_once_across_arguments_and_preserve_the_result() {
    let source = r"type Money<c: text> = { cents: int } check(m => m.cents >= 0, `positive`)
fn pair<c: text>(a: Money<c>, b: Money<c>): Money<c> { return a }
let euro: Money<`EUR`> = { cents: 100 }
let dollar: Money<`USD`> = { cents: 200 }
let total: Money<`EUR`> = pair(euro, euro)";
    assert_eq!(errors(source), Vec::<String>::new());
    assert!(!errors(&source.replace("pair(euro, euro)", "pair(euro, dollar)")).is_empty());
    assert!(!errors(&source.replace("total: Money<`EUR`>", "total: Money<`USD`>")).is_empty());
}

#[test]
fn computed_inline_integer_limits_preserve_the_runtime_fault_contract() {
    let source = include_str!("../../../tests/language/conformance/cases/typ_structural.prpl");
    assert_eq!(errors(source), Vec::<String>::new());
    assert!(!errors("let n: int(0, 10) = 50").is_empty());
    assert!(!errors("let n: int(0, 10) = `no`").is_empty());
}

#[test]
fn record_type_parameters_shadow_outer_refinements() {
    let source = r"type Code = text(2, 4, `length rule`)
type Box<Code> = { value: Code }
let boxed: Box<text> = { value: `a` }";
    assert_eq!(errors(source), Vec::<String>::new());
}

#[test]
fn a_text_literal_with_zero_segments_has_zero_characters() {
    use prpl_syntax::ast::{Expr, Item, Stmt};
    let mut program = parse("let value: text(1, 4, `empty text`) = `x`", "empty.prpl").program;
    let [
        Item::Stmt(Stmt::Let {
            value: Expr::Str { parts, .. },
            ..
        }),
    ] = program.items.as_mut_slice()
    else {
        panic!("expected a text initializer");
    };
    parts.clear();
    let result = check_program(&program, "empty.prpl");
    assert!(
        result
            .diags
            .iter()
            .any(|d| d.code == "E005" && d.message == "empty text")
    );
}

#[test]
fn stage_calls_require_handling_node_error() {
    let bad = r"
@stage(`work`)
fn remote(x: int): int { return x * 2 }
let v = remote(21)
print(v + 1)
";
    let errs = errors(bad);
    assert!(
        errs.iter().any(|e| e.contains("fallible")),
        "expected fallible E006 for unhandled @stage call, got {errs:?}"
    );
    let good = r"
@stage(`work`)
fn remote(x: int): int { return x * 2 }
let v = remote(21) or -1
print(v + 1)
";
    assert_eq!(errors(good), Vec::<String>::new());
}
