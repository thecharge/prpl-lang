//! Read-only MCP resources (`prpl://kb/{topic}`, `prpl://diag/{code}`, `prpl://workspace/manifest`).

use crate::McpServer;
use crate::protocol::{ERR_INVALID_PARAMS, RpcError};
use serde_json::{Value, json};

const EMBEDDED_KB_JSON: &str = include_str!("../../../docs/kb.json");

/// Return the static MCP resource template catalog.
pub fn list_resources() -> Value {
    json!({
        "resources": [
            {
                "uri": "prpl://workspace/manifest",
                "name": "Workspace Manifest",
                "description": "Read-only pkg.toml manifest at the jailed workspace root",
                "mimeType": "application/toml",
            },
            {
                "uri": "prpl://diag/{code}",
                "name": "Diagnostic Reference",
                "description": "Normative PRPL diagnostic entry by code (e.g. E001, W001, F002)",
                "mimeType": "application/json",
            },
            {
                "uri": "prpl://kb/{topic}",
                "name": "PRPL Knowledge Base Topic",
                "description": "Embedded PRPL language knowledge base topic lookup",
                "mimeType": "application/json",
            },
        ]
    })
}

/// Handle `resources/read` for supported `prpl://` URIs.
pub fn read_resource(server: &McpServer, params: &Value) -> Result<Value, RpcError> {
    let uri = params
        .get("uri")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::new(ERR_INVALID_PARAMS, "missing string `uri` parameter"))?;
    if uri == "prpl://workspace/manifest" {
        return read_manifest(server, uri);
    }
    if let Some(code) = uri.strip_prefix("prpl://diag/") {
        return read_diag(uri, code);
    }
    if let Some(topic) = uri.strip_prefix("prpl://kb/") {
        return read_kb(uri, topic);
    }
    Err(RpcError::new(
        ERR_INVALID_PARAMS,
        format!("unsupported resource URI: {uri}"),
    ))
}

fn read_manifest(server: &McpServer, uri: &str) -> Result<Value, RpcError> {
    let manifest_path =
        crate::jail::resolve_jailed_path(server.root(), prpl_constants::MANIFEST_FILE)?;
    let text = std::fs::read_to_string(&manifest_path).map_err(|err| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("cannot read workspace manifest: {err}"),
        )
    })?;
    Ok(json!({
        "contents": [{
            "uri": uri,
            "mimeType": "application/toml",
            "text": text,
        }]
    }))
}

fn read_diag(uri: &str, code: &str) -> Result<Value, RpcError> {
    let normalized = code.trim().to_ascii_uppercase();
    let entry = prpl_diag::lookup_code(&normalized).ok_or_else(|| {
        RpcError::new(
            ERR_INVALID_PARAMS,
            format!("unknown PRPL diagnostic code: {code}"),
        )
    })?;
    let payload = json!({
        "code": entry.code,
        "severity": entry.severity,
        "summary": entry.summary,
        "rule": entry.rule,
    });
    Ok(json!({
        "contents": [{
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&payload).unwrap_or_default(),
        }]
    }))
}

fn read_kb(uri: &str, topic: &str) -> Result<Value, RpcError> {
    let needle = topic.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Err(RpcError::new(ERR_INVALID_PARAMS, "empty kb topic"));
    }
    let docs = prpl_lsp::parse_kb_json(EMBEDDED_KB_JSON);
    let matches: Vec<Value> = docs
        .into_iter()
        .filter(|d| {
            d.title.to_ascii_lowercase().contains(&needle)
                || d.summary.to_ascii_lowercase().contains(&needle)
        })
        .take(10)
        .map(|d| {
            json!({
                "title": d.title,
                "summary": d.summary,
            })
        })
        .collect();
    if matches.is_empty() {
        return Err(RpcError::new(
            ERR_INVALID_PARAMS,
            format!("unknown PRPL KB topic: {topic}"),
        ));
    }
    Ok(json!({
        "contents": [{
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&matches).unwrap_or_default(),
        }]
    }))
}
