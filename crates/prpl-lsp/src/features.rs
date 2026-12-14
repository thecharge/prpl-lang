//! LSP feature implementations (`Task 9.1`, `B-TOOL-1`):
//! diagnostics, completion, `kb.json`-backed hover, go-to-definition,
//! document outline, quick fixes, cross-file rename, and canonical formatting.

use prpl_check::{
    ClusterConfig, check_compliance_and_security_at_level, check_level_gates,
    check_memory_boundaries, check_program, check_soundness_passes,
};
use prpl_diag::{Diagnostic, Severity};
use prpl_pkg::ComplianceConfig;
use prpl_stdlib::{BUILTINS, STD_MODULES};
use prpl_syntax::ast::Item;
use prpl_syntax::{format_source, parse};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Loaded `kb.json` hover entry.
#[derive(Debug, Clone)]
pub struct KbHoverDoc {
    /// Entry title/symbol.
    pub title: String,
    /// Plain-English summary.
    pub summary: String,
}

/// Parse `docs/kb.json` (both book `{ pages: [...] }` and flat array formats) into hover docs.
pub fn parse_kb_json(raw: &str) -> Vec<KbHoverDoc> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(|v| {
                let title = v.get("title")?.as_str()?.to_owned();
                let summary = v.get("summary")?.as_str()?.to_owned();
                Some(KbHoverDoc { title, summary })
            })
            .collect();
    }
    if let Some(pages) = val.get("pages").and_then(Value::as_array) {
        return pages
            .iter()
            .filter_map(|v| {
                let title = v.get("title")?.as_str()?.to_owned();
                let prose = v.get("prose").and_then(Value::as_str).unwrap_or("");
                let recipe = v.get("recipe").and_then(Value::as_str).unwrap_or("");
                let summary = if recipe.is_empty() {
                    prose.to_owned()
                } else {
                    format!("{prose}\n\n```prpl\n{recipe}\n```")
                };
                Some(KbHoverDoc { title, summary })
            })
            .collect();
    }
    Vec::new()
}

/// Run parser + full static checker at default level 2.
pub fn analyze_document(uri: &str, text: &str) -> (Vec<Diagnostic>, Vec<Value>) {
    analyze_document_at_level(uri, text, 2)
}

/// Run parser + full static checker (`check_program`, soundness, level gates, compliance, memory)
/// and return PRPL diagnostics + LSP diagnostic JSON array.
pub fn analyze_document_at_level(
    uri: &str,
    text: &str,
    level: u8,
) -> (Vec<Diagnostic>, Vec<Value>) {
    let parsed = parse(text, uri);
    let mut diags = parsed.diags;
    if diags.is_empty() {
        diags.extend(check_program(&parsed.program, uri).diags);
        diags.extend(check_soundness_passes(&parsed.program, uri));
        diags.extend(check_level_gates(&parsed.program, level, uri));
        let (_, sec) = check_compliance_and_security_at_level(
            &parsed.program,
            &ComplianceConfig::default(),
            level,
            uri,
        );
        diags.extend(sec);
        let mem = check_memory_boundaries(
            &parsed.program,
            &ClusterConfig::default(),
            &BTreeMap::new(),
            uri,
        );
        diags.extend(mem.diags);
    }
    let spell = prpl_spell::SpellChecker::new(prpl_spell::SpellConfig::default());
    for issue in spell.check_prpl(uri, text) {
        diags.push(issue.to_diagnostic());
    }
    let lines: Vec<_> = text.lines().collect();
    let lsp_diags = diags
        .iter()
        .map(|d| {
            let line = d.line.saturating_sub(1);
            let sev = match d.severity {
                Severity::Error | Severity::Fault => 1,
                Severity::Warning => 2,
            };
            json!({
                "range": {
                    "start": { "line": line, "character": 0 },
                    "end": { "line": line, "character": lines.get(line).map_or(0, |s| s.encode_utf16().count()) }
                },
                "severity": sev,
                "code": d.code,
                "source": "prpl",
                "message": format!("{}: {} ({})", d.message, d.why, d.fix)
            })
        })
        .collect();
    (diags, lsp_diags)
}

