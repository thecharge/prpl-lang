//! JSON-RPC 2.0 `LspServer` state machine and stdio transport (`Task 9.1`).

use crate::complete::build_in_package;
use crate::features::{
    KbHoverDoc, actions_with_spelling, analyze_with_spelling, build_cross_file_rename,
    build_document_symbols, build_format_edits, build_hover, find_definition, parse_kb_json,
    word_at_position,
};
use prpl_diag::Diagnostic;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};

/// Stateful PRPL Language Server (reusable in stdio CLI and WASM browser workers).
#[derive(Debug)]
pub struct LspServer {
    docs: BTreeMap<String, String>,
    diags: BTreeMap<String, Vec<Diagnostic>>,
    spelling: crate::spelling::Workspace,
    spell_issues: BTreeMap<String, Vec<prpl_spell::SpellIssue>>,
    kb: Vec<KbHoverDoc>,
    level: u8,
    shutdown_requested: bool,
}

/// Canonical PRPL knowledge base embedded at compile time (`Task 17.3`)
/// so hover docs work regardless of the editor's current working directory.
const EMBEDDED_KB_JSON: &str = include_str!("../../../docs/kb.json");

impl Default for LspServer {
    fn default() -> Self {
        Self {
            docs: BTreeMap::new(),
            diags: BTreeMap::new(),
            spelling: crate::spelling::Workspace::default(),
            spell_issues: BTreeMap::new(),
            kb: parse_kb_json(EMBEDDED_KB_JSON),
            level: 2,
            shutdown_requested: false,
        }
    }
}

impl LspServer {
    /// Create a fresh LSP server optionally preloaded with a custom `docs/kb.json`
    /// (defaults to the compile-time embedded `docs/kb.json`).
    pub fn with_kb_json(kb_json: Option<&str>) -> Self {
        let kb = match kb_json {
            Some(raw) => parse_kb_json(raw),
            None => parse_kb_json(EMBEDDED_KB_JSON),
        };
        Self {
            kb,
            ..Self::default()
        }
    }

    /// True after a `shutdown` request has been processed.
    pub const fn is_shutdown(&self) -> bool {
        self.shutdown_requested
    }

