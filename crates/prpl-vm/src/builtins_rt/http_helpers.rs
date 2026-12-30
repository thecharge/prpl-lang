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
pub(crate) fn format_sse_wire(events: &Value) -> String {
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
fn push_sanitized_sse_field(out: &mut String, prefix: &str, value: &str) {
    out.push_str(prefix);
    for ch in value.chars() {
        let code = ch as u32;
        if (code >= 0x20 || ch == '\t') && code != 0x7F {
            out.push(ch);
        }
    }
    out.push('\n');
}

#[cfg(not(target_arch = "wasm32"))]
fn push_sse_data(out: &mut String, data: &str) {
    let bytes = data.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' || bytes[i] == b'\n' {
            out.push_str("data: ");
            out.push_str(&data[start..i]);
            out.push('\n');
            if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else {
            i += 1;
        }
    }
    out.push_str("data: ");
    out.push_str(&data[start..]);
    out.push_str("\n\n");
}

#[cfg(not(target_arch = "wasm32"))]
fn append_sse_item(out: &mut String, item: &Value) {
    match item {
        Value::Record(fields) => {
            if let Some(Value::Text(id) | Value::JsonText(id)) = fields.get("id") {
                push_sanitized_sse_field(out, "id: ", id);
            }
            if let Some(Value::Text(ev) | Value::JsonText(ev)) = fields.get("event") {
                push_sanitized_sse_field(out, "event: ", ev);
            }
            let data = match fields.get("data") {
                Some(Value::Text(s) | Value::JsonText(s)) => s.clone(),
                Some(v) => crate::value::show_value(v),
                None => String::new(),
            };
            push_sse_data(out, &data);
        }
        Value::Text(s) | Value::JsonText(s) => {
            push_sse_data(out, s);
        }
        other => {
            push_sse_data(out, &crate::value::show_value(other));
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
        let owned;
        let text = match item {
            Value::Text(s) | Value::JsonText(s) => s.as_str(),
            other => {
                owned = crate::value::show_value(other);
                owned.as_str()
            }
        };
        if !text.is_empty() {
            let _ = write!(out, "{:x}\r\n{text}\r\n", text.len());
        }
    }
    out.push_str("0\r\n\r\n");
    out
}

/// Extract live-stream metadata (`stream` or `sse` generator) and build its response head.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn take_live_stream_response(
    resp: &mut Value,
    reason: fn(i64) -> &'static str,
) -> Option<(crate::value::StreamOp, String, bool)> {
    let Value::Record(fields) = resp else {
        return None;
    };
    let status = match fields.get("status") {
        Some(Value::Int(s)) => *s,
        _ => 200,
    };
    if !(100..=599).contains(&status) {
        return None;
    }
    let is_chunked = matches!(fields.get("stream"), Some(Value::Stream(_)));
    let key = if is_chunked {
        "stream"
    } else if matches!(fields.get("sse"), Some(Value::Stream(_))) {
        "sse"
    } else {
        return None;
    };
    let head = if is_chunked {
        let ct = match fields.get("content_type") {
            Some(Value::Text(s) | Value::JsonText(s)) if !s.is_empty() => s.as_str(),
            _ => "application/octet-stream",
        };
        if !super::http_input::valid_header_value(ct) {
            return None;
        }
        format!(
            "HTTP/1.1 {status} {}\r\nContent-Type: {ct}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            reason(status)
        )
    } else {
        format!(
            "HTTP/1.1 {status} {}\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
            reason(status)
        )
    };
    let Some(Value::Stream(op)) = fields.insert(key.to_owned(), Value::Void) else {
        return None;
    };
    Some((*op, head, is_chunked))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn owasp_f05_sse_sanitizes_fields_and_splits_all_line_endings() {
        let mut rec = IndexMap::new();
        rec.insert(
            "id".to_owned(),
            Value::Text("1\t\r\nevent: evil\x00".into()),
        );
        rec.insert("event".to_owned(), Value::Text("msg\r\ndata: x\x7f".into()));
        rec.insert("data".to_owned(), Value::Text("l1\r\nl2\rl3\nl4\r".into()));
        let wire = format_sse_wire(&Value::Record(rec));
        assert_eq!(
            wire,
            "id: 1\tevent: evil\nevent: msgdata: x\ndata: l1\ndata: l2\ndata: l3\ndata: l4\ndata: \n\n"
        );

        let plain = format_sse_wire(&Value::Text("a\nb".into()));
        assert_eq!(plain, "data: a\ndata: b\n\n");

        let other = format_sse_wire(&Value::Int(42));
        assert_eq!(other, "data: 42\n\n");
    }

    #[test]
    fn owasp_f05_f18_live_stream_rejects_bad_status_and_ctl_content_type() {
        let reason = super::super::http_client_vm::status_reason;
        let make_stream = |status: i64, ct: &str| {
            let mut rec = IndexMap::new();
            rec.insert("status".to_owned(), Value::Int(status));
            rec.insert("content_type".to_owned(), Value::Text(ct.to_owned()));
            rec.insert(
                "stream".to_owned(),
                Value::Stream(Box::new(crate::value::StreamOp::HttpLines {
                    reader: std::sync::Arc::new(std::sync::Mutex::new(
                        super::super::http_client_vm::HttpStreamReader::empty(),
                    )),
                })),
            );
            Value::Record(rec)
        };
        assert!(take_live_stream_response(&mut make_stream(99, "text/plain"), reason).is_none());
        assert!(take_live_stream_response(&mut make_stream(600, "text/plain"), reason).is_none());
        assert!(
            take_live_stream_response(&mut make_stream(200, "text/plain\r\nX-Inject: 1"), reason)
                .is_none()
        );
        let (_, head_599, _) =
            take_live_stream_response(&mut make_stream(599, ""), reason).expect("599 ok");
        assert!(head_599.contains("Content-Type: application/octet-stream\r\n"));
    }
}
