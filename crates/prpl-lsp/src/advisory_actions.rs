//! Functional LSP `CodeAction` quick-fix builders for `ADV001-ADV004` advisories.

use crate::advisory::AdvisoryItem;
use prpl_constants::graph::{
    ADV_CODE_COMPLEXITY_BUDGET, ADV_CODE_DEAD_EXPORT, ADV_CODE_JOIN_CANDIDATE,
    ADV_CODE_SPLIT_CANDIDATE,
};
use serde_json::{Value, json};
use std::fmt::Write as _;

/// Build LSP `CodeAction` quick-fixes for `ADV001-ADV004` diagnostics overlapping `range`.
#[must_use]
pub fn build_code_actions_for_source(
    uri: &str,
    source: Option<&str>,
    items: &[AdvisoryItem],
    range: &Value,
) -> Vec<Value> {
    let start_line = range["start"]["line"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0);
    let end_line = range["end"]["line"]
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(usize::MAX);

    let mut actions = Vec::new();
    for item in items {
        if item.line < start_line || item.line > end_line {
            continue;
        }
        if let Some((title, edit)) = build_single_action(item, source) {
            actions.push(json!({
                "title": title,
                "kind": "quickfix",
                "edit": {
                    "changes": {
                        uri: [edit]
                    }
                }
            }));
        }
    }
    actions
}

fn build_single_action(item: &AdvisoryItem, source: Option<&str>) -> Option<(String, Value)> {
    match item.code.as_str() {
        ADV_CODE_SPLIT_CANDIDATE => {
            let title = format!(
                "PRPL Advisory (ADV001): Extract helper from `{}`",
                item.symbol
            );
            Some((title, build_split_helper_edit(item, source)))
        }
        ADV_CODE_JOIN_CANDIDATE => {
            let title = format!(
                "PRPL Advisory (ADV002): Consolidate tiny helpers near `{}`",
                item.symbol
            );
            Some((title, build_join_helper_edit(item, source)))
        }
        ADV_CODE_DEAD_EXPORT => {
            let title = format!(
                "PRPL Advisory (ADV003): Prefix unused helper `_{}`",
                item.symbol
            );
            Some((title, build_prefix_unused_edit(item, source)))
        }
        ADV_CODE_COMPLEXITY_BUDGET => {
            let title = format!(
                "PRPL Advisory (ADV004): Group `{}` parameters/branches",
                item.symbol
            );
            Some((title, build_complexity_group_edit(item, source)))
        }
        _ => None,
    }
}

fn line_at(source: Option<&str>, line: usize) -> Option<&str> {
    source.and_then(|src| src.lines().nth(line))
}

fn leading_indent(line_text: Option<&str>) -> &str {
    let Some(text) = line_text else {
        return "";
    };
    let count = text
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    &text[..count]
}

fn parse_line_params(source: Option<&str>, line: usize) -> Vec<(String, String)> {
    let Some(text) = line_at(source, line) else {
        return Vec::new();
    };
    let Some(open) = text.find('(') else {
        return Vec::new();
    };
    let Some(close_rel) = text[open + 1..].find(')') else {
        return Vec::new();
    };
    let raw = text[open + 1..open + 1 + close_rel].trim();
    if raw.is_empty() {
        return Vec::new();
    }
    raw.split(',')
        .filter_map(|part| {
            let mut segs = part.splitn(2, ':');
            let name = segs.next()?.trim();
            if name.is_empty() {
                return None;
            }
            let ty = segs.next().map_or("any", str::trim);
            let ty = if ty.is_empty() { "any" } else { ty };
            Some((name.to_owned(), ty.to_owned()))
        })
        .collect()
}

fn format_param_list(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(name, ty)| format!("{name}: {ty}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_arg_list(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn to_pascal_case(ident: &str) -> String {
    let mut out = String::with_capacity(ident.len());
    for part in ident.split('_') {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() {
        "Params".to_owned()
    } else {
        out
    }
}

fn find_fn_ident_range(source: Option<&str>, line: usize, symbol: &str) -> (usize, usize) {
    if let Some(text) = line_at(source, line) {
        let needle = format!("fn {symbol}");
        let mut search_from = 0usize;
        while let Some(rel) = text[search_from..].find(&needle) {
            let fn_pos = search_from + rel;
            let sym_start = fn_pos + 3;
            let sym_end = sym_start + symbol.len();
            let boundary_ok = text
                .as_bytes()
                .get(sym_end)
                .is_none_or(|b| !(b.is_ascii_alphanumeric() || *b == b'_'));
            if boundary_ok {
                return (sym_start, sym_end);
            }
            search_from = sym_end;
        }
    }
    (3, 3 + symbol.len())
}

fn insert_edit(line: usize, new_text: &str) -> Value {
    json!({
        "range": {
            "start": { "line": line, "character": 0 },
            "end": { "line": line, "character": 0 }
        },
        "newText": new_text
    })
}

fn build_split_helper_edit(item: &AdvisoryItem, source: Option<&str>) -> Value {
    let indent = leading_indent(line_at(source, item.line));
    let params = parse_line_params(source, item.line);
    let sig_params = format_param_list(&params);
    let new_text = format!(
        "{indent}fn {}_helper({sig_params}) {{\n{indent}    return\n{indent}}}\n\n",
        item.symbol
    );
    insert_edit(item.line, &new_text)
}

fn build_join_helper_edit(item: &AdvisoryItem, source: Option<&str>) -> Value {
    let indent = leading_indent(line_at(source, item.line));
    let params = parse_line_params(source, item.line);
    let sig_params = format_param_list(&params);
    let call_args = format_arg_list(&params);
    let new_text = format!(
        "{indent}fn {}_consolidated({sig_params}) {{\n{indent}    return {}({call_args})\n{indent}}}\n\n",
        item.symbol, item.symbol
    );
    insert_edit(item.line, &new_text)
}

fn build_prefix_unused_edit(item: &AdvisoryItem, source: Option<&str>) -> Value {
    let (start_col, end_col) = find_fn_ident_range(source, item.line, &item.symbol);
    json!({
        "range": {
            "start": { "line": item.line, "character": start_col },
            "end": { "line": item.line, "character": end_col }
        },
        "newText": format!("_{}", item.symbol)
    })
}

fn build_complexity_group_edit(item: &AdvisoryItem, source: Option<&str>) -> Value {
    let indent = leading_indent(line_at(source, item.line));
    let params = parse_line_params(source, item.line);
    let new_text = if params.is_empty() {
        format!(
            "{indent}fn {}_branch() {{\n{indent}    return\n{indent}}}\n\n",
            item.symbol
        )
    } else {
        let type_name = format!("{}Input", to_pascal_case(&item.symbol));
        let mut body = format!("{indent}type {type_name} = {{\n");
        for (name, ty) in &params {
            let _ = writeln!(body, "{indent}    {name}: {ty}");
        }
        let _ = write!(body, "{indent}}}\n\n");
        body
    };
    insert_edit(item.line, &new_text)
}
