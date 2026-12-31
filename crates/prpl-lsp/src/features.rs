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
    let input = prepare_document(uri, text, crate::project::Scope::default());
    analyze_with_spelling(uri, text, level, &issues, &input)
}

/// The linked program and errors include the effects of dependency and manifest edits.
#[derive(serde::Serialize)]
pub(crate) struct CheckInput {
    program: Option<prpl_syntax::ast::Program>,
    diags: Vec<Diagnostic>,
}

pub(crate) fn prepare_document(uri: &str, text: &str, scope: crate::project::Scope) -> CheckInput {
    if let Some(path) = crate::spelling::file_path(uri)
        && crate::project::is_manifest(&path)
    {
        let errors = prpl_pkg::manifest::parse_runtime_settings(text, &path.display().to_string())
            .err()
            .map(|error| *error)
            .into_iter()
            .collect();
        return CheckInput {
            program: None,
            diags: errors,
        };
    }
    let mut parsed = parse(text, uri);
    parsed.diags.extend(scope.link(&mut parsed.program));
    CheckInput {
        program: Some(parsed.program),
        diags: parsed.diags,
    }
}

pub(crate) fn analyze_with_spelling(
    uri: &str,
    text: &str,
    level: u8,
    issues: &[prpl_spell::SpellIssue],
    input: &CheckInput,
) -> (Vec<Diagnostic>, Vec<Value>) {
    let mut diags = input.diags.clone();
    let Some(program) = &input.program else {
        return format_diagnostics(uri, text, diags, &[]);
    };
    if diags.is_empty() {
        diags.extend(check_program_with_soundness(program, uri).diags);
        diags.extend(check_level_gates(program, level, uri));
        let (_, sec) =
            check_compliance_with_policy(program, &ComplianceConfig::for_level(level), level, uri);
        diags.extend(sec);
        let mem =
            check_memory_boundaries(program, &ClusterConfig::default(), &BTreeMap::new(), uri);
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
    let source = SourceLines::new(text);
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
            diagnostic_json(diag, &diagnostic_range(&source, diag))
        })
        .collect();
    for issue in issues {
        let diag = issue.to_diagnostic();
        lsp_diags.push(diagnostic_json(&diag, &spelling_range(issue, text)));
        diags.push(diag);
    }
    (diags, lsp_diags)
}

// Keep byte offsets and line starts tied to the same immutable document.
pub(super) struct SourceLines<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> SourceLines<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(offset, _)| offset + 1));
        Self { text, starts }
    }

    pub(super) fn starts(&self) -> &[usize] {
        &self.starts
    }

    pub(super) fn locate(&self, span: prpl_diag::Span) -> Option<(&'a str, Value)> {
        let token = self.text.get(span.start..span.end)?;
        let point = |byte: usize| {
            let line = self.starts.partition_point(|offset| *offset <= byte) - 1;
            let character = self.text[self.starts[line]..byte].encode_utf16().count();
            json!({"line":line,"character":character})
        };
        Some((
            token,
            json!({"start":point(span.start),"end":point(span.end)}),
        ))
    }
}

fn diagnostic_range(source: &SourceLines<'_>, diagnostic: &Diagnostic) -> Value {
    if let Some(span) = diagnostic.span
        && let Some((_, range)) = source.locate(span)
    {
        return range;
    }
    let line = diagnostic.line.saturating_sub(1);
    let width = source
        .starts
        .get(line)
        .and_then(|offset| source.text[*offset..].lines().next())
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
                        "value": format_item_hover(item, text, uri, line)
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
    actions_with_spelling(uri, diags, source, &issues, &Value::Null)
}

fn overlaps(request: &Value, actual: &Value) -> bool {
    let point = |pos: &Value| Some((pos["line"].as_u64()?, pos["character"].as_u64()?));
    let Some((start, end)) = point(&request["start"]).zip(point(&request["end"])) else {
        return request.is_null();
    };
    point(&actual["start"])
        .zip(point(&actual["end"]))
        .is_some_and(|(lo, hi)| {
            if start == end {
                lo <= start && start <= hi
            } else {
                start < hi && lo < end
            }
        })
}

// Only emit edits for the same source and a unique, complete declaration prefix.
fn patch_edit(text: &str, patch: &prpl_diag::Patch) -> Option<Value> {
    let line = patch.line.checked_sub(1)?;
    let row = text.lines().nth(line)?;
    let start = row.len() - row.trim_start().len();
    let prefix = &row[start..];
    let tail = prefix.strip_prefix(&patch.replace)?;
    if patch.replace.is_empty() || tail.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let column = row[..start].encode_utf16().count();
    let range = line_range(line, column, column + patch.replace.encode_utf16().count());
    Some(json!({"range":range,"newText": patch.with}))
}