    /// Handle one decoded JSON-RPC message and return zero or more outgoing JSON-RPC messages.
    pub fn handle_message(&mut self, msg: &Value) -> Vec<Value> {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                self.configure_level(&params["initializationOptions"]);
                vec![ok_response(id, initialize_capabilities())]
            }
            "workspace/didChangeConfiguration" => {
                self.configure_level(&params["settings"]);
                self.refresh_documents(None)
            }
            "workspace/didChangeWatchedFiles" => {
                self.refresh_documents(params["changes"].as_array())
            }
            "shutdown" => {
                self.shutdown_requested = true;
                vec![ok_response(id, Value::Null)]
            }
            "$/cancelRequest" | "$/setTrace" => Vec::new(),
            "textDocument/didOpen" => self.on_did_open(&params),
            "textDocument/didChange" => self.on_did_change(&params),
            "textDocument/didSave" => {
                let uri = doc_uri(&params);
                self.refresh_dependents(&uri)
            }
            "textDocument/didClose" => self.on_did_close(&params),
            _ => self.document_request(method, &params, id),
        }
    }

    fn refresh_documents(&mut self, changed: Option<&Vec<Value>>) -> Vec<Value> {
        let docs: Vec<_> = self
            .docs
            .iter()
            .filter(|(uri, _)| changed.is_none_or(|files| self.spelling.affected(uri, files)))
            .map(|(uri, text)| (uri.clone(), text.clone()))
            .collect();
        docs.into_iter()
            .flat_map(|(uri, text)| self.analyze_buffer(&uri, &text))
            .collect()
    }

    fn configure_level(&mut self, settings: &Value) {
        self.spelling.configure(settings);
        if let Some(level) = settings["level"]
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| (1..=3).contains(n))
        {
            self.level = level;
        }
    }

    fn document_request(&mut self, method: &str, params: &Value, id: Option<Value>) -> Vec<Value> {
        match method {
            "textDocument/completion" => vec![ok_response(id, self.on_completion(params))],
            "textDocument/hover" => vec![ok_response(id, self.on_hover(params))],
            "textDocument/definition" => vec![ok_response(id, self.on_definition(params))],
            "textDocument/documentSymbol" => {
                let uri = doc_uri(params);
                let syms = self
                    .docs
                    .get(&uri)
                    .map_or_else(Vec::new, |t| build_document_symbols(&uri, t));
                vec![ok_response(id, Value::Array(syms))]
            }
            "textDocument/codeAction" => {
                let uri = doc_uri(params);
                let src = self.docs.get(&uri).map(String::as_str);
                let acts = self.diags.get(&uri).map_or_else(Vec::new, |ds| {
                    actions_with_spelling(
                        &uri,
                        ds,
                        src,
                        self.spell_issues.get(&uri).map_or(&[], Vec::as_slice),
                    )
                });
                vec![ok_response(id, Value::Array(acts))]
            }
            "textDocument/rename" => vec![ok_response(id, self.on_rename(params))],
            "textDocument/formatting" => {
                let uri = doc_uri(params);
                let edits = self
                    .docs
                    .get(&uri)
                    .map_or_else(Vec::new, |t| build_format_edits(t));
                vec![ok_response(id, Value::Array(edits))]
            }
            _ => match id {
                Some(req_id) if !req_id.is_null() => vec![json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": { "code": -32601, "message": format!("Method not found: {method}") }
                })],
                _ => Vec::new(),
            },
        }
    }

    fn on_did_open(&mut self, params: &Value) -> Vec<Value> {
        let td = &params["textDocument"];
        let uri = td["uri"].as_str().unwrap_or("");
        let text = td["text"].as_str().unwrap_or("").to_owned();
        self.update_doc(uri, text)
    }

    fn on_did_change(&mut self, params: &Value) -> Vec<Value> {
        let uri = doc_uri(params);
        let text = params["contentChanges"]
            .as_array()
            .and_then(|arr| arr.last())
            .and_then(|c| c.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        if self.docs.get(&uri).is_some_and(|prev| prev == &text) {
            return Vec::new();
        }
        if crate::spelling::file_path(&uri).is_some_and(|p| crate::project::is_manifest(&p)) {
            return self.update_doc(&uri, text);
        }
        // L5: analyze only the edited PRPL buffer on keystrokes.
        self.docs.insert(uri.clone(), text.clone());
        self.analyze_buffer(&uri, &text)
    }

    fn on_did_close(&mut self, params: &Value) -> Vec<Value> {
        let uri = doc_uri(params);
        self.docs.remove(&uri);
        self.diags.remove(&uri);
        self.spell_issues.remove(&uri);
        let mut replies = self.refresh_dependents(&uri);
        replies.push(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": []
            }
        }));
        replies
    }

    fn update_doc(&mut self, uri: &str, text: String) -> Vec<Value> {
        self.docs.insert(uri.to_owned(), text);
        let mut replies = self.analyze_buffer(uri, &self.docs[uri].clone());
        replies.extend(self.refresh_dependents(uri));
        replies
    }

    fn refresh_dependents(&mut self, uri: &str) -> Vec<Value> {
        let Some(changed) = crate::spelling::file_path(uri) else {
            return Vec::new();
        };
        let edits = crate::project::manifest_edits(&self.docs);
        let dependents: Vec<_> = self
            .docs
            .iter()
            .filter(|(name, _)| {
                crate::spelling::file_path(name).is_some_and(|entry| {
                    if crate::project::is_manifest(&changed) {
                        return !crate::project::is_manifest(&entry)
                            && self.spelling.affected_by_manifest(&entry, &changed, &edits);
                    }
                    prpl_pkg::project::sibling(&entry, &changed)
                        && self.spelling.has_manifest(&entry)
                })
            })
            .map(|(name, text)| (name.clone(), text.clone()))
            .collect();
        dependents
            .into_iter()
            .flat_map(|(name, text)| self.analyze_buffer(&name, &text))
            .collect()
    }

    fn analyze_buffer(&mut self, uri: &str, text: &str) -> Vec<Value> {
        let issues = self.spelling.issues(uri, text);
        let siblings = self.spelling.scope(&self.docs, uri);
        let (diags, lsp_diags) = analyze_with_spelling(uri, text, self.level, &issues, siblings);
        self.spell_issues.insert(uri.to_owned(), issues);
        self.diags.insert(uri.to_owned(), diags);
        vec![json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": { "uri": uri, "diagnostics": lsp_diags }
        })]
    }

    fn on_completion(&self, params: &Value) -> Value {
        let uri = doc_uri(params);
        let line = usize::try_from(params["position"]["line"].as_u64().unwrap_or(0)).unwrap_or(0);
        let ch =
            usize::try_from(params["position"]["character"].as_u64().unwrap_or(0)).unwrap_or(0);
        Value::Array(build_in_package(&self.docs, &uri, line, ch, &self.spelling))
    }

    fn on_hover(&self, params: &Value) -> Value {
        let uri = doc_uri(params);
        if let Some(text) = self.docs.get(&uri)
            && let Some(line) = params["position"]["line"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
            && let Some(ch) = params["position"]["character"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
            && let Some(hover) = crate::complete::value_hover(
                &uri,
                text,
                line,
                ch,
                self.spelling.scope(&self.docs, &uri),
            )
        {
            return hover;
        }
        let Some(word) = self.word_from_params(params) else {
            return Value::Null;
        };
        build_hover(&word, &self.spelling.symbols(&self.docs, &uri), &self.kb)
            .unwrap_or(Value::Null)
    }

    fn on_definition(&self, params: &Value) -> Value {
        let uri = doc_uri(params);
        if let Some(text) = self.docs.get(&uri)
            && let Some(location) = crate::imports::definition(&uri, text, &params["position"])
        {
            return location;
        }
        if let Some(text) = self.docs.get(&uri)
            && let Some(location) =
                crate::complete::projected_definition(&uri, text, &params["position"], || {
                    self.spelling.scope(&self.docs, &uri)
                })
        {
            return location;
        }
        let Some(word) = self.word_from_params(params) else {
            return Value::Null;
        };
        find_definition(&word, &self.spelling.symbols(&self.docs, &doc_uri(params)))
            .unwrap_or(Value::Null)
    }

    fn on_rename(&self, params: &Value) -> Value {
        let Some(old_name) = self.word_from_params(params) else {
            return Value::Null;
        };
        let new_name = params["newName"].as_str().unwrap_or("");
        let uri = doc_uri(params);
        if let Some(text) = self.docs.get(&uri)
            && let Some(edit) = crate::imports::rename(&uri, text, &params["position"], new_name)
        {
            return edit;
        }
        let mut visible = self.spelling.symbols(&self.docs, &doc_uri(params));
        visible.retain(|uri, _| self.docs.contains_key(uri));
        build_cross_file_rename(&old_name, new_name, &visible)
    }

    fn word_from_params(&self, params: &Value) -> Option<String> {
        let uri = doc_uri(params);
        let text = self.docs.get(&uri)?;
        let line = usize::try_from(params["position"]["line"].as_u64()?).ok()?;
        let ch = usize::try_from(params["position"]["character"].as_u64()?).ok()?;
        word_at_position(text, line, ch)
    }
}

/// Run the LSP server over standard input/output using LSP `Content-Length` framing.
pub fn run_stdio_server(kb_json: Option<&str>) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut server = LspServer::with_kb_json(kb_json);

    while let Some(msg) = read_lsp_frame(&mut reader)? {
        if msg.get("method").and_then(Value::as_str) == Some("exit") {
            if !server.is_shutdown() {
                return Err(std::io::Error::other(prpl_diag::error_text!(
                    lsp_exit_without_shutdown
                )));
            }
            break;
        }
        let responses =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| server.handle_message(&msg)))
                .unwrap_or_else(|_| {
                    let id = msg.get("id").cloned().unwrap_or(Value::Null);
                    if id.is_null() {
                        Vec::new()
                    } else {
                        vec![json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32603, "message": "Internal analysis error" }
                        })]
                    }
                });
        for resp in responses {
            write_lsp_frame(&mut writer, &resp)?;
        }
    }
    Ok(())
}