/// Build completion items from keywords, built-ins, `std/*` modules, and workspace symbols.
pub fn build_completions(docs: &BTreeMap<String, String>) -> Vec<Value> {
    let mut items = Vec::new();
    for kw in prpl_constants::LSP_COMPLETION_KEYWORDS {
        items.push(json!({ "label": kw, "kind": prpl_constants::LSP_KIND_KEYWORD }));
    }
    for b in BUILTINS {
        items.push(json!({
            "label": b.name,
            "kind": 3,
            "detail": format!("builtin {}", b.signature)
        }));
    }
    for m in STD_MODULES {
        items.push(json!({
            "label": m.path,
            "kind": 9,
            "detail": if m.effectful {
                format!("effectful ({})", m.capability.unwrap_or("runtime"))
            } else {
                "pure stdlib module".to_owned()
            }
        }));
    }
    for (uri, text) in docs {
        let parsed = parse(text, uri);
        for item in &parsed.program.items {
            if let Some((name, kind, _)) = item_symbol_info(item) {
                items.push(json!({ "label": name, "kind": kind }));
            }
        }
    }
    items
}

/// Convert a UTF-16 LSP column to a UTF-8 byte boundary on this line.
pub(crate) fn byte_offset(text: &str, column: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        units += ch.len_utf16();
        if units > column {
            return byte;
        }
    }
    text.len()
}

