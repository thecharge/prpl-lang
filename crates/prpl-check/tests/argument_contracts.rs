//! Boundary cases for argument checking, static shapes and memory policy.
use prpl_check::units::{ArrayShape, ShapeDim};
use prpl_check::{ClusterConfig, check_memory_boundaries, check_soundness_passes};
use prpl_syntax::parse;
use std::collections::BTreeMap;

fn expect(source: &str, codes: &[&str]) {
    let parsed = parse(source, "arguments.prpl");
    assert!(parsed.diags.is_empty(), "{source} {:?}", parsed.diags);
    let diagnostics = check_soundness_passes(&parsed.program, "arguments.prpl");
    let actual: Vec<_> = diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert_eq!(actual, codes, "{source} {diagnostics:?}");
}

#[test]
fn list_gaps_preserve_the_optional_element_type_in_either_order() {
    for data in ["[null, 1.0]", "[2.0, null, 3.0]", "[1.0, null]"] {
        expect(&format!("let samples: float?[] = {data}"), &[]);
        expect(&format!("let samples: float[] = {data}"), &["E005"]);
    }
    expect("let mixed = [2.0, null, `wrong`]", &["E005"]);
    expect("let samples: float?[] = [2.0, null, 3.0]", &[]);
}

#[test]
fn opaque_data_requires_validation_before_a_concrete_call() {
    let consume = "fn consume(value: int): int { return value }";
    for visibility in ["", "export "] {
        for (ty, codes) in [("Data", &["E005"][..]), ("int", &[][..])] {
            let relay =
                format!("{visibility}fn relay(input: {ty}): int {{ return consume(input) }}");
            expect(&format!("{consume}\n{relay}"), codes);
        }
    }
}

#[test]
fn list_and_rest_arguments_have_distinct_contracts() {
    let functions =
        "fn first(xs: int[]): int { return xs[0] }\nfn count(...xs: int[]): int { return len(xs) }";
    for call in [
        "first(42)",
        "first()",
        "count(1, false)",
        "count(1, ...[false])",
        "count([1])",
    ] {
        expect(&format!("{functions}\n{call}"), &["E005"]);
    }
    for call in [
        "first([42])",
        "count()",
        "count(1, 2)",
        "count(1, ...[2, 3])",
    ] {
        expect(&format!("{functions}\n{call}"), &[]);
    }
}

#[test]
fn generic_substitution_checks_the_instantiated_body() {
    let source = "fn render<T>(x: T): text { return upper(x) }";
    expect(&format!("{source}\nrender(1)"), &["E005"]);
    expect(&format!("{source}\nrender(`a`)"), &[]);
}

#[test]
fn literal_budgets_have_distinct_diagnostics() {
    for (value, codes) in [
        ("0", &["E045"][..]),
        ("-1", &["E045"]),
        ("0.0", &["E045"]),
        ("0.5", &["E012"]),
        ("true", &["E005"]),
        ("[]", &["E005"]),
        ("`wrong`", &["E045"]),
        ("1024", &[]),
        ("`1MiB`", &[]),
    ] {
        expect(
            &format!("use `std/mem`\nmem.limit({value}, () => 1)"),
            codes,
        );
    }
}

#[test]
fn boards_require_an_annotation_and_matching_values() {
    for (binding, count) in [("b", 1), ("b: Board<int>", 0)] {
        let source = format!("use `std/board`\nlet {binding} = board.open(`last`)");
        let parsed = parse(&source, "board.prpl");
        assert!(parsed.diags.is_empty());
        let result = check_memory_boundaries(
            &parsed.program,
            &ClusterConfig::default(),
            &BTreeMap::new(),
            "board.prpl",
        );
        assert_eq!(
            result.diags.iter().filter(|d| d.code == "E047").count(),
            count
        );
    }
    let board = "use `std/board`\nlet b: Board<int> = board.open(`last`)";
    expect(&format!("{board}\nboard.put(b, `x`, false)"), &["E005"]);
    expect(&format!("{board}\nboard.put(b, `x`, 1)"), &[]);
}

