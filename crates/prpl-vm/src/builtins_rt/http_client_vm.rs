//! Live outbound HTTP/1.1 client for `prpl-vm` (`http.get`, `http.post`,
//! `http.put`, `http.delete`, `http.request`), matching native C11 `{ status, headers, body, url }`.

use super::http_pool::{Pool, ResponseMode};
use crate::value::Value;
use indexmap::IndexMap;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

fn http_err(msg: &str) -> Value {
    Value::Err {
        kind: "HttpError".to_owned(),
        message: msg.to_owned(),
        fields: BTreeMap::new(),
    }
}

pub(super) fn parse_http_url(url: &str) -> Option<(String, u16, String)> {
    let (rest, default_port) = if let Some(rest) = url.strip_prefix("https://") {
        (rest, 443)
    } else {
        (url.strip_prefix("http://")?, 80)
    };
    let (host_port, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_owned()),
        None => (rest, "/".to_owned()),
    };
    let (host, port) = if let Some(inner) = host_port.strip_prefix('[') {
        let close = inner.find(']')?;
        let h = inner[..close].to_owned();
        let rest_p = &inner[close + 1..];
        let p = if let Some(p_str) = rest_p.strip_prefix(':') {
            p_str.parse::<u16>().ok()?
        } else if rest_p.is_empty() {
            default_port
        } else {
            return None;
        };
        (h, p)
    } else {
        match host_port.rsplit_once(':') {
            Some((h, p)) => (h.to_owned(), p.parse::<u16>().ok()?),
            None => (host_port.to_owned(), default_port),
        }
    };
    if host.is_empty() {
        return None;
    }
    Some((host, port, path))
}

const STATUS_REASONS: &[(i64, &str)] = &[
    (200, "OK"),
    (201, "Created"),
    (202, "Accepted"),
    (204, "No Content"),
    (301, "Moved Permanently"),
    (302, "Found"),
    (303, "See Other"),
    (304, "Not Modified"),
    (307, "Temporary Redirect"),
    (308, "Permanent Redirect"),
    (400, "Bad Request"),
    (401, "Unauthorized"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (405, "Method Not Allowed"),
    (409, "Conflict"),
    (413, "Payload Too Large"),
    (429, "Too Many Requests"),
    (500, "Internal Server Error"),
    (501, "Not Implemented"),
    (502, "Bad Gateway"),
    (503, "Service Unavailable"),
];

pub(super) fn status_reason(status: i64) -> &'static str {
    STATUS_REASONS
        .iter()
        .find(|(c, _)| *c == status)
        .map_or("", |(_, s)| *s)
}

fn resolve_redirect_url(base_url: &str, location: &str) -> String {
    if location.starts_with("http://") || location.starts_with("https://") {
        return location.to_owned();
    }
    let scheme_end = base_url.find("://").map_or(0, |i| i + 3);
    let origin_end = base_url[scheme_end..]
        .find('/')
        .map_or(base_url.len(), |i| scheme_end + i);
    let origin = &base_url[..origin_end];
    if location.starts_with('/') {
        format!("{origin}{location}")
    } else {
        format!("{origin}/{location}")
    }
}

fn enrich_fetch_response(mut resp: Value, final_url: &str, redirected: bool) -> Value {
    if let Value::Record(ref mut rec) = resp {
        let status = match rec.get("status") {
            Some(Value::Int(s)) => *s,
            _ => 0,
        };
        rec.insert("ok".to_owned(), Value::Bool((200..=299).contains(&status)));
        rec.insert(
            "status_text".to_owned(),
            Value::Text(status_reason(status).to_owned()),
        );
        rec.insert("url".to_owned(), Value::Text(final_url.to_owned()));
        rec.insert("redirected".to_owned(), Value::Bool(redirected));
        rec.insert("body_used".to_owned(), Value::Bool(false));
    }
    resp
}

struct FetchOpts<'a> {
    method: String,
    headers: Option<&'a IndexMap<String, Value>>,
    body: Option<String>,
    timeout_ms: u64,
    redirect_mode: &'a str,
    max_redirects: usize,
}

