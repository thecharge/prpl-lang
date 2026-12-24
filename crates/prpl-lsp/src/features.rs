//! LSP feature implementations (`Task 9.1`, `B-TOOL-1`):
//! diagnostics, completion, `kb.json`-backed hover, go-to-definition,
//! document outline, quick fixes, cross-file rename, and canonical formatting.

use prpl_check::{
    ClusterConfig, check_compliance_with_policy, check_level_gates, check_memory_boundaries,
    check_program_with_soundness,
};
use prpl_diag::{Diagnostic, Severity};
use prpl_pkg::ComplianceConfig;
use prpl_stdlib::{BUILTINS, STD_MODULES};
use prpl_syntax::ast::Item;
use prpl_syntax::{format_source_checked, parse};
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
    let issues = crate::spelling::Workspace::default().issues(uri, text);
    analyze_with_spelling(uri, text, level, &issues, crate::project::Scope::default())
}

pub(crate) fn analyze_with_spelling(
    uri: &str,
    text: &str,
    level: u8,
    issues: &[prpl_spell::SpellIssue],
    scope: crate::project::Scope,
) -> (Vec<Diagnostic>, Vec<Value>) {
    if let Some(path) = crate::spelling::file_path(uri)
        && crate::project::is_manifest(&path)
    {
        let errors = prpl_pkg::manifest::parse_runtime_settings(text, &path.display().to_string())
            .err()
            .map(|error| *error)
            .into_iter()
            .collect();
        return format_diagnostics(uri, text, errors, &[]);
    }
    let mut parsed = parse(text, uri);
    parsed.diags.extend(scope.link(&mut parsed.program));
    let mut diags = parsed.diags;
    if diags.is_empty() {
        diags.extend(check_program_with_soundness(&parsed.program, uri).diags);
        diags.extend(check_level_gates(&parsed.program, level, uri));
        let (_, sec) = check_compliance_with_policy(
            &parsed.program,
            &ComplianceConfig::for_level(level),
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
        let last = text.split('\n').count();
        diags.retain(|d| d.line <= last && d.span.is_none_or(|span| span.end <= text.len()));
    }
    format_diagnostics(uri, text, diags, issues)
}

fn format_diagnostics(
    uri: &str,
    text: &str,
    mut diags: Vec<Diagnostic>,
    issues: &[prpl_spell::SpellIssue],
) -> (Vec<Diagnostic>, Vec<Value>) {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(offset, _)| offset + 1));
    let mut lsp_diags: Vec<_> = diags
        .iter()
        .map(|diag| {
            if let Some(source) = crate::project::diagnostic_uri(&diag.file)
                && source != uri {
                let mut value = diagnostic_json(diag, &line_range(0,0,0));
                value["relatedInformation"] = json!([{
                    "location": { "uri": source, "range": line_range(diag.line.saturating_sub(1),0,0) },
                    "message": diag.message
                }]);
                return value;
            }
            diagnostic_json(diag, &diagnostic_range(text, &starts, diag))
        })
        .collect();
    for issue in issues {
        let diag = issue.to_diagnostic();
        lsp_diags.push(diagnostic_json(&diag, &spelling_range(issue, text)));
        diags.push(diag);
    }
    (diags, lsp_diags)
}

fn diagnostic_range(text: &str, starts: &[usize], diagnostic: &Diagnostic) -> Value {
    if let Some(span) = diagnostic.span
        && let Some(token) = text.get(span.start..span.end)
    {
        let line = starts.partition_point(|offset| *offset <= span.start) - 1;
        let column = text[starts[line]..span.start].encode_utf16().count();
        return line_range(line, column, column + token.encode_utf16().count());
    }
    let line = diagnostic.line.saturating_sub(1);
    let width = starts
        .get(line)
        .and_then(|offset| text[*offset..].lines().next())
        .map_or(0, |content| content.encode_utf16().count());
    line_range(line, 0, width)
}

fn line_range(line: usize, start: usize, end: usize) -> Value {
    json!({ "start": { "line": line, "character": start }, "end": { "line": line, "character": end } })
}

