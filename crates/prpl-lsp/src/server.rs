//! JSON-RPC 2.0 `LspServer` state machine and stdio transport (`Task 9.1`).

use crate::advisory::AdvisoryEngine;
use crate::complete::build_in_package;
use crate::features::{
    KbHoverDoc, actions_with_spelling, analyze_with_spelling, build_document_symbols,
    build_format_edits, build_hover, find_definition, parse_kb_json, word_at_position,
};
use prpl_diag::Diagnostic;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};

/// Stateful PRPL Language Server (reusable in stdio CLI and WASM browser workers).
#[derive(Debug)]
pub struct LspServer {
    docs: BTreeMap<String, String>,
    versions: BTreeMap<String, i64>,
    diags: BTreeMap<String, Vec<Diagnostic>>,
    spelling: crate::spelling::Workspace,
    spell_issues: BTreeMap<String, Vec<prpl_spell::SpellIssue>>,
    kb: Vec<KbHoverDoc>,
    query_db: prpl_query::QueryDb,
    advisories: AdvisoryEngine,
    level: u8,
    initialized: bool,
    shutdown_requested: bool,
}

/// Canonical PRPL knowledge base embedded at compile time (`Task 17.3`)
/// so hover docs work regardless of the editor's current working directory.
const EMBEDDED_KB_JSON: &str = include_str!("../../../docs/kb.json");

impl Default for LspServer {
    fn default() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let compiler = prpl_query::current_exe_sha256();
        #[cfg(target_arch = "wasm32")]
        let compiler = env!("CARGO_PKG_VERSION");
        Self {
            docs: BTreeMap::new(),
            versions: BTreeMap::new(),
            diags: BTreeMap::new(),
            spelling: crate::spelling::Workspace::default(),
            spell_issues: BTreeMap::new(),
            kb: parse_kb_json(EMBEDDED_KB_JSON),
            query_db: prpl_query::QueryDb::new(compiler),
            advisories: AdvisoryEngine::default(),
            level: 2,
            initialized: false,
            shutdown_requested: false,
        }
    }
}

impl LspServer {
    /// Inspect the live 3-table `UUIDv7` hypergraph recorded by this LSP session.
    #[must_use]
    pub fn hypergraph(&self) -> &prpl_query::HyperGraph {
        self.query_db.graph()
    }

    /// Inspect or configure the incremental LSP advisory engine (`Task 4.10`).
    #[must_use]
    pub const fn advisory_engine(&self) -> &AdvisoryEngine {
        &self.advisories
    }

    /// Mutably configure the incremental LSP advisory engine (`Task 4.10`).
    pub fn advisory_engine_mut(&mut self) -> &mut AdvisoryEngine {
        &mut self.advisories
    }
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

    /// Handle one raw JSON-RPC text payload, returning `-32700` on malformed JSON.
    pub fn handle_raw_json(&mut self, raw: &str) -> Vec<Value> {
        match serde_json::from_str::<Value>(raw) {
            Ok(msg) => self.handle_message(&msg),
            Err(_) => vec![error_response(Value::Null, -32700, "Parse error")],
        }
    }