#[test]
fn symbolic_axes_bind_once_per_call_and_propagate_to_results() {
    let first = "fn first(x: int[N], y: int[N]): int[N] { return x }";
    let setup = format!("{first}\nlet a: int[2] = [1,2]\nlet b: int[3] = [1,2,3]");
    expect(
        &format!("{setup}\nlet c: int[2] = first(a,a)\nlet d: int[3] = first(b,b)"),
        &[],
    );
    expect(&format!("{setup}\nprint(first(a,b))"), &["E005"]);
    expect(&format!("{setup}\nlet c: int[3] = first(a,a)"), &["E005"]);
    let square = "fn square(x: int[N,N]): int { return 1 }";
    expect(&format!("{square}\nprint(square([[1,2],[3,4]]))"), &[]);
    expect(&format!("{square}\nprint(square([[1,2],[3]]))"), &["E005"]);
    expect(
        &format!("{square}\nprint(square([[1,2,3],[4,5,6]]))"),
        &["E005"],
    );
}

#[test]
fn every_literal_row_and_axis_must_match() {
    for bad in [
        "int[2,2] = [[1,2],[3]]",
        "int[N,N] = [[1,2,3],[4,5,6]]",
        "int[2] = [`bad`, `worse`]",
        "int[2,1] = [1,2]",
        "u8[2] = [0,256]",
        "int[1,2,1] = [[[0],[1,2]]]",
        "float[2] = [1,2]",
    ] {
        expect(&format!("let bad: {bad}"), &["E005"]);
    }
    for good in [
        "int[N,N] = [[1,2],[3,4]]",
        "int[_,_] = [[1,2,3],[4,5,6]]",
        "float[2,0] = [[],[]]",
        "i8[2] = [-128,127]",
        "u8[2] = [0,255]",
        "int[0x2,0b10] = [[1,2],[3,4]]",
        "int[][] = [[1,2],[3]]",
    ] {
        expect(&format!("let good: {good}"), &[]);
    }
    let invalid = parse("let x: int[18446744073709551616] = []", "arguments.prpl");
    assert_eq!(invalid.diags[0].code.as_str(), "E001");
    expect(
        "fn receive(x: int[4294967296,4294967296]) { print(x) }",
        &["E005"],
    );
}

#[test]
fn matrix_rank_and_fixed_bounds_are_checked_on_both_axes() {
    let matrix = ArrayShape {
        dims: vec![ShapeDim::Fixed(2); 2],
    };
    let vector = ArrayShape {
        dims: vec![ShapeDim::Fixed(2)],
    };
    assert!(matrix.matmul(&vector).is_err());
    assert!(vector.matmul(&matrix).is_err());
    assert_eq!(matrix.matmul(&matrix).unwrap(), matrix);
    let a = "let a: float[1, 2] = [[1.0, 2.0]]";
    for expr in ["a[0, 2]", "a[1, 0]", "matmul(a, a)"] {
        expect(&format!("{a}\nprint({expr})"), &["E005"]);
    }
    expect(&format!("{a}\nprint(a[0, 1])"), &[]);
    expect("print(read(`a`) + 1)", &["E005"]);
}

#[test]
fn record_properties_are_typed_and_can_be_shadowed() {
    for field in ["len", "values"] {
        expect(
            &format!("let r = {{ x: 1 }}\nlet wrong: bool = r.{field}"),
            &["E005"],
        );
        expect(
            &format!("let r = {{ {field}: true }}\nlet ok: bool = r.{field}"),
            &[],
        );
    }
}

#[test]
fn test_and_proof_blocks_have_separate_permissions() {
    expect("test `case` { assume(true) }", &["E005"]);
    expect("prove `case` { assume(true) }", &[]);
    expect("prove `case` { upper(7) }", &["E005"]);
}

#[test]
fn applied_record_patterns_keep_the_instantiated_type() {
    let source = "type Box<T> = { value: T }\nlet b: Box<int> = { value: 1 }\nlet { value } = b";
    expect(&format!("{source}\nlet wrong: text = value"), &["E005"]);
    expect(&format!("{source}\nlet right: int = value"), &[]);
}