fn spelling_range(issue: &prpl_spell::SpellIssue, text: &str) -> Value {
    let line_start = issue.start - (issue.column - 1);
    let start = text[line_start..issue.start].encode_utf16().count();
    let width = text[issue.start..issue.end].encode_utf16().count();
    line_range(issue.line - 1, start, start + width)
}

fn diagnostic_json(diag: &Diagnostic, range: &Value) -> Value {
    let severity = match diag.severity {
        Severity::Error | Severity::Fault => 1,
        Severity::Warning => 2,
    };
    json!({
        "range": range, "severity": severity, "code": diag.code, "source": "prpl",
        "message": format!("{}: {} ({})", diag.message, diag.why, diag.fix)
    })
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
                items.push(json!({ "label": name, "kind": kind.completion }));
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
    let span = identifier_span(target, character)?;
    Some(target[span].to_owned())
}

pub(crate) fn identifier_span(target: &str, character: usize) -> Option<std::ops::Range<usize>> {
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
    Some(start..end)
}

fn kb_matches_word(doc: &KbHoverDoc, word: &str) -> bool {
    let needle = word.to_lowercase();
    if doc.title.to_lowercase() == needle {
        return true;
    }
    if needle.len() < 4 {
        return false;
    }
    doc.title
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|token| token == needle)
}

/// Compute `TypeDoc` + built-in + workspace + exact `kb.json` hover markdown for `word`.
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
    if let Some(t) = prpl_constants::types::lookup_type_doc(word) {
        return Some(json!({
            "contents": {
                "kind": "markdown",
                "value": format!(
                    "**`{}`** ({})\n\n{}\n\n- **Layout:** {}\n- **Range / Standard:** {}\n\n```prpl\n{}\n```",
                    t.name, t.category, t.summary, t.layout, t.range_or_standard, t.example
                )
            }
        }));
    }
    for (uri, text) in docs {
        if let Some(board_hover) = crate::board_lsp::board_hover_for_word(uri, word) {
            return Some(board_hover);
        }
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
    if let Some(doc) = kb.iter().find(|k| kb_matches_word(k, word)) {
        return Some(json!({
            "contents": {
                "kind": "markdown",
                "value": format!("**{}**\n\n{}", doc.title, doc.summary)
            }
        }));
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
                let source = text.lines().nth(l0).unwrap_or_default();
                return Some(json!({"uri":uri,"range":declaration_range(source,l0,&name)}));
            }
        }
    }
    None
}

fn declaration_range(source: &str, line: usize, name: &str) -> Value {
    use prpl_syntax::SyntaxKind;
    let offset = prpl_syntax::lex(source, "")
        .0
        .into_iter()
        .find_map(|token| match token.kind {
            SyntaxKind::Ident if token.text == name => Some(token.span.start),
            SyntaxKind::StringLit | SyntaxKind::RawStringLit => {
                token.text.find(name).map(|pos| token.span.start + pos)
            }
            _ => None,
        })
        .unwrap_or_default();
    let start = source[..offset].encode_utf16().count();
    line_range(line, start, start + name.encode_utf16().count())
}

