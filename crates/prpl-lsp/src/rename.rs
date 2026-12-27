//! Resolve a unique local binding or package function before editing identifiers.
use crate::features::SourceLines;
use prpl_syntax::ast::{Expr, Item};
use prpl_syntax::{AstVisitor, Span, SyntaxKind, lex, parser::parse_with_bindings};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

struct References<'a> {
    name: &'a str,
    spans: BTreeSet<Span>,
}

impl AstVisitor for References<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        if let Expr::Ident {
            name,
            span: Some(span),
            ..
        } = expr
            && name == self.name
        {
            self.spans.insert(*span);
        }
        prpl_syntax::walk_expr(self, expr);
    }
}

fn function_range(item: &Item, starts: &[usize], len: usize) -> Option<std::ops::Range<usize>> {
    let inner = match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    };
    let Item::FnDecl(f) = inner else { return None };
    Some(*starts.get(f.line.checked_sub(1)?)?..starts.get(f.end_line).copied().unwrap_or(len))
}

struct Occurrences<'a> {
    source: SourceLines<'a>,
    spans: BTreeSet<Span>,
    locals: Vec<Span>,
    functions: usize,
    collisions: BTreeSet<Span>,
    scopes: Vec<std::ops::Range<usize>>,
}

fn occurrences<'a>(uri: &str, text: &'a str, old: &str, new: &str) -> Option<Occurrences<'a>> {
    let (parsed, bindings) = parse_with_bindings(text, uri);
    if !parsed.diags.is_empty() {
        return None;
    }
    let source = SourceLines::new(text);
    let mut refs = References {
        name: old,
        spans: BTreeSet::new(),
    };
    let mut scopes = Vec::new();
    for item in &parsed.program.items {
        refs.visit_item(item);
        scopes.extend(function_range(item, source.starts(), text.len()));
    }
    let locals: Vec<_> = bindings
        .iter()
        .filter(|b| b.name == old)
        .map(|b| b.span)
        .collect();
    refs.spans.extend(locals.iter().copied());
    let mut functions = 0;
    let mut collisions = BTreeSet::new();
    let mut after_fn = false;
    for token in lex(text, uri).0.into_iter().filter(|t| !t.kind.is_trivia()) {
        if token.kind == SyntaxKind::Ident && token.text == old {
            if after_fn {
                functions += 1;
                refs.spans.insert(token.span);
            } else if !refs.spans.contains(&token.span) {
                // Fields, labels and unsupported binding forms cannot be safely renamed here.
                return None;
            }
        }
        if token.kind == SyntaxKind::Ident && token.text == new {
            collisions.insert(token.span);
        }
        after_fn = token.text == "fn";
    }
    Some(Occurrences {
        source,
        spans: refs.spans,
        locals,
        functions,
        collisions,
        scopes,
    })
}

struct PendingEdits<'a> {
    uri: &'a str,
    source: SourceLines<'a>,
    spans: BTreeSet<Span>,
}

// Local and package renames must both fail atomically if any selected token changed.
fn checked_changes<'a>(
    documents: impl IntoIterator<Item = PendingEdits<'a>>,
    old: &str,
    new: &str,
) -> Option<Value> {
    let mut changes = serde_json::Map::new();
    for document in documents {
        let mut edits = Vec::with_capacity(document.spans.len());
        for span in document.spans {
            let (token, range) = document.source.locate(span)?;
            if token != old {
                return None;
            }
            edits.push(json!({"range":range,"newText":new}));
        }
        changes.insert(document.uri.to_owned(), Value::Array(edits));
    }
    Some(json!({"changes":changes}))
}

// LSP uinteger ranges from zero to 2^31 - 1, independent of host pointer size.
fn coordinate(value: &Value) -> Option<usize> {
    let unsigned = value.as_u64()?;
    let bounded = i32::try_from(unsigned).ok()?;
    usize::try_from(bounded).ok()
}

fn identifier_at(text: &str, position: &Value) -> Option<Span> {
    let line = coordinate(&position["line"])?;
    let column = coordinate(&position["character"])?;
    let mut lines = text.split_inclusive('\n');
    let offset = lines.by_ref().take(line).map(str::len).sum::<usize>();
    let token = crate::features::identifier_span(lines.next()?, column)?;
    Some(Span {
        start: offset + token.start,
        end: offset + token.end,
    })
}

fn valid_name(name: &str) -> bool {
    lex(name, "<rename>")
        .0
        .iter()
        .any(|t| t.kind == SyntaxKind::Ident && t.text == name)
}

