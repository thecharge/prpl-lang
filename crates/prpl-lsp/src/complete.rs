//! Context-aware LSP completion provider (`Task 13.4`):
//! dot-triggered member/method/record-field completions, `@` decorators,
//! `std/*` module members, local variables, types, keywords, and built-ins.

use crate::features::build_completions;
use prpl_check::{SoundTy, describe_sound_ty, field_receiver_type};
use prpl_syntax::ast::{Item, Pattern, Stmt};
use prpl_syntax::parse;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Build context-aware completion items at `(uri, line, character)`.
pub fn build_completions_at(
    docs: &BTreeMap<String, String>,
    uri: &str,
    line: usize,
    character: usize,
) -> Vec<Value> {
    build_in_package(
        docs,
        uri,
        line,
        character,
        &crate::spelling::Workspace::default(),
    )
}

pub(crate) fn build_in_package(
    docs: &BTreeMap<String, String>,
    uri: &str,
    line: usize,
    character: usize,
    workspace: &crate::spelling::Workspace,
) -> Vec<Value> {
    if let Some(text) = docs.get(uri)
        && let Some(line_str) = text.lines().nth(line)
    {
        let prefix = &line_str[..crate::features::byte_offset(line_str, character)];
        if let Some(dot_items) =
            try_dot_completions(uri, text, line, prefix, || workspace.scope(docs, uri))
        {
            return dot_items;
        }
        if prefix.trim_end().ends_with('@')
            || prefix
                .rsplit(|c: char| c.is_whitespace() || c == '(' || c == '{')
                .next()
                .is_some_and(|w| w.starts_with('@'))
        {
            return decorator_completions();
        }
    }
    let mut items = build_completions(&workspace.symbols(docs, uri));
    for doc in prpl_constants::types::PRIMITIVE_TYPE_DOCS {
        items.push(json!({
            "label": doc.name,
            "kind": 7,
            "detail": format!("{} — {}", doc.category, doc.layout)
        }));
    }
    for container in ["Ring", "Board", "Map", "Set", "Buf", "Once", "Pool", "void"] {
        items.push(json!({ "label": container, "kind": 7, "detail": "PRPL core container/type" }));
    }
    if let Some(text) = docs.get(uri) {
        append_local_var_completions(uri, text, line + 1, &mut items);
    }
    items
}

fn try_dot_completions(
    uri: &str,
    text: &str,
    line: usize,
    prefix: &str,
    scope: impl FnOnce() -> crate::project::Scope,
) -> Option<Vec<Value>> {
    let access = prefix.trim_end_matches(is_identifier_char);
    let receiver = access.strip_suffix('.')?;
    if let Some(items) = registry_members(uri, text, receiver) {
        return Some(items);
    }
    let name = receiver
        .rsplit(|c| !is_identifier_char(c))
        .next()
        .unwrap_or("");
    if name == "board"
        && let Some(board_items) = crate::board_lsp::board_dot_completions(uri)
    {
        return Some(board_items);
    }
    // Complete a partially written field so the normal checker can infer its receiver.
    let start = text
        .split_inclusive('\n')
        .take(line)
        .map(str::len)
        .sum::<usize>()
        + access.len();
    let tail = &text[start..];
    let end = start + tail.len() - tail.trim_start_matches(is_identifier_char).len();
    let scope = scope();
    let imported = crate::imports::import_path(uri, text, name);
    let exports = imported
        .as_deref()
        .map(|path| scope.exports(path))
        .unwrap_or_default();
    if !exports.is_empty() {
        return Some(
            exports
                .iter()
                .filter_map(crate::features::item_symbol_info)
                .map(|(label, kind, _)| json!({"label": label, "kind": kind.completion}))
                .collect(),
        );
    }
    let ty = receiver_at(uri, text, start..end, "", scope);
    match ty {
        None | Some(SoundTy::Unknown) => {
            let module = imported
                .as_deref()
                .and_then(|path| path.strip_prefix("std/"))
                .unwrap_or(name);
            Some(std_module_member_completions(module).unwrap_or_else(common_member_completions))
        }
        Some(ty) => Some(member_completions(&ty)),
    }
}

fn receiver_at(
    uri: &str,
    text: &str,
    range: std::ops::Range<usize>,
    prefix: &str,
    scope: crate::project::Scope,
) -> Option<SoundTy> {
    let mut field = "__prpl_completion".to_owned();
    while text.contains(&field) {
        field.push('_');
    }
    let mut query = text.to_owned();
    query.replace_range(range, &format!("{prefix}{field}"));
    let mut program = parse(&query, uri).program;
    scope.link(&mut program);
    field_receiver_type(&program, uri, &field)
}

