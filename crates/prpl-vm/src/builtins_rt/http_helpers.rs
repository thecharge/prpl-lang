//! Ergonomic `std/http` response constructors and route-parameter helpers
//! (`http.json`, `http.text`, `http.sse`, `http.stream`, `http.params`, `http.with_params`).

use super::json_output;
use crate::value::Value;
use indexmap::IndexMap;
#[cfg(not(target_arch = "wasm32"))]
use std::fmt::Write;

/// Dispatch pure `std/http` response and route-parameter helpers.
pub(super) fn eval_http_builder(func: &str, args: &[Value]) -> Option<Value> {
    match func {
        "json" => Some(http_json_response(args)),
        "text" => Some(http_text_response(args)),
        "sse" => Some(http_sse_response(args)),
        "stream" => Some(http_stream_response(args)),
        "params" => Some(http_params(args)),
        "with_params" => Some(http_with_params(args)),
        _ => None,
    }
}

/// Build `{ status, content_type: "application/json", body: json.format(payload) }`.
pub(super) fn http_json_response(args: &[Value]) -> Value {
    let status = match args.first() {
        Some(Value::Int(s)) => *s,
        _ => 200,
    };
    let body = match args.get(1) {
        Some(Value::Text(s) | Value::JsonText(s)) => s.clone(),
        Some(val) => json_output::format(val),
        None => "null".to_owned(),
    };
    let mut rec = IndexMap::new();
    rec.insert("status".to_owned(), Value::Int(status));
    rec.insert(
        "content_type".to_owned(),
        Value::Text("application/json".to_owned()),
    );
    rec.insert("body".to_owned(), Value::Text(body));
    Value::Record(rec)
}

/// Build `{ status, content_type: "text/plain; charset=utf-8", body }`.
pub(super) fn http_text_response(args: &[Value]) -> Value {
    let status = match args.first() {
        Some(Value::Int(s)) => *s,
        _ => 200,
    };
    let body = match args.get(1) {
        Some(Value::Text(s) | Value::JsonText(s)) => s.clone(),
        Some(v) => crate::value::show_value(v),
        None => String::new(),
    };
    let mut rec = IndexMap::new();
    rec.insert("status".to_owned(), Value::Int(status));
    rec.insert(
        "content_type".to_owned(),
        Value::Text("text/plain; charset=utf-8".to_owned()),
    );
    rec.insert("body".to_owned(), Value::Text(body));
    Value::Record(rec)
}

/// Idempotent SSE response constructor: if already an SSE record, return as-is;
/// otherwise wrap into `{ status: 200, content_type: "text/event-stream", sse: events }`.
pub(super) fn http_sse_response(args: &[Value]) -> Value {
    if let Some(Value::Record(r)) = args.first()
        && r.contains_key("sse")
    {
        return Value::Record(r.clone());
    }
    let events = args.first().cloned().unwrap_or_else(|| Value::List(vec![]));
    let mut rec = IndexMap::new();
    rec.insert("status".to_owned(), Value::Int(200));
    rec.insert(
        "content_type".to_owned(),
        Value::Text("text/event-stream".to_owned()),
    );
    rec.insert("sse".to_owned(), events);
    Value::Record(rec)
}

/// Idempotent chunked stream response constructor.
pub(super) fn http_stream_response(args: &[Value]) -> Value {
    if let Some(Value::Record(r)) = args.first()
        && r.contains_key("stream")
    {
        return Value::Record(r.clone());
    }
    let chunks = args.first().cloned().unwrap_or_else(|| Value::List(vec![]));
    let content_type = match args.get(1) {
        Some(Value::Text(ct) | Value::JsonText(ct)) if !ct.is_empty() => ct.clone(),
        _ => "application/octet-stream".to_owned(),
    };
    let mut rec = IndexMap::new();
    rec.insert("status".to_owned(), Value::Int(200));
    rec.insert("content_type".to_owned(), Value::Text(content_type));
    rec.insert("stream".to_owned(), chunks);
    Value::Record(rec)
}

