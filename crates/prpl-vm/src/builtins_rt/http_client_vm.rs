//! Live outbound HTTP/1.1 client for `prpl-vm` (`http.get`, `http.post`,
//! `http.put`, `http.delete`, `http.request`), matching native C11 `{ status, headers, body, url }`.

use crate::value::Value;
use indexmap::IndexMap;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn http_err(msg: &str) -> Value {
    Value::Err {
        kind: "HttpError".to_owned(),
        message: msg.to_owned(),
        fields: BTreeMap::new(),
    }
}

fn parse_http_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("http://")?;
    let (host_port, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_owned()),
        None => (rest, "/".to_owned()),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_owned(), p.parse::<u16>().ok()?),
        None => (host_port.to_owned(), 80),
    };
    if host.is_empty() {
        return None;
    }
    Some((host, port, path))
}

fn unchunk_body(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(nl) = rest.find('\n') {
        let size_hex = rest[..nl].trim();
        let Ok(len) = usize::from_str_radix(size_hex, 16) else {
            break;
        };
        rest = &rest[nl + 1..];
        if len == 0 || rest.len() < len {
            break;
        }
        out.push_str(&rest[..len]);
        rest = &rest[len..];
        if let Some(after) = rest.strip_prefix("\r\n") {
            rest = after;
        }
    }
    out
}

fn parse_reply(raw: &str, url: &str) -> Value {
    let Some((head, body_raw)) = raw.split_once("\r\n\r\n") else {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    };
    let mut lines = head.split("\r\n");
    let Some(status_line) = lines.next() else {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    };
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|s| (100..=599).contains(s));
    let Some(status) = status else {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    };
    let mut hdrs = IndexMap::new();
    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            }
            hdrs.insert(key, Value::Text(val));
        }
    }
    let body = if chunked {
        unchunk_body(body_raw)
    } else {
        body_raw.to_owned()
    };
    let mut rec = IndexMap::new();
    rec.insert("status".to_owned(), Value::Int(status));
    rec.insert("body".to_owned(), Value::Text(body));
    rec.insert("headers".to_owned(), Value::Record(hdrs));
    rec.insert("url".to_owned(), Value::Text(url.to_owned()));
    Value::Record(rec)
}

/// Execute a live outbound HTTP/1.1 request over TCP.
pub(super) fn send_live_http(
    method: &str,
    url: &str,
    headers: Option<&IndexMap<String, Value>>,
    body: Option<&str>,
    timeout_ms: u64,
) -> Value {
    let Some((host, port, path)) = parse_http_url(url) else {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    };
    let timeout = Duration::from_millis(timeout_ms.max(100));
    let Ok(mut stream) = TcpStream::connect((host.as_str(), port)) else {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut wire =
        format!("{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n");
    if let Some(b) = body
        && !b.is_empty()
    {
        let _ = write!(wire, "Content-Length: {}\r\n", b.len());
    }
    if let Some(hdrs) = headers {
        for (k, v) in hdrs {
            let _ = write!(wire, "{k}: {}\r\n", crate::value::show_value(v));
        }
    }
    wire.push_str("\r\n");
    if let Some(b) = body {
        wire.push_str(b);
    }
    if stream.write_all(wire.as_bytes()).is_err() {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    }
    let mut raw = String::new();
    if stream.read_to_string(&mut raw).is_err() || raw.is_empty() {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    }
    parse_reply(&raw, url)
}
