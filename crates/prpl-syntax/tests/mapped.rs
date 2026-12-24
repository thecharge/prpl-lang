//! Source identity, binder scope, and finite domain restrictions.
use prpl_syntax::ast::{ArrayDim, Item, TypeExpr};
use prpl_syntax::{format_source, parse};

#[test]
fn distinguish_array_dimensions_from_projections() {
    let source = "type Shapes<T, N: int> = { rows: T[], triple: T[3], items: T[N] }\n\ntype Patch<T> = { [k in keyof T]?: T[k] }\n\ntype Row = { id: int, owner: text }\n\ntype Update = Patch<Row>\nlet keyof = 2\nlet readonly = keyof";
    let parsed = parse(source, "shape.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    assert_eq!(format_source(source).trim(), source);
    let at = |i: usize| {
        let Item::TypeDecl(td) = &parsed.program.items[i] else {
            panic!()
        };
        &td.ty
    };
    check_shapes(at(0));
    let TypeExpr::Mapped(map) = at(1) else {
        panic!()
    };
    assert_eq!(&source[map.value_span.start..map.value_span.end], "T[k]");
    assert_eq!(&source[map.key_span.start..map.key_span.end], "k");
    assert_eq!(&source[map.span.start..map.span.end], "[k in keyof T]");
    let TypeExpr::Record(row) = at(2) else {
        panic!()
    };
    let TypeExpr::Record(patch) = at(3) else {
        panic!()
    };
    assert_eq!(patch.len(), 2);
    for (original, projected) in row.iter().zip(patch) {
        assert_eq!(projected.ty, original.ty);
        assert!(projected.optional);
        assert_eq!(original.key_span, projected.key_span);
    }
}

#[test]
fn diagnose_and_repair_each_domain_error() {
    let finite = "type Keys = `x` | `y`\n\ntype Row = { [k in Keys as `label_{k}`]: int }";
    for (invalid, expected, repaired) in [
        (
            "type Bad<T, k: int> = { [k in keyof T]: T[k] }",
            "rename",
            "type Good<T, k: int> = { [fieldKey in keyof T]: T[fieldKey] }",
        ),
        (
            "type Bad = { [k in text as `x{k}`]: int }",
            "open text",
            finite,
        ),
        (
            "type Bad = { [k in `a` | `b` as `same`]: text }",
            "duplicate mapped",
            finite,
        ),
        (
            "type Bad = { [k in `a` as `label_{z}`]: text }",
            "template",
            finite,
        ),
        ("type Bad = { [k in keyof Bad]: int }", "recursive", finite),
        (
            "type Keys = Keys | `z`\n\ntype Bad = { [k in Keys]: int }",
            "recursive",
            finite,
        ),
    ] {
        let result = parse(invalid, "keys.prpl");
        assert!(
            result
                .diags
                .iter()
                .any(|d| d.message.contains(expected) && d.span.is_some()),
            "{invalid}: {:?}",
            result.diags
        );
        assert!(parse(repaired, "keys.prpl").diags.is_empty());
    }
}

#[test]
fn oversized_domain_fails_before_materializing_fields() {
    let keys = (0..4097)
        .map(|k| format!("`id{k}`"))
        .collect::<Vec<_>>()
        .join(" | ");
    let invalid = format!("type Rows = {{ [k in {keys}]: int }}");
    assert!(
        parse(&invalid, "limit.prpl").diags[0]
            .message
            .contains("oversized")
    );
    let fixed = invalid.replace(&keys, "`id1` | `id2`");
    assert!(parse(&fixed, "limit.prpl").diags.is_empty());
}

fn check_shapes(ty: &TypeExpr) {
    let TypeExpr::Record(fields) = ty else {
        panic!()
    };
    assert!(matches!(fields[0].ty, TypeExpr::List(_)));
    assert!(matches!(&fields[1].ty, TypeExpr::Array { dims, .. } if dims == &[ArrayDim::Fixed(3)]));
    assert!(
        matches!(&fields[2].ty, TypeExpr::Array { dims, .. } if dims == &[ArrayDim::Named("N".to_owned())])
    );
}