/// Read one `Content-Length`-framed JSON-RPC payload.
pub fn read_lsp_frame<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Value>> {
    let mut content_len: Option<usize> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse::<usize>().ok();
        }
    }
    let Some(len) = content_len else {
        return Ok(None);
    };
    if len > 64 * 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            prpl_diag::error_text!(lsp_frame_too_large),
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val = serde_json::from_slice(&buf).unwrap_or(Value::Null);
    Ok(Some(val))
}

/// Write one `Content-Length`-framed JSON-RPC payload.
pub fn write_lsp_frame<W: Write>(writer: &mut W, payload: &Value) -> std::io::Result<()> {
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_owned());
    write!(writer, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    writer.flush()
}

fn doc_uri(params: &Value) -> String {
    params["textDocument"]["uri"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn ok_response(id: Option<Value>, result: Value) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("jsonrpc".to_owned(), Value::String("2.0".to_owned()));
    map.insert("id".to_owned(), id.unwrap_or(Value::Null));
    map.insert("result".to_owned(), result);
    Value::Object(map)
}

fn initialize_capabilities() -> Value {
    json!({
        "capabilities": {
            "textDocumentSync": 1,
            "completionProvider": { "triggerCharacters": [".", ":"] },
            "hoverProvider": true,
            "definitionProvider": true,
            "documentSymbolProvider": true,
            "codeActionProvider": true,
            "renameProvider": true,
            "documentFormattingProvider": true
        },
        "serverInfo": { "name": "prpl-lsp", "version": "0.1.0" }
    })
}
