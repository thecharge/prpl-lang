//! Exercise the same borrowed AST seen by checking and lowering.
use prpl_syntax::{
    AstVisitor,
    ast::{Expr, Item, Stmt},
    primary::Primary,
};

#[test]
fn primary_expressions_keep_kinds_and_source_locations() {
    let source = "let values = [5, 2.5, true, null, `ok`, user, [1], {count: 1}, user.name]";
    let parsed = prpl_syntax::parse(source, "values.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let Item::Stmt(Stmt::Let { value, .. }) = &parsed.program.items[0] else {
        panic!()
    };
    let Some(Primary::List(items, 1)) = value.primary() else {
        panic!()
    };
    check_scalars(items);
    check_structures(items);
    for (index, name) in [(5, "user"), (8, "name")] {
        let span = items[index].1.name_span().unwrap();
        assert_eq!(&source[span.start..span.end], name);
    }
}

#[test]
fn traversal_visits_nested_identifiers_once_in_source_order() {
    struct Names(Vec<String>);
    impl AstVisitor for Names {
        fn visit_expr(&mut self, expr: &Expr) {
            if let Expr::Ident { name, .. } = expr {
                self.0.push(name.clone());
            }
            prpl_syntax::walk_expr(self, expr);
        }
    }
    let source = r"print({ value: render(items[index], `{user}`) })";
    let parsed = prpl_syntax::parse(source, "nested.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut names = Names(Vec::new());
    prpl_syntax::walk_program(&mut names, &parsed.program);
    assert_eq!(names.0, ["print", "render", "items", "index", "user"]);
}

fn check_scalars(items: &[(bool, Expr)]) {
    let primary = |i: usize| items[i].1.primary();
    assert!(matches!(primary(0), Some(Primary::Int(5, None))));
    assert!(matches!(primary(1), Some(Primary::Float(2.5, None))));
    assert!(matches!(primary(2), Some(Primary::Bool(true))));
    assert!(matches!(primary(3), Some(Primary::Null)));
}
fn check_structures(items: &[(bool, Expr)]) {
    let primary = |i: usize| items[i].1.primary();
    assert!(matches!(primary(4), Some(Primary::Text([_], 1))));
    assert!(matches!(primary(5), Some(Primary::Name("user", 1))));
    assert!(matches!(primary(6), Some(Primary::List([_], 1))));
    assert!(matches!(primary(7), Some(Primary::Record([_], 1))));
    assert!(primary(8).is_none());
}

#[test]
fn interpolation_lines_advance_across_escapes_and_embedded_newlines() {
    use prpl_syntax::ast::StrPart;
    let source = r"let message = `one\
{first +
second} {third}`";
    let parsed = prpl_syntax::parse(source, "lines.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let Item::Stmt(Stmt::Let {
        value: Expr::Str { parts, .. },
        ..
    }) = &parsed.program.items[0]
    else {
        panic!()
    };
    let last = parts
        .iter()
        .filter_map(|part| match part {
            StrPart::Interp(Expr::Ident { line, .. }) => Some(*line),
            _ => None,
        })
        .next_back();
    assert_eq!(last, Some(3));
}

#[test]
fn unicode_and_hex_escapes_decode_in_strings_and_interpolations() {
    use prpl_syntax::ast::StrPart;
    let source = r"let a = `\u001b[32m\x41\u0042`
let b = `\u001b[1m{x}\x21`";
    let parsed = prpl_syntax::parse(source, "escapes.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let Item::Stmt(Stmt::Let {
        value: Expr::Str { parts: parts_a, .. },
        ..
    }) = &parsed.program.items[0]
    else {
        panic!()
    };
    assert_eq!(parts_a, &[StrPart::Literal("\x1b[32mAB".to_owned())]);
    let Item::Stmt(Stmt::Let {
        value: Expr::Str { parts: parts_b, .. },
        ..
    }) = &parsed.program.items[1]
    else {
        panic!()
    };
    assert_eq!(parts_b[0], StrPart::Literal("\x1b[1m".to_owned()));
    assert_eq!(parts_b[2], StrPart::Literal("!".to_owned()));
}