/// Return the source key used to create a projected field in this buffer.
pub(crate) fn projected_definition(
    uri: &str,
    text: &str,
    position: &Value,
    scope: impl FnOnce() -> crate::project::Scope,
) -> Option<Value> {
    let line = usize::try_from(position["line"].as_u64()?).ok()?;
    let ch = usize::try_from(position["character"].as_u64()?).ok()?;
    let target = text.lines().nth(line)?;
    let field = crate::features::identifier_span(target, ch)?;
    if !target[..field.start].trim_end().ends_with('.') {
        return None;
    }
    let start = text
        .split_inclusive('\n')
        .take(line)
        .map(str::len)
        .sum::<usize>();
    let token = start + field.start..start + field.end;
    let SoundTy::Indexed { projection, .. } = receiver_at(uri, text, token.clone(), "", scope())?
    else {
        return None;
    };
    let span = projection.origin(&target[field])?;
    if span.end > token.start || span.start >= span.end {
        return None;
    }
    let start = source_position(text, span.start)?;
    let end = source_position(text, span.end)?;
    Some(json!({"uri":uri,"range":{"start":start, "end":end}}))
}

pub(crate) fn source_position(text: &str, offset: usize) -> Option<Value> {
    let prefix = text.get(..offset)?;
    let row = prefix.bytes().filter(|b| *b == b'\n').count();
    let col = prefix.rsplit('\n').next()?.encode_utf16().count();
    Some(json!({"line":row,"character":col}))
}

/// Return a semantic hover at a value use, with the original UTF-16 source range.
pub(crate) fn value_hover(
    uri: &str,
    text: &str,
    line: usize,
    character: usize,
    scope: crate::project::Scope,
) -> Option<Value> {
    let target = text.lines().nth(line)?;
    let span = crate::features::identifier_span(target, character)?;
    let offset = text
        .split_inclusive('\n')
        .take(line)
        .map(str::len)
        .sum::<usize>()
        + span.end;
    let ty = receiver_at(uri, text, offset..offset, ".", scope)?;
    if ty == SoundTy::Unknown {
        return None;
    }
    let name = &target[span.clone()];
    Some(json!({
        "contents": { "kind": "markdown", "value": format!("```prpl\n{name}: {}\n```", describe_sound_ty(&ty)) },
        "range": {
            "start": {"line": line, "character": target[..span.start].encode_utf16().count()},
            "end": {"line": line, "character": target[..span.end].encode_utf16().count()}
        }
    }))
}

fn is_identifier_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn member_completions(ty: &SoundTy) -> Vec<Value> {
    match ty {
        SoundTy::Indexed {
            fields,
            optional,
            projection,
            ..
        } => {
            let mut items: Vec<_> = fields.iter().map(|(name, ty)| {
                let prefix = if projection.frozen(Some(name)) { "readonly " } else { "" };
                let opt = if optional.contains(name) { "?" } else { "" };
                json!({"label": name, "kind": 5, "detail": format!("{prefix}{name}{opt}: {}", describe_sound_ty(ty))})
            }).collect();
            items.extend(record_method_completions());
            items
        }
        SoundTy::Record { fields, .. } => {
            let mut items: Vec<_> = fields.iter().map(|(name, ty)| {
                json!({"label": name, "kind": 5, "detail": format!("{name}: {}", describe_sound_ty(ty))})
            }).collect();
            items.extend(record_method_completions());
            items
        }
        SoundTy::AppliedRecord(record, _) => member_completions(record),
        SoundTy::Union(members) => {
            let mut sets = members.iter().map(member_completions);
            let mut shared = sets.next().unwrap_or_default();
            for items in sets {
                shared.retain(|item| items.contains(item));
            }
            shared
        }
        SoundTy::List(_) | SoundTy::Array(..) => list_member_completions(),
        SoundTy::Text => text_member_completions(),
        SoundTy::Bool => to_catalog_items(prpl_stdlib::core_type_members("bool")),
        SoundTy::Int(..) => int_member_completions(),
        SoundTy::Float(_) => float_member_completions(),
        _ => Vec::new(),
    }
}

fn to_catalog_items(entries: &[prpl_stdlib::TypeMemberSpec]) -> Vec<Value> {
    entries
        .iter()
        .map(|m| {
            let kind = if m.is_method { 2u32 } else { 5u32 };
            json!({
                "label": m.name,
                "kind": kind,
                "detail": m.signature,
                "documentation": m.doc,
            })
        })
        .collect()
}