#[test]
fn early_returns_only_remove_errors_on_the_current_path() {
    expect(
        "fn add(x: int?): int { if x is null { return 0 }\nreturn x + 1 }",
        &[],
    );
    expect("fn add(x: int?): int { return x + 1 }", &["E005"]);
    let setup = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/argument_contracts_early_returns_only_remove_errors_on_the_current_.prpl"
    ));
    let a = "if x is Fault.A(msg) { return 0 }";
    let b = "if x is Fault.B(msg) { return 0 }";
    for (guards, expected) in [
        (format!("{a}\n{b}"), &[][..]),
        ("if x is Fault { return 0 }".into(), &[]),
        ("if x is Other { return 0 }".into(), &["E006"]),
        (
            format!("if x is Other.A(msg) {{ return 0 }}\n{b}"),
            &["E006"],
        ),
        (format!("if cond {{ {a} }}\n{b}"), &["E006"]),
        (format!("{a}\nx = load()\n{b}"), &["E006"]),
        (format!("{a}\nlet x = load()\n{b}"), &["E006"]),
    ] {
        expect(&format!("{setup}\n{guards}\nreturn x + 1\n}}"), expected);
    }
}

#[test]
fn guarded_parameters_distinguish_literals_and_computed_integers() {
    let source = "type Port = int(1, 65535)\nfn listen(port: Port): int { return port }";
    expect(&format!("{source}\nlisten(0)"), &["E005"]);
    expect(&format!("{source}\nlisten(65535)"), &[]);
    expect(
        &format!("{source}\nfn relay(n: int): int {{ return listen(n) }}"),
        &[],
    );
}

#[test]
fn nested_port_guards_refine_only_computed_integers() {
    let source = "type Port = int(1, 65535)\ntype Listener = { port: Port }\ntype Server = { listener: Listener }";
    for (field, expected) in [
        ("n", &[][..]),
        ("65535", &[]),
        ("0", &["E005"]),
        ("flag", &["E005"]),
    ] {
        expect(
            &format!(
                "{source}\nfn configure(n: int, flag: bool) {{\nlet s: Server = {{ listener: {{ port: {field} }} }}\n}}"
            ),
            expected,
        );
    }
}

#[test]
fn packed_records_require_the_declared_identity() {
    let source = "@pack\ntype First = { id: int }\n@pack\ntype Second = { id: int }\nlet a: First = { id: 1 }";
    expect(&format!("{source}\nlet b: Second = a"), &["E005"]);
    expect(&format!("{source}\nlet b: First = a"), &[]);
}

#[test]
fn wider_structural_match_wins_in_both_orders() {
    use prpl_check::soundness::{OverloadCandidate, SoundTy, resolve_overload};
    let fields = |names: &[&str]| SoundTy::Record {
        name: None,
        fields: names
            .iter()
            .map(|name| ((*name).into(), SoundTy::Text))
            .collect(),
        nominal: false,
    };
    let candidate = |line, first_param| OverloadCandidate {
        name: "describe".into(),
        first_param,
        ret: SoundTy::Text,
        line,
    };
    let mut choices = [
        candidate(1, fields(&["a"])),
        candidate(2, fields(&["a", "b"])),
    ];
    let argument = fields(&["a", "b", "c"]);
    for _ in 0..2 {
        let picked = resolve_overload(&choices, &argument, "dispatch.prpl", 1).unwrap();
        assert_eq!(picked.line, 2);
        choices.reverse();
    }
}

#[test]
fn diagnostic_types_retain_units_and_nested_values() {
    use prpl_check::soundness::{SoundTy, describe_sound_ty};
    use prpl_check::units::UnitDim;
    for (ty, expected) in [
        (SoundTy::Float(UnitDim::default()), "float"),
        (SoundTy::Float(UnitDim::parse("m/s").unwrap()), "float<m/s>"),
        (SoundTy::Int(None, None), "int"),
        (SoundTy::Bool, "bool"),
        (SoundTy::Text, "text"),
        (SoundTy::Data, "Data"),
        (SoundTy::Unknown, "unknown"),
        (SoundTy::Null, "null"),
        (SoundTy::Void, "void"),
        (
            SoundTy::Optional(Box::new(SoundTy::List(Box::new(SoundTy::Text)))),
            "text[]?",
        ),
    ] {
        assert_eq!(describe_sound_ty(&ty), expected);
    }
}