pub(crate) fn actions_with_spelling(
    uri: &str,
    diags: &[Diagnostic],
    source: Option<&str>,
    issues: &[prpl_spell::SpellIssue],
    request: &Value,
) -> Vec<Value> {
    let Some(src) = source else {
        return Vec::new();
    };
    let mut actions = Vec::new();
    let lines = SourceLines::new(src);
    for d in diags {
        if d.patch.is_empty()
            || (d.file != uri && crate::project::diagnostic_uri(&d.file).as_deref() != Some(uri))
            || !overlaps(request, &diagnostic_range(&lines, d))
        {
            continue;
        }
        let Some(edits) = d
            .patch
            .iter()
            .map(|p| patch_edit(src, p))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        actions.push(json!({
            "title": format!("PRPL Fix ({}): {}", d.code, d.fix),
            "kind": "quickfix",
            "edit": { "changes": { uri: edits } }
        }));
    }
    for group in prpl_spell::editor_corrections(src, issues) {
        if !group
            .iter()
            .any(|issue| overlaps(request, &spelling_range(issue, src)))
        {
            continue;
        }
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
    actions
}

/// Build `CodeAction` quick-fixes for `ADV001-ADV004` LSP advisory items (`Task 4.10`).
#[must_use]
pub fn advisory_code_actions(
    uri: &str,
    items: &[crate::advisory::AdvisoryItem],
    range: &Value,
) -> Vec<Value> {
    crate::advisory::build_advisory_code_actions(uri, items, range)
}

/// Build a rename for a unique package function, rejecting ambiguous references.
pub fn build_cross_file_rename(
    old_name: &str,
    new_name: &str,
    docs: &BTreeMap<String, String>,
) -> Value {
    crate::rename::package_function(docs, old_name, new_name).unwrap_or(Value::Null)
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

fn format_item_hover(item: &Item, source: &str, uri: &str, line: usize) -> String {
    let inner = match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    };
    let header_line = source
        .lines()
        .nth(line.saturating_sub(1))
        .unwrap_or("")
        .split('{')
        .next()
        .unwrap_or("")
        .trim();
    match inner {
        Item::FnDecl(fd) => {
            let sig = if header_line.is_empty() {
                format!("fn {}", fd.name)
            } else {
                header_line.to_owned()
            };
            let docs = if fd.doc.is_empty() {
                String::new()
            } else {
                format!("\n\n{}", fd.doc.join("\n"))
            };
            format!("```prpl\n{sig}\n```{docs}\n\nDefined at `{uri}:{line}`.")
        }
        Item::TypeDecl(td) => {
            let sig = if header_line.is_empty() {
                format!("type {}", td.name)
            } else {
                header_line.to_owned()
            };
            format!("```prpl\n{sig}\n```\n\nDefined at `{uri}:{line}`.")
        }
        Item::EnumDecl(ed) => {
            let variants = ed
                .variants
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>()
                .join(" | ");
            format!(
                "```prpl\nenum {} {{ {variants} }}\n```\n\nDefined at `{uri}:{line}`.",
                ed.name
            )
        }
        _ => {
            let name = item_symbol_info(item)
                .map(|(n, _, _)| n)
                .unwrap_or_default();
            format!("Defined symbol `{name}` at `{uri}:{line}`.")
        }
    }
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
    assert_eq!(
        diagnostic_range(&SourceLines::new(source), &diagnostic),
        range
    );
    let docs = BTreeMap::from([
        ("a".to_owned(), source.to_owned()),
        (
            "b".to_owned(),
            "fn count(): int { return 1 }\nprint(`count`)".to_owned(),
        ),
    ]);
    assert_eq!(
        build_cross_file_rename("count", "total", &docs),
        json!({"changes":{"a":[{"range":range,"newText":"total"}],"b":[{"range":line_range(0,3,8),"newText":"total"}]}})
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

#[test]
fn diagnostic_spans_end_in_utf16_units_on_the_correct_line() {
    let source = "🌍 first\r\nα🌍 end";
    let span = |end| {
        prpl_diag::range::integer_bound_overflow("guide.prpl", 1).with_span(Some(prpl_diag::Span {
            start: "🌍 ".len(),
            end,
        }))
    };
    let single = span("🌍 first".len());
    let multi = span("🌍 first\r\nα🌍".len());
    let (_, diagnostics) = format_diagnostics("guide.prpl", source, vec![single, multi], &[]);
    assert_eq!(diagnostics[0]["range"], line_range(0, 3, 8));
    assert_eq!(
        diagnostics[1]["range"],
        json!({
            "start": {"line": 0, "character": 3},
            "end": {"line": 1, "character": 3}
        })
    );
}

#[test]
fn quick_fixes_distinguish_cursors_and_half_open_selections() {
    let actual = line_range(2, 4, 9);
    for (start, end, expected) in [
        (3, 3, false),
        (4, 4, true),
        (6, 6, true),
        (9, 9, true),
        (10, 10, false),
        (2, 4, false),
        (9, 12, false),
        (3, 5, true),
        (7, 11, true),
        (4, 9, true),
    ] {
        assert_eq!(
            overlaps(&line_range(2, start, end), &actual),
            expected,
            "{start}..{end}"
        );
    }
    let missing_column = json!({"start":{"line":2},"end":{"line":2,"character":7}});
    assert!(!overlaps(&missing_column, &actual));
    assert!(!overlaps(&actual, &missing_column));
    assert!(!overlaps(&json!({}), &actual));
    assert!(overlaps(&Value::Null, &actual));
}

#[test]
fn declaration_edits_require_the_whole_name_and_a_current_line() {
    let patch = |line, replace: &str| prpl_diag::Patch {
        line,
        replace: replace.into(),
        with: "let mut count".into(),
    };
    let text = "// header\n    let count = 0\n";
    for invalid in [
        patch(0, "let count"),
        patch(3, "let count"),
        patch(2, "let value"),
        patch(1, ""),
    ] {
        assert_eq!(patch_edit(text, &invalid), None);
    }
    let current = patch(2, "let count");
    for name in ["counter", "count2", "count_total", "counté"] {
        let changed = format!("// header\n    let {name} = 0\n");
        assert_eq!(patch_edit(&changed, &current), None, "{name}");
    }
    assert_eq!(
        patch_edit(text, &current),
        Some(json!({
            "range": line_range(1, 4, 13), "newText": "let mut count"
        }))
    );
}

#[test]
fn quick_fix_selects_the_write_but_edits_only_its_own_declaration() {
    let uri = "file:///work%20dir/main.prpl";
    let text = "  let count = 0\n  count = 1\n";
    let start = text.rfind("count").unwrap();
    let diagnostic = |file: &str| {
        prpl_diag::statements::immutable_binding(file, 2, "count", 1).with_span(Some(
            prpl_diag::Span {
                start,
                end: start + 5,
            },
        ))
    };
    let actions =
        |diag, request: Value| actions_with_spelling(uri, &[diag], Some(text), &[], &request);
    let at_write = line_range(1, 2, 3);
    assert!(actions(diagnostic(uri), line_range(0, 2, 8)).is_empty());
    assert!(actions(diagnostic("/work dir/other.prpl"), at_write.clone()).is_empty());
    let mut incomplete = diagnostic(uri);
    let stale = prpl_diag::statements::immutable_binding(uri, 2, "missing", 3);
    incomplete.patch.extend(stale.patch);
    assert!(actions(incomplete, at_write.clone()).is_empty());
    for file in [uri, "/work dir/main.prpl"] {
        let fixes = actions(diagnostic(file), at_write.clone());
        assert_eq!(fixes.len(), 1);
        assert_eq!(
            fixes[0]["edit"]["changes"][uri],
            json!([{
                "range": line_range(0, 2, 11), "newText": "let mut count"
            }])
        );
    }
}

#[test]
fn spelling_at_one_use_fixes_the_group_but_an_unrelated_selection_does_not() {
    let source = "let performace = 2\nprint(performace)\n";
    let uri = "file:///guide.prpl";
    let issues = prpl_spell::SpellChecker::new(prpl_spell::SpellConfig::default())
        .check_prpl("guide.prpl", source);
    let fixes = |selection| actions_with_spelling(uri, &[], Some(source), &issues, &selection);
    assert!(fixes(line_range(1, 0, 5)).is_empty());
    let actions = fixes(line_range(1, 7, 8));
    assert_eq!(actions.len(), 1);
    assert_eq!(
        actions[0]["edit"]["changes"][uri],
        json!([
            {"range": line_range(0, 4, 14), "newText": "performance"},
            {"range": line_range(1, 6, 16), "newText": "performance"}
        ])
    );
}

#[test]
fn diagnostic_ranges_cover_empty_lines_eof_and_invalid_span_fallback() {
    let source = SourceLines::new("🌍\r\n\nα\n");
    let range = |start, end| {
        let diagnostic = prpl_diag::range::integer_bound_overflow("guide.prpl", 1)
            .with_span(Some(prpl_diag::Span { start, end }));
        diagnostic_range(&source, &diagnostic)
    };
    assert_eq!(range(6, 6), line_range(1, 0, 0));
    assert_eq!(
        range(7, 10),
        json!({"start":{"line":2,"character":0},"end":{"line":3,"character":0}})
    );
    assert_eq!(range(10, 10), line_range(3, 0, 0));
    for (start, end) in [(1, 4), (0, 3), (7, 6), (7, 11)] {
        assert_eq!(range(start, end), line_range(0, 0, 2));
    }
    assert_eq!(range(7, 9), line_range(2, 0, 1));
}
