//! Context-aware LSP completion provider (`Task 13.4`):
//! dot-triggered member/method/record-field completions, `@` decorators,
//! `std/*` module members, local variables, types, keywords, and built-ins.

use crate::features::build_completions;
use prpl_check::{CheckResult, RecordSchema, Ty, check_program};
use prpl_syntax::ast::{Expr, ForKind, Item, Pattern, Program, Stmt, TypeExpr};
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
        let prefix = utf8_prefix(line_str, character);
        if let Some(dot_items) = try_dot_completions(uri, text, prefix) {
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

fn utf8_prefix(line: &str, character: usize) -> &str {
    match line.char_indices().nth(character) {
        Some((byte_idx, _)) => &line[..byte_idx],
        None => line,
    }
}

fn try_dot_completions(uri: &str, text: &str, prefix: &str) -> Option<Vec<Value>> {
    let before_word = prefix.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let receiver_part = before_word.strip_suffix('.')?;
    let recv: String = receiver_part
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if recv.is_empty() {
        return Some(common_member_completions());
    }
    if let Some(mod_items) = std_module_member_completions(&recv) {
        return Some(mod_items);
    }
    let parsed = parse(text, uri);
    let checked = check_program(&parsed.program, uri);
    if let Some(schema) = checked.records.get(&recv) {
        return Some(record_field_completions(schema));
    }
    if let Some(ty) = infer_var_type_in_program(&parsed.program, &checked, &recv) {
        return Some(member_completions_for_ty(&ty, &checked));
    }
    Some(common_member_completions())
}

fn infer_var_type_in_program(program: &Program, checked: &CheckResult, name: &str) -> Option<Ty> {
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        if let Some(ty) = infer_var_in_item(inner, checked, name) {
            return Some(ty);
        }
    }
    None
}

fn infer_var_in_item(item: &Item, checked: &CheckResult, name: &str) -> Option<Ty> {
    match item {
        Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(v),
            ty,
            value,
            ..
        }) if v == name => Some(
            ty.as_ref()
                .map_or_else(|| guess_expr_ty(value, checked), type_expr_hint),
        ),
        Item::FnDecl(fd) => {
            for p in &fd.params {
                if let Pattern::Ident(pn) = &p.pat
                    && pn == name
                {
                    return Some(type_expr_hint(&p.ty));
                }
            }
            for stmt in &fd.body.stmts {
                if let Stmt::Let {
                    pat: Pattern::Ident(v),
                    ty,
                    value,
                    ..
                } = stmt
                    && v == name
                {
                    return Some(
                        ty.as_ref()
                            .map_or_else(|| guess_expr_ty(value, checked), type_expr_hint),
                    );
                }
            }
            None
        }
        Item::Stmt(Stmt::Expr {
            expr:
                Expr::For {
                    kind:
                        ForKind::Each {
                            pat: Pattern::Ident(v),
                            ..
                        },
                    ..
                },
            ..
        }) if v == name => checked.records.keys().next().map(|r| Ty::Record(r.clone())),
        _ => None,
    }
}

fn guess_expr_ty(expr: &Expr, checked: &CheckResult) -> Ty {
    match expr {
        Expr::List { .. } | Expr::Range { .. } => Ty::List(Box::new(Ty::Unknown)),
        Expr::Str { .. } => Ty::Text,
        Expr::Int { .. } => Ty::Int,
        Expr::Float { .. } => Ty::Float,
        Expr::Bool { .. } => Ty::Bool,
        Expr::Record { .. } => checked
            .records
            .keys()
            .next()
            .map_or(Ty::Unknown, |k| Ty::Record(k.clone())),
        Expr::Or { left, .. } => guess_expr_ty(left, checked),
        Expr::As { ty, .. } => type_expr_hint(ty),
        _ => Ty::Unknown,
    }
}

fn type_expr_hint(ty: &TypeExpr) -> Ty {
    match ty {
        TypeExpr::Named { path, .. } => match path.last().map(String::as_str) {
            Some("int") => Ty::Int,
            Some("float") => Ty::Float,
            Some("text") => Ty::Text,
            Some("bool") => Ty::Bool,
            Some(other) => Ty::Record(other.to_owned()),
            None => Ty::Unknown,
        },
        TypeExpr::List(inner) | TypeExpr::Array { elem: inner, .. } => {
            Ty::List(Box::new(type_expr_hint(inner)))
        }
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } | TypeExpr::Optional(base) => {
            type_expr_hint(base)
        }
        _ => Ty::Unknown,
    }
}

fn record_field_completions(schema: &RecordSchema) -> Vec<Value> {
    let mut out: Vec<Value> = schema
        .fields
        .iter()
        .map(|f| {
            json!({
                "label": f.name,
                "kind": 5,
                "detail": format!("{}.{}: {:?}", schema.name, f.name, f.ty),
                "documentation": format!("Field `{}` on record `{}`.", f.name, schema.name),
            })
        })
        .collect();
    out.extend(record_method_completions());
    out
}

fn member_completions_for_ty(ty: &Ty, checked: &CheckResult) -> Vec<Value> {
    match ty {
        Ty::Record(name) => checked
            .records
            .get(name)
            .map_or_else(record_method_completions, record_field_completions),
        Ty::List(_) => list_member_completions(),
        Ty::Text => text_member_completions(),
        Ty::Int => int_member_completions(),
        Ty::Float => float_member_completions(),
        _ => common_member_completions(),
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