/// Extract `:name` and `**` parameters from `pattern` and `path`.
pub(super) fn extract_route_params(pattern: &str, path: &str) -> IndexMap<String, Value> {
    let mut out = IndexMap::new();
    let rule_tail = pattern.strip_prefix('/').unwrap_or(pattern);
    let req_tail = path.strip_prefix('/').unwrap_or(path);
    if rule_tail.is_empty() || req_tail.is_empty() {
        return out;
    }
    let rule_segs: Vec<&str> = rule_tail.split('/').collect();
    let req_segs: Vec<&str> = req_tail.split('/').collect();
    for (idx, part) in rule_segs.iter().enumerate() {
        if *part == "**" {
            let rest = req_segs.get(idx..).unwrap_or(&[]).join("/");
            out.insert("wildcard".to_owned(), Value::Text(rest));
            break;
        }
        let Some(val) = req_segs.get(idx) else {
            break;
        };
        if let Some(name) = part.strip_prefix(':')
            && !name.is_empty()
            && name != "int"
        {
            out.insert(name.to_owned(), Value::Text((*val).to_owned()));
        }
    }
    out
}

/// `http.params(pattern: text, path: text): record`
pub(super) fn http_params(args: &[Value]) -> Value {
    let pattern = match args.first() {
        Some(Value::Text(s) | Value::JsonText(s)) => s.as_str(),
        _ => "",
    };
    let path = match args.get(1) {
        Some(Value::Text(s) | Value::JsonText(s)) => s.as_str(),
        _ => "",
    };
    Value::Record(extract_route_params(pattern, path))
}

/// `http.with_params(req: record, pattern: text): record`
pub(super) fn http_with_params(args: &[Value]) -> Value {
    let mut rec = match args.first() {
        Some(Value::Record(r)) => r.clone(),
        _ => IndexMap::new(),
    };
    let pattern = match args.get(1) {
        Some(Value::Text(s) | Value::JsonText(s)) => s.as_str(),
        _ => "",
    };
    let path = match rec.get("path") {
        Some(Value::Text(s) | Value::JsonText(s)) => s.as_str(),
        _ => "",
    };
    let params = extract_route_params(pattern, path);
    rec.insert("params".to_owned(), Value::Record(params));
    Value::Record(rec)
}

/// Format an SSE event list into `event: ...\ndata: ...\n\n` wire bytes.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn format_sse_wire(events: &Value) -> String {
    let mut out = String::new();
    let items: &[Value] = match events {
        Value::List(v) => v.as_slice(),
        Value::InputList(v) => v.as_ref(),
        other => {
            append_sse_item(&mut out, other);
            return out;
        }
    };
    for item in items {
        append_sse_item(&mut out, item);
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn append_sse_item(out: &mut String, item: &Value) {
    match item {
        Value::Record(fields) => {
            if let Some(Value::Text(id) | Value::JsonText(id)) = fields.get("id") {
                out.push_str("id: ");
                out.push_str(id);
                out.push('\n');
            }
            if let Some(Value::Text(ev) | Value::JsonText(ev)) = fields.get("event") {
                out.push_str("event: ");
                out.push_str(ev);
                out.push('\n');
            }
            let data = match fields.get("data") {
                Some(Value::Text(s) | Value::JsonText(s)) => s.clone(),
                Some(v) => crate::value::show_value(v),
                None => String::new(),
            };
            for line in data.split('\n') {
                out.push_str("data: ");
                out.push_str(line);
                out.push('\n');
            }
            out.push('\n');
        }
        Value::Text(s) | Value::JsonText(s) => {
            out.push_str("data: ");
            out.push_str(s);
            out.push_str("\n\n");
        }
        other => {
            out.push_str("data: ");
            out.push_str(&crate::value::show_value(other));
            out.push_str("\n\n");
        }
    }
}

/// Format a chunked stream list into HTTP/1.1 chunked transfer-encoding wire bytes.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn format_chunked_wire(chunks: &Value) -> String {
    let mut out = String::new();
    let items: &[Value] = match chunks {
        Value::List(v) => v.as_slice(),
        Value::InputList(v) => v.as_ref(),
        other => {
            let text = crate::value::show_value(other);
            if !text.is_empty() {
                let _ = write!(out, "{:x}\r\n{text}\r\n", text.len());
            }
            out.push_str("0\r\n\r\n");
            return out;
        }
    };
    for item in items {
        let text = match item {
            Value::Text(s) | Value::JsonText(s) => s.as_str(),
            _ => continue,
        };
        if !text.is_empty() {
            let _ = write!(out, "{:x}\r\n{text}\r\n", text.len());
        }
    }
    out.push_str("0\r\n\r\n");
    out
}
