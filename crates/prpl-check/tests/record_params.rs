//! Type-only record arguments must survive field access, calls and return checks.
use prpl_check::check_soundness_passes;
use prpl_syntax::parse;

fn accepts(src: &str) -> bool {
    let parsed = parse(src, "record.prpl");
    assert!(parsed.diags.is_empty(), "{src}: {:?}", parsed.diags);
    let diagnostics = check_soundness_passes(&parsed.program, "record.prpl");
    assert!(
        diagnostics.iter().all(|d| d.code == "E005"),
        "{diagnostics:?}"
    );
    diagnostics.is_empty()
}

#[test]
fn generic_callers_report_each_return_error_once_in_source_order() {
    let input = r"fn bad<T, B>(a: T, _: B): T {
    if true { return null }
    return false
}
fn caller<T>(n: T): T {
    let a = bad(n, 1)
    return bad(n, 1)
}";
    let parsed = parse(input, "types.prpl");
    assert!(parsed.diags.is_empty());
    let errors = check_soundness_passes(&parsed.program, "types.prpl");
    assert_eq!(errors.iter().map(|d| d.line).collect::<Vec<_>>(), [2, 3]);
    assert!(errors.iter().all(|d| d.code == "E005"));
}

#[test]
fn infer_record_parameters_and_check_the_result() {
    let prefix = r#"type Route<K,V> = { path: K, payload: V }
fn body<K,V>(r: Route<K,V>): V { return r.payload }
let r: Route<text,int> = { path: "/ping", payload: 200 }
"#;
    for valid in [
        "let n: int = body(r)",
        "let s: text = r.path",
        "let n: int = r.payload",
        "let x: Route<text,int> = r",
        "let xs: Route<text,int>[] = [r]",
    ] {
        assert!(accepts(&format!("{prefix}{valid}")), "{valid}");
    }
    for invalid in [
        "let n: text = body(r)",
        "let n: text = r.payload",
        "let wrong: Route<int,text> = r",
        "let wrong: Route<int,text> = {path: 1, payload: false}",
        "fn bad(): Route<int,text> { return {path: 1, payload: 2} }",
        "fn wrong<K,V>(r: Route<K,V>): V { return 42 }",
        "fn wrong<K,V>(r: Route<K,V>): V { return r.path }",
        "fn bad(x: Route<int>): int { return 1 }",
        "let x: Route<text,3> = r",
        "let x: Route = r",
        "type Bad<T,T> = { x: T }",
        "type Bad = { data: Route<text> }",
    ] {
        assert!(!accepts(&format!("{prefix}{invalid}")), "{invalid}");
    }
}

#[test]
fn nested_fields_and_parameter_identity() {
    let prefix = r#"type Box<T> = { data: T }
type Bag<U> = { items: Box<U>[] }
type Tag<T> = { code: int }
let box: Box<text> = { data: "ok" }
let t: Tag<int> = { code: 10 }
"#;
    assert!(accepts(&format!(
        "{prefix}let bag: Bag<text> = {{items: [box]}}"
    )));
    assert!(!accepts(&format!(
        "{prefix}let bag: Bag<int> = {{items: [box]}}"
    )));
    assert!(!accepts(&format!("{prefix}let wrong: Tag<text> = t")));
}

#[test]
fn fixed_http_signature_rejects_wrong_types_and_arity() {
    for args in [
        "8080",
        r#"8080, "/", false"#,
        r#""8080", "/", "ok""#,
        "8080, 0, 1",
    ] {
        assert!(!accepts(&format!(
            "use \"std/http\"\nlet _ = http.serve_fixed({args}) or exit \"error\""
        )));
    }
    assert!(accepts(
        "use \"std/http\"\nlet _ = http.serve_fixed(8080, \"/\", \"ok\") or exit \"error\""
    ));
}

#[test]
fn assignment_checks_both_plain_and_compound_writes() {
    for value in ["= 2", "+= 2", "-= 1", "*= 3"] {
        assert!(accepts(&format!("let mut x: int = 1\nx {value}")));
    }
    for value in [
        "= \"bad\"",
        "+= \"bad\"",
        "-= false",
        "*= true",
        "/= \"bad\"",
    ] {
        assert!(!accepts(&format!("let mut x: int = 1\nx {value}")));
    }
    let parsed = parse("let mut x: float<m> = 1.0<m>\nx += 1.0<s>", "units.prpl");
    assert!(parsed.diags.is_empty());
    assert!(
        check_soundness_passes(&parsed.program, "units.prpl")
            .iter()
            .any(|d| d.code == "E012")
    );
}