pub(super) fn workspace_edit(
    uri: &str,
    position: &Value,
    old: &str,
    new: &str,
    docs: &BTreeMap<String, String>,
) -> Option<Value> {
    if !valid_name(new) {
        return None;
    }
    let text = docs.get(uri)?;
    let selected = occurrences(uri, text, old, new)?;
    let target = selected.spans.get(&identifier_at(text, position)?)?;
    let scope = selected
        .scopes
        .iter()
        .find(|scope| scope.contains(&target.start));
    let inside = |span: &Span| {
        scope.map_or_else(
            || !selected.scopes.iter().any(|s| s.contains(&span.start)),
            |s| s.contains(&span.start),
        )
    };
    if let Some(binding) = selected.locals.iter().find(|span| inside(span)) {
        if selected.functions != 0
            || !selected.collisions.is_empty()
            || (scope.is_none() && selected.spans.iter().any(|span| !inside(span)))
            || selected.locals.iter().filter(|span| inside(span)).count() != 1
            || selected
                .spans
                .iter()
                .any(|span| inside(span) && span.start < binding.start)
        {
            return None;
        }
        let spans = selected.spans.iter().copied().filter(inside).collect();
        return checked_changes(
            [PendingEdits {
                uri,
                source: selected.source,
                spans,
            }],
            old,
            new,
        );
    }
    package_function(docs, old, new)
}

