//! Guard schema size and optional fields when declarations share or repeat record types.
use prpl_syntax::ast::{Item, Stmt};
use prpl_syntax::record_ranges::{MergedRange, merged_ranges};

#[test]
fn shared_and_recursive_records_keep_one_rule_per_declaration() {
    let source = "
type Leaf = { port: int(1, 65535) }
type Plain = { tag: text, parent?: Plain }
type Branch = { a: Leaf, b: Leaf }
type Root = { left: Branch, right: Branch, parent?: Root, other?: Plain }
let tree: Root = { ...base }
";
    let parsed = prpl_syntax::parse(source, "shared.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let declarations = prpl_syntax::aliases::declarations(&parsed.program);
    let Some(Item::Stmt(Stmt::Let { value, ty, .. })) = parsed.program.items.last() else {
        panic!("missing tree binding");
    };
    let rules = merged_ranges(value, ty.as_ref(), |name| declarations.get(name).copied());
    let MergedRange::Record(root) = &rules[0] else {
        panic!("expected root record")
    };
    assert!(rules.len() <= declarations.len() + 1);
    assert_eq!(
        root.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["left", "right", "parent"]
    );
    assert_eq!(root[0].target, root[1].target);
    assert_eq!(root[2].target, 0);
    assert!(root[2].optional && root[2].allow_absent);
    let MergedRange::Record(branch) = &rules[root[0].target] else {
        panic!("expected branch record")
    };
    assert_eq!(branch[0].target, branch[1].target);
}

#[test]
fn assignment_and_slice_visitors_keep_semantics_and_source_order() {
    use prpl_syntax::ast::{AssignOp, BinOp, Expr, IndexItem};
    for (assign, binary) in [
        (AssignOp::Set, None),
        (AssignOp::Add, Some(BinOp::Add)),
        (AssignOp::Sub, Some(BinOp::Sub)),
        (AssignOp::Mul, Some(BinOp::Mul)),
        (AssignOp::Div, Some(BinOp::Div)),
    ] {
        assert_eq!(assign.binary(), binary);
    }
    let int = |value| Expr::Int {
        unsigned_pattern: false,
        value,
        unit: None,
        line: 1,
    };
    let slice = IndexItem::Slice {
        start: Some(Box::new(int(1))),
        end: Some(Box::new(int(8))),
        step: Some(Box::new(int(2))),
        inclusive: false,
    };
    assert_eq!(
        slice.expressions().cloned().collect::<Vec<_>>(),
        [int(1), int(8), int(2)]
    );
    let single = IndexItem::Single(int(4));
    assert_eq!(single.expressions().cloned().collect::<Vec<_>>(), [int(4)]);
}

#[test]
fn sibling_positions_follow_the_active_utf8_buffer() {
    use prpl_syntax::parser::{parse, parse_after};
    let active = "// München\n// row two\n// row three\n";
    let sibling = "let score = 42\nprint(score)\n";
    let combined = parse(&format!("{active}\n{sibling}"), "file.prpl");
    let shifted = parse_after(sibling, "file.prpl", active);
    assert!(shifted.diags.is_empty());
    assert_eq!(shifted.program, combined.program);
    let bad = parse_after("\n\"unterminated", "file.prpl", active);
    assert_eq!(bad.diags[0].line, 6);
}

#[test]
fn utf8_byte_limit_accepts_the_exact_boundary() {
    use prpl_syntax::parser::{MAX_SOURCE_BYTES, parse};
    let mut source = format!("//{}", "a".repeat(MAX_SOURCE_BYTES - 2));
    assert!(parse(&source, "large.prpl").diags.is_empty());
    source.push('a');
    assert_eq!(parse(&source, "large.prpl").diags.len(), 1);
}

#[test]
fn interpolation_offsets_skip_escapes_and_preserve_utf8_bytes() {
    use prpl_syntax::ast::{Expr, StrPart};
    let raw = r"`é \{literal} {user} {count}`";
    let ranges = prpl_syntax::interpolation_ranges(raw);
    assert_eq!(
        ranges.iter().map(|r| &raw[r.clone()]).collect::<Vec<_>>(),
        ["user", "count"]
    );
    let source = format!("let message = {raw}");
    let result = prpl_syntax::parse(&source, "message.prpl");
    let Item::Stmt(Stmt::Let {
        value: Expr::Str { parts, .. },
        ..
    }) = &result.program.items[0]
    else {
        panic!("expected text");
    };
    let names = parts
        .iter()
        .filter_map(|part| match part {
            StrPart::Interp(Expr::Ident {
                span: Some(span),
                line,
                ..
            }) => Some((&source[span.start..span.end], *line)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(names, [("user", 1), ("count", 1)]);
}

#[test]
fn explicit_guards_preserve_nested_paths_and_last_writes() {
    use prpl_syntax::{
        ast::TypeExpr,
        record_ranges::{FieldCheck, field_guards},
    };
    let parsed=prpl_syntax::parse("
type Leaf = { label: text, port: int(1, 65535) }
type Root = { left: Leaf, right: Leaf, extra: Leaf }
let tree: Root = { left: { port: first }, left: { port: second }, right: { port: -1 }, extra: { port: 42 } }
","fields.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let declarations = prpl_syntax::aliases::declarations(&parsed.program);
    let Some(Item::Stmt(Stmt::Let { value, ty, .. })) = parsed.program.items.last() else {
        panic!()
    };
    assert!(merged_ranges(value, ty.as_ref(), |n| declarations.get(n).copied()).is_empty());
    let guards = field_guards(value, ty.as_ref(), |n| declarations.get(n).copied());
    assert_eq!(guards.keys().copied().collect::<Vec<_>>(), [1]);
    let FieldCheck::Record(nested) = &guards[&1].check else {
        panic!()
    };
    let FieldCheck::Integer(limits) = &nested[&0].check else {
        panic!()
    };
    let TypeExpr::Limits { message, .. } = limits.as_ref() else {
        panic!()
    };
    assert_eq!(
        message.as_deref(),
        Some("left.port: must be from 1 to 65535")
    );
}