fn list_member_completions() -> Vec<Value> {
    to_catalog_items(prpl_stdlib::core_type_members("list"))
}

fn text_member_completions() -> Vec<Value> {
    to_catalog_items(prpl_stdlib::core_type_members("text"))
}

fn int_member_completions() -> Vec<Value> {
    to_catalog_items(prpl_stdlib::core_type_members("int"))
}

fn float_member_completions() -> Vec<Value> {
    to_catalog_items(prpl_stdlib::core_type_members("float"))
}

fn record_method_completions() -> Vec<Value> {
    to_catalog_items(prpl_stdlib::core_type_members("record"))
}

fn common_member_completions() -> Vec<Value> {
    let mut items = list_member_completions();
    items.extend(text_member_completions());
    items.extend(record_method_completions());
    items
}

fn registry_members(uri: &str, text: &str, receiver: &str) -> Option<Vec<Value>> {
    use prpl_stdlib::iso::registry::{COUNTRIES, CURRENCIES};
    let (base, kind) = receiver.rsplit_once('.')?;
    if !matches!(kind, "CountryCode" | "CurrencyCode") {
        return None;
    }
    let local = base.rsplit(|c| !is_identifier_char(c)).next()?;
    if crate::imports::import_path(uri, text, local)?.as_str() != "std/iso" {
        return None;
    }
    let member = |code: &str, name: &str, number: &str| json!({"label": code, "kind": 20, "detail": format!("{name} ({number})")});
    Some(if kind == "CountryCode" {
        COUNTRIES
            .iter()
            .map(|r| member(r.code.as_str(), r.name, r.numeric))
            .collect()
    } else {
        CURRENCIES
            .iter()
            .map(|r| member(r.code.as_str(), r.name, r.numeric))
            .collect()
    })
}

fn std_module_member_completions(module: &str) -> Option<Vec<Value>> {
    let members = prpl_stdlib::std_module_members(module);
    if members.is_empty() {
        return None;
    }
    let mut items: Vec<_> = members
        .iter()
        .map(|m| {
            json!({
                "label": m.name,
                "kind": 3,
                "detail": format!("std/{module}: {}", m.signature),
                "documentation": m.doc,
            })
        })
        .collect();
    if module == "iso" {
        for label in ["CountryCode", "CurrencyCode"] {
            items.push(json!({"label":label, "kind":13, "detail":format!("iso.{label}")}));
        }
    }
    Some(items)
}

fn decorator_completions() -> Vec<Value> {
    prpl_stdlib::CANONICAL_DECORATORS
        .iter()
        .map(|d| {
            json!({
                "label": d.name,
                "kind": 14,
                "detail": d.doc,
            })
        })
        .collect()
}

fn append_local_var_completions(uri: &str, text: &str, cursor: usize, items: &mut Vec<Value>) {
    let parsed = parse(text, uri);
    let mut seen = BTreeSet::new();
    let mut push_pat = |pat: &Pattern, out: &mut Vec<Value>| {
        for name in prpl_pkg::loader::pattern_names(pat) {
            if name == "_" || !seen.insert(name.clone()) {
                continue;
            }
            out.push(json!({ "label": name, "kind": 6, "detail": "local variable" }));
        }
    };
    for item in &parsed.program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::Stmt(Stmt::Let { pat, line, .. }) if *line <= cursor => push_pat(pat, items),
            Item::FnDecl(fd) if (fd.line..=fd.end_line).contains(&cursor) => {
                for p in &fd.params {
                    push_pat(&p.pat, items);
                }
                for stmt in &fd.body.stmts {
                    if let Stmt::Let { pat, line, .. } = stmt
                        && *line <= cursor
                    {
                        push_pat(pat, items);
                    }
                }
            }
            Item::Stmt(
                Stmt::Let { .. }
                | Stmt::Assign { .. }
                | Stmt::If { .. }
                | Stmt::Return { .. }
                | Stmt::Yield { .. }
                | Stmt::Defer { .. }
                | Stmt::Exit { .. }
                | Stmt::Skip { .. }
                | Stmt::Stop { .. }
                | Stmt::Expr { .. },
            )
            | Item::FnDecl(_)
            | Item::Use { .. }
            | Item::Export { .. }
            | Item::TypeDecl(_)
            | Item::EnumDecl(_)
            | Item::ExternDecl(_)
            | Item::TestDecl(_)
            | Item::ProveDecl(_) => {}
        }
    }
}
