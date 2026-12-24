//! Resolve bindings before combining files. Keep the source tokens available to editors.
use crate::ast::{Item, Pattern, Program, Stmt, import_name};
use crate::link::{AliasMap, ModuleSymbols, Rewriter};
use crate::token::{Span, SyntaxKind, Token};
use prpl_diag::Diagnostic;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct Binding<'a> {
    name: &'a str,
    line: usize,
    span: Span,
    explicit: bool,
}

fn binding<'a>(item: &'a Item, tokens: &[Token]) -> Option<Binding<'a>> {
    let (name, line) = match item {
        Item::Use {
            path,
            line,
            alias,
            path_span,
        } => {
            return Some(Binding {
                name: import_name(path, alias.as_ref()),
                line: *line,
                span: alias.as_ref().map_or(*path_span, |a| a.span),
                explicit: alias.is_some(),
            });
        }
        Item::Export { item, .. } => return binding(item, tokens),
        Item::FnDecl(f) => (&f.name, f.line),
        Item::ExternDecl(f) => (&f.name, f.line),
        Item::TypeDecl(t) => (&t.name, t.line),
        Item::EnumDecl(e) => (&e.name, e.line),
        Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(name),
            line,
            ..
        }) => (name, *line),
        _ => return None,
    };
    let start = tokens.partition_point(|token| token.line < line);
    let span = tokens[start..]
        .iter()
        .take_while(|t| t.line == line)
        .find(|t| t.kind == SyntaxKind::Ident && t.text == *name)?
        .span;
    Some(Binding {
        name,
        line,
        span,
        explicit: false,
    })
}

pub(super) fn resolve(
    program: &mut Program,
    tokens: &[Token],
    type_qualifiers: Vec<(String, Span)>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if !program
        .items
        .iter()
        .any(|item| matches!(item, Item::Use { alias: Some(_), .. }))
    {
        return;
    }
    let mut aliases = AliasMap::new();
    let mut hidden = BTreeMap::new();
    let mut seen = BTreeMap::new();
    for item in &program.items {
        let Some(current) = binding(item, tokens) else {
            continue;
        };
        if let Some(first) = seen.insert(current.name, current)
            && (first.explicit || current.explicit)
        {
            for (here, other) in [(first, current), (current, first)] {
                diags.push(
                    prpl_diag::symbols::alias_collision(file, here.line, here.name, other.line)
                        .with_span(Some(here.span)),
                );
            }
        }
        if let Item::Use {
            path,
            alias: Some(alias),
            ..
        } = item
        {
            let symbols = if let Some(module) = path.strip_prefix("std/") {
                hidden.insert(module.to_owned(), alias.name.clone());
                ModuleSymbols::receiver(module)
            } else {
                ModuleSymbols::default()
            };
            aliases.insert(alias.name.clone(), symbols);
        }
    }
    hidden.retain(|name, _| !seen.contains_key(name.as_str()));
    aliases.extend(
        hidden
            .keys()
            .map(|name| (name.clone(), ModuleSymbols::default())),
    );
    if !diags.is_empty() {
        return;
    }
    let mut refs = resolve_references(program, &aliases, type_qualifiers);
    for (name, replacement) in hidden {
        for span in refs.remove(&name).unwrap_or_default() {
            let line = tokens.partition_point(|token| token.span.start < span.start);
            if let Some(token) = tokens.get(line) {
                diags.push(
                    prpl_diag::symbols::renamed_import(file, token.line, &name, &replacement)
                        .with_span(Some(span)),
                );
            }
        }
    }
}

fn resolve_references(
    program: &mut Program,
    aliases: &AliasMap,
    types: Vec<(String, Span)>,
) -> BTreeMap<String, Vec<Span>> {
    let references = std::cell::RefCell::new(BTreeMap::new());
    let local = ModuleSymbols::default();
    let mut resolver = Rewriter::new(&local, aliases);
    resolver.track(&references);
    for item in &mut program.items {
        resolver.item(item);
    }
    let mut refs = references.into_inner();
    for (name, span) in types {
        refs.entry(name).or_default().push(span);
    }
    for item in &mut program.items {
        if let Item::Use {
            alias: Some(alias), ..
        } = item
        {
            alias.references = refs.remove(&alias.name).unwrap_or_default();
            alias.references.sort_unstable();
            alias.references.dedup();
        }
    }
    refs
}