fn parse_fetch_opts(init: Option<&IndexMap<String, Value>>) -> FetchOpts<'_> {
    let method = init
        .and_then(|m| m.get("method"))
        .and_then(|v| match v {
            Value::Text(s) | Value::JsonText(s) if !s.is_empty() => Some(s.to_ascii_uppercase()),
            _ => None,
        })
        .unwrap_or_else(|| "GET".to_owned());
    let headers = init.and_then(|m| match m.get("headers") {
        Some(Value::Record(h)) => Some(h),
        _ => None,
    });
    let body = init.and_then(|m| m.get("body")).and_then(|v| match v {
        Value::Null | Value::Void => None,
        Value::Text(s) | Value::JsonText(s) => Some(s.clone()),
        other => Some(crate::value::show_value(other)),
    });
    let timeout_ms = init
        .and_then(|m| match m.get("timeout_ms") {
            Some(Value::Int(ms)) if *ms > 0 => u64::try_from(*ms).ok(),
            _ => None,
        })
        .unwrap_or(5000);
    let redirect_mode = init
        .and_then(|m| match m.get("redirect") {
            Some(Value::Text(s) | Value::JsonText(s)) => Some(s.as_str()),
            _ => None,
        })
        .unwrap_or("follow");
    let max_redirects = init
        .and_then(|m| match m.get("max_redirects") {
            Some(Value::Int(n)) if *n >= 0 => usize::try_from(*n).ok(),
            _ => None,
        })
        .unwrap_or(10);
    FetchOpts {
        method,
        headers,
        body,
        timeout_ms,
        redirect_mode,
        max_redirects,
    }
}

fn extract_redirect_location(rec: &IndexMap<String, Value>) -> Option<(i64, String)> {
    let status = match rec.get("status") {
        Some(Value::Int(s)) => *s,
        _ => return None,
    };
    if !matches!(status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let Value::Record(hm) = rec.get("headers")? else {
        return None;
    };
    match hm.get("location") {
        Some(Value::Text(s) | Value::JsonText(s)) if !s.is_empty() => Some((status, s.clone())),
        _ => None,
    }
}

/// WHATWG Fetch / Undici-compatible outbound HTTP/1.1 client with redirect handling.
pub(super) fn send_fetch(
    pool: &mut Pool,
    url: &str,
    init: Option<&IndexMap<String, Value>>,
) -> Value {
    let mut opts = parse_fetch_opts(init);
    let base64 = matches!(
        init.and_then(|m| m.get("response_base64")),
        Some(Value::Bool(true))
    );
    let mut cur_url = url.to_owned();
    let mut redirected = false;
    for hop in 0..=opts.max_redirects {
        let resp = exchange_body(
            pool,
            &opts.method,
            ResponseMode {
                url: &cur_url,
                base64,
            },
            opts.headers,
            opts.body.as_deref(),
            opts.timeout_ms,
        );
        let Value::Record(ref rec) = resp else {
            return resp;
        };
        let Some((status, loc)) = extract_redirect_location(rec) else {
            return enrich_fetch_response(resp, &cur_url, redirected);
        };
        if opts.redirect_mode == "manual" {
            return enrich_fetch_response(resp, &cur_url, redirected);
        }
        if opts.redirect_mode == "error" || hop == opts.max_redirects {
            return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
        }
        cur_url = resolve_redirect_url(&cur_url, &loc);
        redirected = true;
        if matches!(status, 301..=303) {
            "GET".clone_into(&mut opts.method);
            opts.body = None;
        }
    }
    http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE)
}

/// Fetch and split response body into streamed lines/chunks.
pub(super) fn send_fetch_stream(
    pool: &mut Pool,
    url: &str,
    init: Option<&IndexMap<String, Value>>,
) -> Value {
    let resp = send_fetch(pool, url, init);
    let Value::Record(ref rec) = resp else {
        return resp;
    };
    let body = match rec.get("body") {
        Some(Value::Text(s) | Value::JsonText(s)) => s.as_str(),
        _ => "",
    };
    let chunks = body
        .lines()
        .map(|l| Value::Text(l.trim_end_matches('\r').to_owned()))
        .collect();
    Value::List(chunks)
}

/// Execute a live outbound HTTP/1.1 request over TCP.
pub(super) fn send_live_http(
    pool: &mut Pool,
    method: &str,
    url: &str,
    headers: Option<&IndexMap<String, Value>>,
    body: Option<&str>,
    timeout_ms: u64,
) -> Value {
    exchange_body(
        pool,
        method,
        ResponseMode { url, base64: false },
        headers,
        body,
        timeout_ms,
    )
}

fn exchange_body(
    pool: &mut Pool,
    method: &str,
    mode: ResponseMode<'_>,
    headers: Option<&IndexMap<String, Value>>,
    body: Option<&str>,
    timeout_ms: u64,
) -> Value {
    let Some((host, port, path)) = parse_http_url(mode.url) else {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    };
    let timeout = Duration::from_millis(timeout_ms.max(100));
    let mut wire =
        format!("{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: keep-alive\r\n");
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
    pool.exchange(&host, port, method, wire.as_bytes(), timeout, mode)
        .unwrap_or_else(|| http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
}
