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
    if let Some(text) = docs.get(uri)
        && let Some(line_str) = text.lines().nth(line)
    {
        let prefix = &line_str[..crate::features::byte_offset(line_str, character)];
        if let Some(dot_items) = try_dot_completions(uri, text, line, prefix) {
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
    let mut items = build_completions(docs);
    for ty in [
        "int", "float", "text", "bool", "void", "Data", "Ring", "Board",
    ] {
        items.push(json!({ "label": ty, "kind": 7, "detail": "PRPL core type" }));
    }
    if let Some(text) = docs.get(uri) {
        append_local_var_completions(uri, text, &mut items);
    }
    items
}

fn try_dot_completions(uri: &str, text: &str, line: usize, prefix: &str) -> Option<Vec<Value>> {
    let access = prefix.trim_end_matches(is_identifier_char);
    let receiver = access.strip_suffix('.')?;
    let name = receiver
        .rsplit(|c| !is_identifier_char(c))
        .next()
        .unwrap_or("");
    // Complete a partially written field so the normal checker can infer its receiver.
    let mut field = "__prpl_completion".to_owned();
    while text.contains(&field) {
        field.push('_');
    }
    let start = text
        .split_inclusive('\n')
        .take(line)
        .map(str::len)
        .sum::<usize>()
        + access.len();
    let mut query = text.to_owned();
    let tail = &text[start..];
    let end = start + tail.len() - tail.trim_start_matches(is_identifier_char).len();
    query.replace_range(start..end, &field);
    let program = parse(&query, uri).program;
    let ty = field_receiver_type(&program, uri, &field);
    match ty {
        None | Some(SoundTy::Unknown) => {
            Some(std_module_member_completions(name).unwrap_or_else(common_member_completions))
        }
        Some(ty) => Some(member_completions(&ty)),
    }
}

fn is_identifier_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn member_completions(ty: &SoundTy) -> Vec<Value> {
    match ty {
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

fn std_module_member_completions(module: &str) -> Option<Vec<Value>> {
    let members = prpl_stdlib::std_module_members(module);
    if members.is_empty() {
        return None;
    }
    Some(
        members
            .iter()
            .map(|m| {
                json!({
                    "label": m.name,
                    "kind": 3,
                    "detail": format!("std/{module}: {}", m.signature),
                    "documentation": m.doc,
                })
            })
            .collect(),
    )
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

fn append_local_var_completions(uri: &str, text: &str, items: &mut Vec<Value>) {
    let parsed = parse(text, uri);
    let mut seen = BTreeSet::new();
    let mut push_pat = |pat: &Pattern, out: &mut Vec<Value>| {
        if let Pattern::Ident(name) = pat
            && name != "_"
            && seen.insert(name.clone())
        {
            out.push(json!({ "label": name, "kind": 6, "detail": "local variable" }));
        }
    };
    for item in &parsed.program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::Stmt(Stmt::Let { pat, .. }) => push_pat(pat, items),
            Item::FnDecl(fd) => {
                for p in &fd.params {
                    push_pat(&p.pat, items);
                }
                for stmt in &fd.body.stmts {
                    if let Stmt::Let { pat, .. } = stmt {
                        push_pat(pat, items);
                    }
                }
            }
            _ => {}
        }
    }
}