    /// Handle one decoded JSON-RPC message and return zero or more outgoing JSON-RPC messages.
    pub fn handle_message(&mut self, msg: &Value) -> Vec<Value> {
        if !msg.is_object() {
            return vec![error_response(Value::Null, -32600, "Invalid Request")];
        }
        let id = msg.get("id").cloned();
        let Some(method) = msg
            .get("method")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
        else {
            return vec![error_response(
                id.unwrap_or(Value::Null),
                -32600,
                "Invalid Request: missing method",
            )];
        };
        if let Some(early) = self.check_lifecycle(method, id.as_ref()) {
            return early;
        }
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                self.initialized = true;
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
            "initialized" | "$/cancelRequest" | "$/setTrace" => Vec::new(),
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

    fn check_lifecycle(&self, method: &str, id: Option<&Value>) -> Option<Vec<Value>> {
        let req_id = id.filter(|v| !v.is_null());
        if self.shutdown_requested {
            if method == "exit" {
                return Some(Vec::new());
            }
            return Some(req_id.map_or_else(Vec::new, |rid| {
                vec![error_response(
                    rid.clone(),
                    -32600,
                    "Invalid Request: server is shutting down",
                )]
            }));
        }
        if !self.initialized {
            if method == "initialize" {
                return None;
            }
            if method == "exit" {
                return Some(Vec::new());
            }
            return Some(req_id.map_or_else(Vec::new, |rid| {
                vec![error_response(
                    rid.clone(),
                    -32002,
                    "Server not initialized",
                )]
            }));
        }
        if method == "initialize" {
            return Some(req_id.map_or_else(Vec::new, |rid| {
                vec![error_response(
                    rid.clone(),
                    -32600,
                    "Invalid Request: server already initialized",
                )]
            }));
        }
        None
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
                let mut acts = self.diags.get(&uri).map_or_else(Vec::new, |ds| {
                    actions_with_spelling(
                        &uri,
                        ds,
                        src,
                        self.spell_issues.get(&uri).map_or(&[], Vec::as_slice),
                        &params["range"],
                    )
                });
                acts.extend(crate::advisory::build_advisory_code_actions_for_source(
                    &uri,
                    src,
                    self.advisories.cached_items(&uri),
                    &params["range"],
                ));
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
        self.versions.remove(uri);
        if let Some(version) = td["version"].as_i64() {
            self.versions.insert(uri.to_owned(), version);
        }
        self.update_doc(uri, text)
    }

    fn on_did_change(&mut self, params: &Value) -> Vec<Value> {
        let uri = doc_uri(params);
        let Some(changes) = params["contentChanges"].as_array() else {
            return Vec::new();
        };
        // Full sync only. Never replace a buffer with the text of a ranged edit.
        let Some(change) = changes.last().filter(|change| change["range"].is_null()) else {
            return Vec::new();
        };
        let Some(text) = change["text"].as_str().map(str::to_owned) else {
            return Vec::new();
        };
        if !self.docs.contains_key(&uri) {
            return Vec::new();
        }
        if let Some(version) = params["textDocument"]["version"].as_i64() {
            if self.versions.get(&uri).is_some_and(|prev| version <= *prev) {
                return Vec::new();
            }
            self.versions.insert(uri.clone(), version);
        } else if self.docs.get(&uri).is_some_and(|prev| prev == &text) {
            return Vec::new();
        } else {
            self.versions.remove(&uri);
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
        self.versions.remove(&uri);
        self.diags.remove(&uri);
        self.spell_issues.remove(&uri);
        self.advisories.remove(&uri);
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

    fn check_buffer(
        &mut self,
        uri: &str,
        text: &str,
        issues: &[prpl_spell::SpellIssue],
        setting: Option<&str>,
    ) -> (Vec<Diagnostic>, Vec<Value>) {
        let scope = self.spelling.scope(&self.docs, uri);
        let input = crate::features::prepare_document(uri, text, scope);
        let check = || analyze_with_spelling(uri, text, self.level, issues, &input);
        if setting == Some("1") {
            return check();
        }
        // Changes to a dependency, spelling dictionary or manifest can leave the
        // current document and even the number of open files and issues unchanged.
        let Ok(key) = serde_json::to_vec(&(self.level, text, issues, &input)) else {
            return check();
        };
        let digest = prpl_query::QueryDb::digest_bytes(&key);
        let mut computed = None;
        let (bytes, _) = self.query_db.eval("lsp_check", uri, &digest, 1, || {
            serde_json::to_vec(computed.insert(check())).unwrap_or_default()
        });
        // Reopening a closed document also needs its structured quick-fix data.
        computed
            .or_else(|| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(check)
    }

    fn analyze_buffer(&mut self, uri: &str, text: &str) -> Vec<Value> {
        let issues = self.spelling.issues(uri, text);
        let setting = std::env::var(prpl_constants::env::NO_CACHE).ok();
        let (diags, mut lsp_diags) = self.check_buffer(uri, text, &issues, setting.as_deref());
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let adv = self.advisories.evaluate(uri, text, now_ms);
        for item in &adv.items {
            lsp_diags.push(item.to_lsp_diagnostic());
        }
        self.diags.insert(uri.to_owned(), diags);
        self.spell_issues.insert(uri.to_owned(), issues);
        let mut params = json!({ "uri": uri, "diagnostics": lsp_diags });
        if let Some(version) = self.versions.get(uri) {
            params["version"] = json!(version);
        }
        vec![json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": params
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
        let Some(visible) = self.spelling.rename_sources(&self.docs, &uri) else {
            return Value::Null;
        };
        crate::rename::workspace_edit(&uri, &params["position"], &old_name, new_name, &visible)
            .unwrap_or(Value::Null)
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

    while let Some(bytes) = read_lsp_frame_bytes(&mut reader)? {
        let Ok(msg) = serde_json::from_slice::<Value>(&bytes) else {
            write_lsp_frame(
                &mut writer,
                &error_response(Value::Null, -32700, "Parse error"),
            )?;
            continue;
        };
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
                        vec![error_response(id, -32603, "Internal analysis error")]
                    }
                });
        for resp in responses {
            write_lsp_frame(&mut writer, &resp)?;
        }
    }
    Ok(())
}

fn read_lsp_frame_bytes<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>> {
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
    Ok(Some(buf))
}

/// Read one `Content-Length`-framed JSON-RPC payload.
pub fn read_lsp_frame<R: BufRead>(reader: &mut R) -> std::io::Result<Option<Value>> {
    let Some(buf) = read_lsp_frame_bytes(reader)? else {
        return Ok(None);
    };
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

fn error_response(id: Value, code: i64, message: impl Into<String>) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("jsonrpc".to_owned(), Value::String("2.0".to_owned()));
    map.insert("id".to_owned(), id);
    map.insert(
        "error".to_owned(),
        json!({ "code": code, "message": message.into() }),
    );
    Value::Object(map)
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
            "textDocumentSync": {"openClose":true,"change":1,"save":true},
            "completionProvider": { "triggerCharacters": [".", ":"] },
            "hoverProvider": true,
            "definitionProvider": true,
            "documentSymbolProvider": true,
            "codeActionProvider": true,
            "renameProvider": true,
            "documentFormattingProvider": true
        },
        "serverInfo": { "name": "prpl-lsp", "version": env!("CARGO_PKG_VERSION") }
    })
}