/// Extract the identifier under `(line, character)` (0-based LSP coordinates).
pub fn word_at_position(text: &str, line: usize, character: usize) -> Option<String> {
    let target = text.lines().nth(line)?;
    let bytes = target.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let pos = byte_offset(target, character).min(bytes.len().saturating_sub(1));
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    if !is_ident(bytes[pos]) {
        return None;
    }
    let mut start = pos;
    while start > 0 && is_ident(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = pos + 1;
    while end < bytes.len() && is_ident(bytes[end]) {
        end += 1;
    }
    Some(target[start..end].to_owned())
}

/// Compute `kb.json` + built-in + workspace hover markdown for `word`.
pub fn build_hover(
    word: &str,
    docs: &BTreeMap<String, String>,
    kb: &[KbHoverDoc],
) -> Option<Value> {
    if let Some(b) = BUILTINS.iter().find(|b| b.name == word) {
        return Some(json!({
            "contents": {
                "kind": "markdown",
                "value": format!("```prpl\n{}: {}\n```\nBuilt-in function.", b.name, b.signature)
            }
        }));
    }
    if let Some(doc) = kb.iter().find(|k| {
        k.title.to_lowercase().contains(&word.to_lowercase())
            || k.summary.to_lowercase().contains(&word.to_lowercase())
    }) {
        return Some(json!({
            "contents": {
                "kind": "markdown",
                "value": format!("**{}**\n\n{}", doc.title, doc.summary)
            }
        }));
    }
    for (uri, text) in docs {
        let parsed = parse(text, uri);
        for item in &parsed.program.items {
            if let Some((name, _, line)) = item_symbol_info(item)
                && name == word
            {
                return Some(json!({
                    "contents": {
                        "kind": "markdown",
                        "value": format!("Defined symbol `{name}` at `{uri}:{line}`.")
                    }
                }));
            }
        }
    }
    None
}

/// Find go-to-definition location across all open workspace documents.
pub fn find_definition(word: &str, docs: &BTreeMap<String, String>) -> Option<Value> {
    for (uri, text) in docs {
        let parsed = parse(text, uri);
        for item in &parsed.program.items {
            if let Some((name, _, line)) = item_symbol_info(item)
                && name == word
            {
                let l0 = line.saturating_sub(1);
                return Some(json!({
                    "uri": uri,
                    "range": {
                        "start": { "line": l0, "character": 0 },
                        "end": { "line": l0, "character": name.len() }
                    }
                }));
            }
        }
    }
    None
}

/// Build document symbol outline (`textDocument/documentSymbol`).
pub fn build_document_symbols(uri: &str, text: &str) -> Vec<Value> {
    let parsed = parse(text, uri);
    parsed
        .program
        .items
        .iter()
        .filter_map(|item| {
            let (name, kind, line) = item_symbol_info(item)?;
            let l0 = line.saturating_sub(1);
            Some(json!({
                "name": name,
                "kind": kind,
                "range": {
                    "start": { "line": l0, "character": 0 },
                    "end": { "line": l0, "character": name.len() }
                },
                "selectionRange": {
                    "start": { "line": l0, "character": 0 },
                    "end": { "line": l0, "character": name.len() }
                }
            }))
        })
        .collect()
}

/// Build quick-fix `CodeAction` items directly from diagnostic patches and spelling issues.
pub fn build_code_actions(uri: &str, diags: &[Diagnostic]) -> Vec<Value> {
    build_code_actions_with_source(uri, diags, None)
}

/// Build quick-fix `CodeAction` items from diagnostic patches plus exact-range spelling quick-fixes.
pub fn build_code_actions_with_source(
    uri: &str,
    diags: &[Diagnostic],
    source: Option<&str>,
) -> Vec<Value> {
    let mut actions = Vec::new();
    for d in diags {
        if d.patch.is_empty() {
            continue;
        }
        let edits: Vec<Value> = d
            .patch
            .iter()
            .map(|p| {
                let l0 = p.line.saturating_sub(1);
                json!({
                    "range": {
                        "start": { "line": l0, "character": 0 },
                        "end": { "line": l0, "character": 200 }
                    },
                    "newText": p.replace
                })
            })
            .collect();
        actions.push(json!({
            "title": format!("PRPL Fix ({}): {}", d.code, d.fix),
            "kind": "quickfix",
            "edit": { "changes": { uri: edits } }
        }));
    }
    if let Some(src) = source {
        let spell = prpl_spell::SpellChecker::new(prpl_spell::SpellConfig::default());
        for issue in spell.check_prpl(uri, src) {
            if let Some(suggestion) = issue.suggestions.first() {
                let l0 = issue.line.saturating_sub(1);
                let c0 = issue.column.saturating_sub(1);
                let c1 = c0 + issue.word.len();
                actions.push(json!({
                    "title": format!("PRPL Spell (W010): Replace '{}' with '{}'", issue.word, suggestion),
                    "kind": "quickfix",
                    "edit": {
                        "changes": {
                            uri: [{
                                "range": {
                                    "start": { "line": l0, "character": c0 },
                                    "end": { "line": l0, "character": c1 }
                                },
                                "newText": suggestion
                            }]
                        }
                    }
                }));
            }
        }
    }
    actions
}

/// Build cross-file rename `WorkspaceEdit` across all open documents.
pub fn build_cross_file_rename(
    old_name: &str,
    new_name: &str,
    docs: &BTreeMap<String, String>,
) -> Value {
    let mut changes = serde_json::Map::new();
    for (uri, text) in docs {
        let mut edits = Vec::new();
        for (line_idx, line) in text.lines().enumerate() {
            let mut offset = 0usize;
            while let Some(rel) = line[offset..].find(old_name) {
                let start = offset + rel;
                let end = start + old_name.len();
                let left_ok = start == 0 || !is_ident_char(line.as_bytes()[start - 1]);
                let right_ok = end == line.len() || !is_ident_char(line.as_bytes()[end]);
                if left_ok && right_ok {
                    edits.push(json!({
                        "range": {
                            "start": { "line": line_idx, "character": start },
                            "end": { "line": line_idx, "character": end }
                        },
                        "newText": new_name
                    }));
                }
                offset = end;
            }
        }
        if !edits.is_empty() {
            changes.insert(uri.clone(), Value::Array(edits));
        }
    }
    json!({ "changes": Value::Object(changes) })
}

/// Build full-document canonical formatting edit (`textDocument/formatting`).
pub fn build_format_edits(text: &str) -> Vec<Value> {
    let formatted = format_source(text);
    if formatted == text {
        return Vec::new();
    }
    let end_line = text.lines().count() + 1;
    vec![json!({
        "range": {
            "start": { "line": 0, "character": 0 },
            "end": { "line": end_line, "character": 0 }
        },
        "newText": formatted
    })]
}

const fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn item_symbol_info(item: &Item) -> Option<(String, u8, usize)> {
    let inner = match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    };
    match inner {
        Item::FnDecl(fd) => Some((fd.name.clone(), 12, fd.line)),
        Item::TypeDecl(td) => Some((td.name.clone(), 23, td.line)),
        Item::EnumDecl(ed) => Some((ed.name.clone(), 10, ed.line)),
        Item::TestDecl(td) => Some((td.name.clone(), 12, td.line)),
        Item::ProveDecl(pd) => Some((pd.name.clone(), 12, pd.line)),
        _ => None,
    }
}