pub(super) fn package_function(
    docs: &BTreeMap<String, String>,
    old: &str,
    new: &str,
) -> Option<Value> {
    if !valid_name(new) {
        return None;
    }
    let mut pending = Vec::new();
    let mut functions = 0;
    for (uri, text) in docs {
        if !text.contains(old) && !text.contains(new) {
            continue;
        }
        let found = occurrences(uri, text, old, new)?;
        if !found.locals.is_empty() || !found.collisions.is_empty() {
            return None;
        }
        functions += found.functions;
        if !found.spans.is_empty() {
            pending.push(PendingEdits {
                uri,
                source: found.source,
                spans: found.spans,
            });
        }
    }
    if functions != 1 {
        return None;
    }
    checked_changes(pending, old, new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const URI: &str = "file:///editor.prpl";

    fn local(text: &str, line: usize, column: usize) -> Option<Value> {
        let docs = BTreeMap::from([(URI.to_owned(), text.to_owned())]);
        let cursor = json!({"line":line,"character":column});
        workspace_edit(URI, &cursor, "n", "total", &docs)
    }

    #[test]
    fn function_ranges_start_after_the_newline_and_reject_stale_line_numbers() {
        let prefix = "// café\n";
        let first = "fn one(): int { return 1 }\n";
        let text = format!("{prefix}{first}fn two(): int {{ return 2 }}");
        let matches = occurrences(URI, &text, "one", "other").unwrap();
        let second = prefix.len() + first.len();
        assert_eq!(matches.scopes, [prefix.len()..second, second..text.len()]);

        let mut parsed = prpl_syntax::parse(first, URI);
        let item = &mut parsed.program.items[0];
        assert_eq!(function_range(item, &[], first.len()), None);
        assert_eq!(
            function_range(item, &[0], first.len()),
            Some(0..first.len())
        );
        let Item::FnDecl(function) = item else {
            panic!("expected function")
        };
        function.line = 0;
        assert_eq!(function_range(item, &[0], first.len()), None);
    }

    #[test]
    fn invalid_or_stale_token_cancels_the_entire_workspace_edit() {
        let other = "file:///other.prpl";
        let valid = Span { start: 0, end: 2 };
        let edit = |last| {
            checked_changes(
                [
                    PendingEdits {
                        uri: URI,
                        source: SourceLines::new("é"),
                        spans: BTreeSet::from([valid]),
                    },
                    PendingEdits {
                        uri: other,
                        source: SourceLines::new("é é n"),
                        spans: BTreeSet::from([valid, last]),
                    },
                ],
                "é",
                "total",
            )
        };
        for (start, end) in [(4, 5), (3, 4), (5, 3), (3, 8), (6, 7)] {
            assert!(edit(Span { start, end }).is_none(), "{start}..{end}");
        }
        let fixed = edit(Span { start: 3, end: 5 }).unwrap();
        assert_eq!(fixed["changes"][URI][0]["newText"], "total");
        assert_eq!(fixed["changes"][other].as_array().unwrap().len(), 2);
        assert_eq!(
            fixed["changes"][other][1]["range"],
            json!({"start":{"line":0,"character":2},"end":{"line":0,"character":3}})
        );
    }

    #[test]
    fn rename_bounds_wire_coordinates_before_clamping_to_the_last_identifier() {
        assert_eq!(coordinate(&json!(2_147_483_647)), Some(2_147_483_647));
        assert_eq!(coordinate(&json!(2_147_483_648_u64)), None);
        let text = "let n = 1\nprint(n)\nlet m = n";
        assert!(local(text, 2, 2_147_483_648).is_none());
        assert!(local(text, 2, 8).is_some());
    }

    #[test]
    fn invalid_positions_and_unknown_documents_produce_no_workspace_edit() {
        let text = "let n = 1\n";
        let docs = BTreeMap::from([(URI.to_owned(), text.to_owned())]);
        let request = |uri, cursor: Value| workspace_edit(uri, &cursor, "n", "total", &docs);
        let valid = json!({"line":0,"character":4});
        assert!(request("file:///closed.prpl", valid.clone()).is_none());
        for pos in [
            json!({"line":-1,"character":4}),
            json!({"line":0,"character":"4"}),
            json!({"line":u64::MAX,"character":4}),
            json!({"line":0,"character":u64::MAX}),
            json!({"line":1,"character":0}),
            json!({"line":0,"character":3}),
            json!({"line":0,"character":0}),
        ] {
            assert!(request(URI, pos.clone()).is_none(), "{pos}");
        }
        assert_eq!(
            request(URI, valid).unwrap()["changes"][URI]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn malformed_sources_fields_and_non_identifier_tokens_are_not_bindings() {
        assert!(local("let n = 1\nlet =", 0, 4).is_none());
        let field = "let n = 1\nprint(record_value.n)";
        assert!(prpl_syntax::parse(field, URI).diags.is_empty());
        assert!(local(field, 0, 4).is_none());
        let tokens = occurrences(URI, "let n = 42", "42", "=").unwrap();
        assert!(tokens.spans.is_empty());
        assert!(tokens.collisions.is_empty());
        assert!(local("let n = 1\nprint(n)", 0, 4).is_some());
    }

    #[test]
    fn ambiguous_bindings_are_rejected_before_any_global_change() {
        for (text, line, column) in [
            ("let n = 1\nfn read_n(): int { return n }", 0, 4),
            ("print(n)\nlet n = 1", 1, 4),
            ("let n = 1\nlet n = 2\nprint(n)", 0, 4),
            (
                "fn n(): int { return 1 }\nfn g(n: int): int { return n }",
                1,
                5,
            ),
        ] {
            assert!(prpl_syntax::parse(text, URI).diags.is_empty(), "{text}");
            assert!(local(text, line, column).is_none(), "{text}");
        }
        let edit = local("let n = 1\nprint(n)\n// n", 1, 6).unwrap();
        assert_eq!(
            edit["changes"][URI],
            json!([
                {"newText":"total","range":{"start":{"line":0,"character":4},"end":{"line":0,"character":5}}},
                {"newText":"total","range":{"start":{"line":1,"character":6},"end":{"line":1,"character":7}}}
            ])
        );
    }

    #[test]
    fn a_package_rename_needs_one_definition_and_no_capture_in_any_file() {
        let definition = "fn tally(): int { return 1 }";
        let mut docs = BTreeMap::from([(URI.to_owned(), definition.to_owned())]);
        let other = "file:///other.prpl";
        for bad in ["fn", "not a name", ""] {
            assert!(package_function(&docs, "tally", bad).is_none());
        }
        for conflict in [definition, "let tally = 1", "let total = 2", "fn tally("] {
            docs.insert(other.to_owned(), conflict.to_owned());
            assert!(
                package_function(&docs, "tally", "total").is_none(),
                "{conflict}"
            );
        }
        docs.insert(other.to_owned(), "let =".to_owned());
        docs.insert("file:///comments.prpl".to_owned(), "// tally".to_owned());
        let edit = package_function(&docs, "tally", "total").unwrap();
        assert_eq!(edit["changes"].as_object().unwrap().len(), 1);
        assert_eq!(edit["changes"][URI][0]["newText"], "total");
        docs.remove(URI);
        docs.insert(other.to_owned(), "print(tally())".to_owned());
        assert!(package_function(&docs, "tally", "total").is_none());
        docs.insert(URI.to_owned(), definition.to_owned());
        let restored = package_function(&docs, "tally", "total").unwrap();
        assert_eq!(restored["changes"].as_object().unwrap().len(), 2);
        assert_eq!(restored["changes"][other][0]["newText"], "total");
    }
}