/// Build document symbol outline (`textDocument/documentSymbol`).
pub fn build_document_symbols(uri: &str, text: &str) -> Vec<Value> {
    let parsed = parse(text, uri);
    let lines: Vec<_> = text.lines().collect();
    parsed
        .program
        .items
        .iter()
        .filter_map(|item| {
            let (name, kind, line) = item_symbol_info(item)?;
            let l0 = line.saturating_sub(1);
            let source=lines.get(l0).copied().unwrap_or_default();
            let selection=declaration_range(source,l0,&name);
            Some(json!({"name":name,"kind":kind.symbol,"range":selection,"selectionRange":selection}))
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
    let issues = source.map_or_else(Vec::new, |text| {
        crate::spelling::Workspace::default().issues(uri, text)
    });
    actions_with_spelling(uri, diags, source, &issues)
}

pub(crate) fn actions_with_spelling(
    uri: &str,
    diags: &[Diagnostic],
    source: Option<&str>,
    issues: &[prpl_spell::SpellIssue],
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
        for group in prpl_spell::editor_corrections(src, issues) {
            let first = group[0];
            let edits: Vec<_> = group.iter().map(|issue| {
                json!({"range": spelling_range(issue, src), "newText": issue.replacement()})
            }).collect();
            actions.push(json!({
                "title": prpl_diag::spelling::action_title(&first.word, edits[0]["newText"].as_str().unwrap_or_default()),
                "kind": "quickfix",
                "edit": { "changes": { uri: edits } }
            }));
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
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(offset, _)| offset + 1));
        for token in prpl_syntax::lex(text, uri).0 {
            if token.kind == prpl_syntax::SyntaxKind::Ident && token.text == old_name {
                let line = token.line - 1;
                let start = text[starts[line]..token.span.start].encode_utf16().count();
                edits.push(json!({
                    "range": line_range(line, start, start + old_name.encode_utf16().count()),
                    "newText": new_name
                }));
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
    if !parse(text, "<editor>").diags.is_empty() {
        return Vec::new();
    }
    let Ok(formatted) = format_source_checked(text, "<editor>") else {
        return Vec::new();
    };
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

pub(crate) fn item_symbol_info(
    item: &Item,
) -> Option<(String, prpl_constants::LspDeclarationKind, usize)> {
    let inner = match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    };
    match inner {
        Item::FnDecl(fd) => Some((fd.name.clone(), prpl_constants::LSP_FUNCTION, fd.line)),
        Item::TypeDecl(td) => Some((td.name.clone(), prpl_constants::LSP_STRUCT, td.line)),
        Item::EnumDecl(ed) => Some((ed.name.clone(), prpl_constants::LSP_ENUM, ed.line)),
        Item::TestDecl(td) => Some((td.name.clone(), prpl_constants::LSP_FUNCTION, td.line)),
        Item::ProveDecl(pd) => Some((pd.name.clone(), prpl_constants::LSP_FUNCTION, pd.line)),
        _ => None,
    }
}

#[test]
fn diagnostics_and_workspace_edits_agree_on_utf16_columns() {
    let source = "let other = 1\nprint(`🌍`, count)";
    let start = source.find("count").unwrap();
    let diagnostic =
        prpl_diag::range::integer_bound_overflow("a", 2).with_span(Some(prpl_diag::Span {
            start,
            end: start + 5,
        }));
    let range = line_range(1, 12, 17);
    assert_eq!(diagnostic_range(source, &[0, 14], &diagnostic), range);
    let docs = BTreeMap::from([
        ("a".to_owned(), source.to_owned()),
        ("b".to_owned(), "print(`count`)".to_owned()),
    ]);
    assert_eq!(
        build_cross_file_rename("count", "total", &docs),
        json!({"changes":{"a":[{"range":range,"newText":"total"}]}})
    );
}

#[test]
fn definitions_and_spelling_actions_point_to_the_identifier() {
    let uri = "file:///guide.prpl";
    let docs = BTreeMap::from([(uri.to_owned(), "fn demo(): int { return 1 }".to_owned())]);
    assert_eq!(
        find_definition("demo", &docs).unwrap()["range"],
        line_range(0, 3, 7)
    );
    let actions = build_code_actions_with_source(uri, &[], Some("// 🌍 performace\n"));
    let edits = &actions[0]["edit"]["changes"][uri];
    assert_eq!(edits[0]["range"], line_range(0, 6, 16));
    assert_eq!(edits[0]["newText"], "performance");
}

#[test]
fn outline_and_definitions_select_names_in_utf16_units() {
    let source = "export fn demo(): int { return 1 }\ntest `🌍 demo` { assert(true) }\nprove `limit` { assert(true) }";
    let docs = BTreeMap::from([("app".to_owned(), source.to_owned())]);
    assert_eq!(
        declaration_range("first second", 0, "second"),
        line_range(0, 6, 12)
    );
    let symbols = build_document_symbols("app", source);
    assert_eq!(symbols.len(), 3);
    for (index, (name, start, end)) in [("demo", 10, 14), ("🌍 demo", 6, 13), ("limit", 7, 12)]
        .into_iter()
        .enumerate()
    {
        let expected = line_range(index, start, end);
        assert_eq!(symbols[index]["name"], name);
        assert_eq!(symbols[index]["selectionRange"], expected);
        assert_eq!(find_definition(name, &docs).unwrap()["range"], expected);
    }
}