#[test]
fn list_and_optional_arguments_bind_generic_results() {
    for (definition, call) in [
        ("fn first<T>(xs: T[]): T { return xs[0] }", "first([1])"),
        (
            "fn choose<T>(x: T?): T { if x is null { exit 1 }\nreturn x }",
            "choose(1)",
        ),
    ] {
        expect(&format!("{definition}\nlet n: int = {call}"), &[]);
        expect(
            &format!("{definition}\nlet wrong: text = {call}"),
            &["E005"],
        );
    }
}

#[test]
fn filter_checks_text_elements_and_complete_return_paths() {
    expect("filter(`ab`, x => x)", &["E005"]);
    expect("`ab` |> filter(x => x)", &["E005"]);
    expect("filter([1], x => { return })", &["E005"]);
    expect("filter([1], x => { if x > 0 { return true } })", &["E005"]);
    expect(
        "filter([1], x => { if x > 0 { return true } else if x < 0 { return false } else { return true } })",
        &[],
    );
}

#[test]
fn conditional_predicates_require_both_branches_but_void_functions_can_return() {
    for branches in [
        "if x > 0 { return true } else { print(x) }",
        "if x > 0 { print(x) } else { return false }",
    ] {
        expect(&format!("filter([1], x => {{ {branches} }})"), &["E005"]);
    }
    expect(
        "filter([1], x => { if x > 0 { return true } else { return false } })",
        &[],
    );
    expect("fn done() { return }\ndone()", &[]);
}

#[test]
fn leading_spread_flattens_one_list_level_and_preserves_return_checks() {
    for (expression, expected) in [
        ("[...xs[0..1], 2, ...xs[1..2]]", true),
        ("[...xs]", true),
        ("[xs]", false),
    ] {
        let source = format!("fn copy(xs: int[]): int[] {{ return {expression} }}");
        let parsed = parse(&source, "arguments.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let checked = prpl_check::check_program(&parsed.program, "arguments.prpl");
        assert_eq!(checked.diags.is_empty(), expected, "{:?}", checked.diags);
    }
}

#[test]
fn check_methods_callbacks_and_external_signatures() {
    for (source, codes) in [
        ("let mut a = fill(2, 0)\na[0] = 4", &[][..]),
        ("let mut a: int(0, 2)[] = [1]\na[0] = 4", &["E005"]),
        ("[1].reverse().missing()", &["E002"]),
        ("`alpha`.upper(1)", &["E005"]),
        (
            "fn run(f: fn(int): int): int { return f(1) }\nprint(run((i: int) => i+1))",
            &[],
        ),
        ("fn run(f: fn(int): int): int { return f() }", &["E005"]),
        (
            "fn run(f: fn(int): int): int { return f(1) }\nprint(run((s: text) => 2))",
            &["E005"],
        ),
        (
            "extern fn add(a: int, b: int): int\nprint(add(1))",
            &["E005"],
        ),
        ("extern fn add(a: int, b: int): int\nprint(add(1,2))", &[]),
    ] {
        expect(source, codes);
    }
}

#[test]
fn specializing_mapped_overloads_keeps_fallible_outputs() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-check/argument_contracts_specializing_mapped_overloads_keeps_fallible_out.prpl"
    ));
    expect(&format!("{source}print(total([valid]))"), &[]);
    expect(
        &format!("{source}print(total([valid]))\nprint(total([raw]))"),
        &["E005"],
    );
    expect(&format!("{source}print(total([false]))"), &["E005"]);
    expect(&source.replace("value(x)", "value(x, x)"), &["E005"]);
}

#[test]
fn fill_minus_one() {
    for (source, codes) in [
        ("let mut xs = fill(4, -1)\nxs[0] = 5", &[][..]),
        (
            "let mut xs = fill(4, -100)\nxs[0] = -200\nxs[1] = 5",
            &[][..],
        ),
        ("let mut r = { a: -1 }\nr.a = 5", &[][..]),
        (
            "let mut xs: int(-1, -1)[] = fill(4, -1)\nxs[0] = 5",
            &["E005"][..],
        ),
    ] {
        expect(source, codes);
    }
}