#[cfg(test)]
mod document_version_tests {
    use super::*;

    const URI: &str = "untitled:version.prpl";

    fn open(server: &mut LspServer, text: &str, version: Option<i64>) -> Vec<Value> {
        let mut document = json!({"uri":URI,"languageId":"prpl","text":text});
        if let Some(v) = version {
            document["version"] = json!(v);
        }
        server.handle_message(&json!({
            "jsonrpc":"2.0","method":"textDocument/didOpen",
            "params":{"textDocument":document}
        }))
    }

    fn change(server: &mut LspServer, text: &str, version: Option<i64>) -> Vec<Value> {
        let mut document = json!({"uri":URI});
        if let Some(v) = version {
            document["version"] = json!(v);
        }
        server.handle_message(&json!({
            "jsonrpc":"2.0","method":"textDocument/didChange",
            "params":{"textDocument":document,"contentChanges":[{"text":text}]}
        }))
    }

    fn check_publication(messages: &[Value], version: Option<i64>) {
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["method"], "textDocument/publishDiagnostics");
        let params = &messages[0]["params"];
        assert_eq!(params["uri"], URI);
        assert!(params["diagnostics"].is_array());
        assert_eq!(params.get("version").cloned(), version.map(Value::from));
    }

    #[test]
    fn query_reuses_identical_inputs_and_bypasses_only_on_one() {
        let mut server = LspServer::default();
        let text = "// performace performace\n";
        let issues = server.spelling.issues(URI, text);
        assert_eq!(issues.len(), 2);
        let first = server.check_buffer(URI, text, &issues[..1], None);
        assert_eq!(first.1[0]["range"]["start"]["character"], 3);
        for setting in [Some(""), Some("0")] {
            assert_eq!(server.check_buffer(URI, text, &issues[..1], setting), first);
        }
        let second = server.check_buffer(URI, text, &issues[1..], Some("1"));
        assert_eq!(second.1[0]["range"]["start"]["character"], 14);
        assert_eq!(server.hypergraph().edge_count(), 3);
        assert_eq!(server.check_buffer(URI, text, &issues[..1], None), first);
        assert_eq!(server.hypergraph().edges_for_key("status:hit").len(), 3);
        assert_eq!(server.check_buffer(URI, text, &issues[1..], None), second);
        assert_eq!(server.hypergraph().edges_for_key("status:miss").len(), 2);
    }

    fn initialized_server() -> LspServer {
        let mut server = LspServer::default();
        let _ = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}
        }));
        server
    }

    #[test]
    fn equal_versions_and_unversioned_echoes_do_not_replace_the_buffer_or_publish() {
        let mut server = initialized_server();
        check_publication(&open(&mut server, "print(1)", Some(7)), Some(7));
        assert!(change(&mut server, "print(2)", Some(7)).is_empty());
        assert!(change(&mut server, "print(1)", None).is_empty());
        assert!(change(&mut server, "print(3)", Some(6)).is_empty());
        assert_eq!(server.docs[URI], "print(1)");
        check_publication(&change(&mut server, "print(4)", Some(8)), Some(8));
        assert_eq!(server.docs[URI], "print(4)");
    }

    #[test]
    fn changed_unversioned_text_and_reopen_start_fresh_version_sequences() {
        let mut server = initialized_server();
        check_publication(&open(&mut server, "print(1)", Some(8)), Some(8));
        check_publication(&change(&mut server, "print(2)", None), None);
        check_publication(&change(&mut server, "print(3)", Some(2)), Some(2));
        // A client reconnect may send a replacement without a preceding close.
        check_publication(&open(&mut server, "print(4)", None), None);
        check_publication(&change(&mut server, "print(5)", Some(1)), Some(1));
        assert_eq!(server.docs[URI], "print(5)");
        let replies = server.handle_message(&json!({
            "jsonrpc":"2.0","method":"textDocument/didClose",
            "params":{"textDocument":{"uri":URI}}
        }));
        check_publication(&replies, None);
        assert_eq!(replies[0]["params"]["diagnostics"], json!([]));
        assert!(!server.docs.contains_key(URI));
        assert!(!server.versions.contains_key(URI));
        assert!(!server.diags.contains_key(URI));
        assert!(!server.spell_issues.contains_key(URI));
        assert!(change(&mut server, "print(6)", Some(2)).is_empty());
        check_publication(&open(&mut server, "print(7)", Some(1)), Some(1));
        assert_eq!(server.docs[URI], "print(7)");
    }
}
