//! Local import navigation uses the parser's resolved, unshadowed source ranges.
use crate::complete::source_position;
use prpl_syntax::ast::{ImportAlias, Item, import_name};
use prpl_syntax::{Span, parse};
use serde_json::{Value, json};

pub(super) fn import_path(uri: &str, text: &str, name: &str) -> Option<String> {
    parse(text, uri)
        .program
        .items
        .into_iter()
        .find_map(|item| match item {
            Item::Use { path, alias, .. } if import_name(&path, alias.as_ref()) == name => {
                Some(path)
            }
            _ => None,
        })
}

fn alias_at(uri: &str, text: &str, position: &Value) -> Option<ImportAlias> {
    let line = usize::try_from(position["line"].as_u64()?).ok()?;
    let column = usize::try_from(position["character"].as_u64()?).ok()?;
    let mut lines = text.split_inclusive('\n');
    let start = lines.by_ref().take(line).map(str::len).sum::<usize>();
    let token = crate::features::identifier_span(lines.next()?, column)?;
    let target = Span {
        start: start + token.start,
        end: start + token.end,
    };
    parse(text, uri)
        .program
        .items
        .into_iter()
        .find_map(|item| match item {
            Item::Use {
                alias: Some(local), ..
            } if local.span == target || local.references.contains(&target) => Some(local),
            _ => None,
        })
}

fn range(text: &str, span: Span) -> Option<Value> {
    let start = source_position(text, span.start)?;
    let end = source_position(text, span.end)?;
    Some(json!({"start":start,"end":end}))
}

pub(super) fn definition(uri: &str, text: &str, position: &Value) -> Option<Value> {
    let local = alias_at(uri, text, position)?;
    let range = range(text, local.span)?;
    Some(json!({"uri":uri,"range":range}))
}

pub(super) fn rename(uri: &str, text: &str, position: &Value, name: &str) -> Option<Value> {
    let local = alias_at(uri, text, position)?;
    let changes = edits(uri, text, &local, name).unwrap_or_default();
    Some(json!({"changes":{(uri): changes}}))
}

// Re-resolve the candidate and reject renames that capture a different binding.
fn edits(uri: &str, text: &str, local: &ImportAlias, name: &str) -> Option<Vec<Value>> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let mut spans = local.references.clone();
    spans.push(local.span);
    spans.sort_unstable();
    let mut candidate = String::new();
    let mut last = 0;
    let mut expected = Vec::new();
    let mut changes = Vec::new();
    for span in spans {
        if text.get(span.start..span.end)? != local.name {
            return None;
        }
        candidate.push_str(text.get(last..span.start)?);
        let start = candidate.len();
        candidate.push_str(name);
        let next = Span {
            start,
            end: candidate.len(),
        };
        if span != local.span {
            expected.push(next);
        }
        last = span.end;
        let range = range(text, span)?;
        changes.push(json!({"range":range,"newText":name}));
    }
    candidate.push_str(text.get(last..)?);
    let parsed = parse(&candidate, uri);
    if !parsed.diags.is_empty() {
        return None;
    }
    parsed
        .program
        .items
        .iter()
        .any(|item| {
            matches!(item,Item::Use {alias:Some(alias),..}
        if alias.name==name && alias.references==expected)
        })
        .then_some(changes)
}
