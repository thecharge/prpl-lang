//! The character-level grammar and parser share the canonical fixtures.
use prpl_syntax::ast::{Item, LiteralType, TypeExpr};
use prpl_syntax::{format_source, parse};

#[test]
fn original_ranges_survive_folding_and_utf8() {
    let source =
        "// Ω\r\ntype T = { [`te` + `st`]: int, [k: text]: int | `value`, `key_name`: `value` }";
    let parsed = parse(source, "type.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let Item::TypeDecl(decl) = &parsed.program.items[0] else {
        panic!()
    };
    let TypeExpr::Indexed { fields, index } = &decl.ty else {
        panic!()
    };
    let slice = |span: prpl_syntax::Span| &source[span.start..span.end];
    assert_eq!(slice(index.span), "[k: text]");
    assert_eq!(index.binder, "k");
    assert_eq!(index.line, 2);
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name, "test");
    assert_eq!(slice(fields[0].key_span), "[`te` + `st`]");
    assert_eq!(slice(fields[1].key_span), "`key_name`");
    let TypeExpr::Literal(LiteralType::Text(value), span) = &fields[1].ty else {
        panic!()
    };
    assert_eq!(slice(*span), "`value`");
    assert_eq!(value, "value");
}

#[test]
fn duplicates_identify_both_ranges_and_recover() {
    for (first, second) in [
        ("test", "`test`"),
        ("`test`", "[`test`]"),
        ("[`te` + `st`]", "test"),
        ("[key: text]", "[k: text]"),
    ] {
        let source = format!("type Row = {{ {first}: int,\n    {second}: int }}");
        let parsed = parse(&source, "row.prpl");
        assert_eq!(parsed.diags.len(), 2);
        for (i, key) in [first, second].iter().enumerate() {
            let diag = &parsed.diags[i];
            assert!(diag.message.contains("duplicate record key"));
            assert_eq!(diag.line, i + 1);
            let span = diag.span.unwrap();
            assert_eq!(&source[span.start..span.end], *key);
        }
        let repaired = format!("type Row = {{ {first}: int, retries: int }}");
        assert!(parse(&repaired, "row.prpl").diags.is_empty());
    }
}

#[test]
fn no_runtime_keys_or_overflow() {
    for bad in ["[clock()]", "[`prefix` + key]", "[`{key}`]", "`{key}`"] {
        let source = format!("type Test = {{ {bad}: int }}");
        let parsed = parse(&source, "test.prpl");
        assert!(parsed.diags[0].message.contains("constant text"));
        let fixed = source.replace(bad, "[`pre` + `fix`]");
        assert!(parse(&fixed, "test.prpl").diags.is_empty());
    }
    let parse_bound = |value| parse(&format!("type Exact = {value}"), "test.prpl").diags;
    assert!(!parse_bound("9223372036854775808").is_empty());
    assert!(!parse_bound("-9223372036854775809").is_empty());
    assert!(parse_bound("9223372036854775807").is_empty());
    assert!(parse_bound("-9223372036854775808").is_empty());
}

#[test]
fn grammar_pairs_and_round_trips() {
    for case in include_str!("../../../tests/grammar/record_types.tsv")
        .lines()
        .chain(include_str!("../../../tests/grammar/integer_ops.tsv").lines())
        .chain(include_str!("../../../tests/grammar/import_aliases.tsv").lines())
    {
        let (expected, source) = case.split_once('\t').unwrap();
        let parsed = parse(source, "type.prpl");
        assert_eq!(
            parsed.diags.is_empty(),
            expected == "accept",
            "{source}: {:?}",
            parsed.diags
        );
        if expected == "accept" {
            let formatted = format_source(source);
            assert_eq!(formatted.trim(), source);
            assert_eq!(format_source(&formatted), formatted);
        }
    }
}

#[test]
fn index_colon_does_not_change_slice_spacing() {
    let source = "type T={[`te`+`st`]:int,[k:text]:int|`value`,`x-y`?:int}\nlet part=xs[i: text]\n";
    let clean = format_source(source);
    assert_eq!(
        clean,
        "type T = { [`te` + `st`]: int, [k: text]: int | `value`, `x-y`?: int }\nlet part = xs[i:text]\n"
    );
    assert_eq!(format_source(&clean), clean);
}
