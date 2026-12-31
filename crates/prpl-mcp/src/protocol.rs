//! NDJSON JSON-RPC 2.0 protocol framing, dispatch, and response size capping.

use crate::{McpServer, resources, tools};
use serde_json::{Value, json};

/// JSON-RPC 2.0 Parse error.
pub const ERR_PARSE: i64 = -32700;
/// JSON-RPC 2.0 Invalid Request.
pub const ERR_INVALID_REQUEST: i64 = -32600;
/// JSON-RPC 2.0 Method not found.
pub const ERR_METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC 2.0 Invalid params (also used for root-jail / traversal rejections).
pub const ERR_INVALID_PARAMS: i64 = -32602;
/// JSON-RPC 2.0 Internal error.
pub const ERR_INTERNAL: i64 = -32603;

/// Structured JSON-RPC error returned by tool and resource handlers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    /// Numeric JSON-RPC 2.0 error code.
    pub code: i64,
    /// Human-readable error message.
    pub message: String,
}

impl RpcError {
    /// Construct a new JSON-RPC error.
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Build a JSON-RPC 2.0 success response object.
pub fn ok_response(id: &Value, result: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

/// Build a JSON-RPC 2.0 error response object.
pub fn error_response(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
}

/// Dispatch one parsed JSON-RPC 2.0 message against `server`.
pub fn dispatch(server: &mut McpServer, msg: &Value) -> Option<Value> {
    let Some(obj) = msg.as_object() else {
        return Some(error_response(
            &Value::Null,
            ERR_INVALID_REQUEST,
            "JSON-RPC message must be an object",
        ));
    };
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return id.map(|req_id| {
            error_response(
                &req_id,
                ERR_INVALID_REQUEST,
                "missing string `method` field",
            )
        });
    };
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    if id.is_none() {
        if method == "notifications/initialized" {
            server.initialized = true;
        }
        return None;
    }
    let req_id = id.unwrap_or(Value::Null);
    let outcome = match method {
        "initialize" => Ok(handle_initialize(server)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::list_tools()),
        "tools/call" => tools::call_tool(server, &params),
        "resources/list" => Ok(resources::list_resources()),
        "resources/read" => resources::read_resource(server, &params),
        other => Err(RpcError::new(
            ERR_METHOD_NOT_FOUND,
            format!("unknown MCP method: {other}"),
        )),
    };
    Some(match outcome {
        Ok(result) => ok_response(&req_id, &result),
        Err(err) => error_response(&req_id, err.code, &err.message),
    })
}

fn handle_initialize(server: &mut McpServer) -> Value {
    server.initialized = true;
    json!({
        "protocolVersion": "2024-11-05",
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": { "subscribe": false, "listChanged": false },
        },
        "serverInfo": {
            "name": "prpl-mcp",
            "version": env!("CARGO_PKG_VERSION"),
        },
    })
}

/// Enforce the `max_bytes` response size cap with a deterministic truncation envelope.
pub fn cap_response_size(resp: Value, max_bytes: usize) -> Value {
    let encoded = serde_json::to_string(&resp).unwrap_or_default();
    if encoded.len() <= max_bytes {
        return resp;
    }
    let id = resp.get("id").cloned().unwrap_or(Value::Null);
    let budget = max_bytes.saturating_sub(512);
    let mut preview = encoded.into_bytes();
    preview.truncate(budget);
    let snippet = String::from_utf8_lossy(&preview).into_owned();
    ok_response(
        &id,
        &json!({
            "content": [{
                "type": "text",
                "text": snippet,
            }],
            "truncated": true,
            "max_bytes": max_bytes,
        }),
    )
}