#[test]
fn compound_writes_use_the_binary_numeric_rules() {
    for (write, code) in [("+= 2.0", "E010"), ("/= 2", "E009")] {
        let parsed = parse(&format!("let mut x: int = 1\nx {write}"), "write.prpl");
        assert!(parsed.diags.is_empty());
        let checked = prpl_check::check_program(&parsed.program, "write.prpl");
        assert!(checked.diags.iter().any(|d| d.code == code), "{write}");
    }
}

#[test]
fn declared_accessor_overrides_a_builtin_with_the_same_name() {
    let source = "type Box<T> = { item: T }\nfn read<T>(b: Box<T>): T { return b.item }\nlet b: Box<int> = { item: 1 }\n";
    assert!(accepts(&format!("{source}let result: int = read(b)")));
    assert!(!accepts(&format!("{source}let result: text = read(b)")));
}

#[test]
fn validate_nested_calls_and_result_predicates() {
    // A module name alone must not grant the std/http API.
    assert!(accepts("let result = http.serve_fixed(false)"));
    assert!(!accepts("let result = [1] |> filter(n => n + 1)"));
    assert!(accepts("let result = [1] |> filter(n => n > 0)"));
    assert!(!accepts(
        "enum Code { Exact(int) }\nlet c = Code.Exact(\"bad\")"
    ));
    for builtin in ["is_ok", "is_err"] {
        let input = format!("fn invalid(): int {{ return {builtin}(1) }}");
        let parsed = parse(&input, "predicate.prpl");
        assert!(parsed.diags.is_empty());
        let checked = prpl_check::check_program(&parsed.program, "predicate.prpl");
        assert!(checked.diags.iter().any(|d| d.code == "E005"), "{input}");
    }
}

#[test]
fn generic_return_allows_defaults_and_rejects_wrong_record_identity() {
    let source = "type Tag<T> = { code: int = 0, value: T }\ntype Other<T> = { code: int, value: T }\nlet t: Tag<int> = { value: 1 }\n";
    for stmt in [
        "fn tag(): Tag<int> { return { value: 2 } }",
        "fn identity(x: Tag<int>): Tag<int> { return x }",
        "let plain: {code: int, value: int} = t",
    ] {
        assert!(accepts(&format!("{source}{stmt}")), "{stmt}");
    }
    for stmt in [
        "let wrong: Other<int> = t",
        "fn wrong(x: Other<int>): Tag<int> { return x }",
        "fn wrong(): Tag<text> { return {value: 1} }",
    ] {
        assert!(!accepts(&format!("{source}{stmt}")), "{stmt}");
    }
}

#[test]
fn mismatch_diagnostics_preserve_order_and_nominal_value_parameters() {
    let source = r#"type Money<currency: text> = { cents: int }
let usd: Money<"USD"> = { cents: 1 }
let eur: Money<"EUR"> = usd"#;
    assert!(!accepts(source));
    let input = "type Pair<K,V> = { key: K, value: V }\nfn bad(): Pair<text,int> { return {key: 1, value: false} }";
    let parsed = parse(input, "types.prpl");
    assert!(parsed.diags.is_empty());
    let diags = check_soundness_passes(&parsed.program, "types.prpl");
    assert!(
        diags
            .iter()
            .any(|d| d.code == "E005" && d.message.contains("Pair<text, int>")),
        "{diags:?}"
    );
}

#[test]
fn filter_predicates_use_the_element_type_and_restore_the_outer_return_type() {
    for predicate in [
        "x => 7",
        "x => x + 1",
        "x => { return 7 }",
        "(x, y) => true",
    ] {
        for call in [
            format!("filter([1], {predicate})"),
            format!("[1] |> filter({predicate})"),
        ] {
            assert!(!accepts(&call), "{call}");
        }
    }
    assert!(accepts(
        "fn size(): int { let xs = filter([1], x => { return x > 0 })\nreturn len(xs) }"
    ));
    assert!(accepts(
        "fn filter(x: int): int { return x }\nlet n: int = 1 |> filter()"
    ));
}

#[test]
fn builtin_constraints_report_the_correct_argument() {
    for (call, position) in [
        ("range(false, 2)", 1),
        ("1 |> range(true)", 2),
        ("sum([true])", 1),
        ("float([1])", 1),
        ("float(true)", 1),
        ("len(1)", 1),
    ] {
        let parsed = parse(call, "arguments.prpl");
        assert!(parsed.diags.is_empty());
        let errors = check_soundness_passes(&parsed.program, "arguments.prpl");
        assert_eq!(errors.len(), 1, "{call} {errors:?}");
        assert_eq!(errors[0].code, "E005");
        assert!(
            errors[0]
                .message
                .starts_with(&format!("argument {position} ")),
            "{errors:?}"
        );
    }
    for call in [
        "sum([1])",
        "sum([])",
        "int(true)",
        "float(1)",
        "len([1])",
        "len(\"a\")",
    ] {
        assert!(accepts(call), "{call}");
    }
}
