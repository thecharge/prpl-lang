//! Live outbound HTTP/1.1 client for `prpl-vm` (`http.get`, `http.post`,
//! `http.put`, `http.delete`, `http.request`), matching native C11 `{ status, headers, body, url }`.

use super::http_pool::{OpenedStream, Pool, ResponseMode};
use super::http_transport::Connection;
use crate::value::{StreamOp, Value};
use indexmap::IndexMap;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_STREAM_LINE_BYTES: usize = 1024 * 1024;
const MAX_CHUNK_HEADER_BYTES: usize = 8 * 1024;
const MAX_STREAM_BODY_BYTES: usize = prpl_constants::memory::MAX_BODY_BYTES;

fn http_err(msg: &str) -> Value {
    Value::Err {
        kind: "HttpError".to_owned(),
        message: msg.to_owned(),
        fields: BTreeMap::new(),
    }
}

fn parse_host_and_port(host_port: &str, default_port: u16) -> Option<(String, u16)> {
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
    if host.is_empty() || port == 0 || host.contains('@') {
        return None;
    }
    Some((host, port))
}

pub(super) fn parse_http_url(url: &str) -> Option<(String, u16, String)> {
    if url.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return None;
    }
    let clean = url.split_once('#').map_or(url, |(before, _)| before);
    if clean.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return None;
    }
    let (rest, default_port) = if let Some(rest) = clean.strip_prefix("https://") {
        (rest, 443)
    } else {
        (clean.strip_prefix("http://")?, 80)
    };
    let (host_port, path) = match rest.find(['/', '?']) {
        Some(i) if rest.as_bytes()[i] == b'?' => (&rest[..i], format!("/{}", &rest[i..])),
        Some(i) => (&rest[..i], rest[i..].to_owned()),
        None => (rest, "/".to_owned()),
    };
    let (host, port) = parse_host_and_port(host_port, default_port)?;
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

fn url_origin(url: &str) -> Option<(&'static str, String, u16)> {
    let scheme = if url.starts_with("https://") {
        "https"
    } else if url.starts_with("http://") {
        "http"
    } else {
        return None;
    };
    let (host, port, _) = parse_http_url(url)?;
    Some((scheme, host.to_ascii_lowercase(), port))
}

pub(super) fn same_origin(a: &str, b: &str) -> bool {
    url_origin(a).is_some_and(|oa| url_origin(b).is_some_and(|ob| oa == ob))
}

fn is_sensitive_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization" | "proxy-authorization" | "cookie" | "api-key"
    )
}

fn strip_sensitive_headers(headers: &IndexMap<String, Value>) -> IndexMap<String, Value> {
    headers
        .iter()
        .filter(|(k, _)| !is_sensitive_header(k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

pub(super) fn resolve_redirect_url(base_url: &str, location: &str) -> Option<String> {
    if location.is_empty() || location.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return None;
    }
    let resolved = if let Some(rest) = location.strip_prefix("//") {
        let scheme = if base_url.starts_with("https://") {
            "https"
        } else if base_url.starts_with("http://") {
            "http"
        } else {
            return None;
        };
        format!("{scheme}://{rest}")
    } else if location.starts_with("http://") || location.starts_with("https://") {
        location.to_owned()
    } else if location
        .split(['/', '?', '#'])
        .next()
        .is_some_and(|seg| seg.contains(':'))
    {
        return None;
    } else {
        let scheme_end = base_url.find("://")? + 3;
        let origin_end = base_url[scheme_end..]
            .find(['/', '?', '#'])
            .map_or(base_url.len(), |i| scheme_end + i);
        let origin = &base_url[..origin_end];
        if location.starts_with('/') {
            format!("{origin}{location}")
        } else {
            format!("{origin}/{location}")
        }
    };
    parse_http_url(&resolved)?;
    Some(resolved)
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
    let mut stripped_headers: Option<IndexMap<String, Value>> = None;
    for hop in 0..=opts.max_redirects {
        let active_headers = stripped_headers.as_ref().or(opts.headers);
        let resp = exchange_body(
            pool,
            &opts.method,
            ResponseMode {
                url: &cur_url,
                base64,
            },
            active_headers,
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
        let Some(next_url) = resolve_redirect_url(&cur_url, &loc) else {
            return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
        };
        if !same_origin(&cur_url, &next_url)
            && let Some(hdrs) = active_headers
        {
            stripped_headers = Some(strip_sensitive_headers(hdrs));
        }
        cur_url = next_url;
        redirected = true;
        if matches!(status, 301..=303) {
            "GET".clone_into(&mut opts.method);
            opts.body = None;
        }
    }
    http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE)
}

enum HttpBodyMode {
    Empty,
    CloseDelimited,
    ContentLength(usize),
    Chunked {
        chunk_rem: usize,
        need_crlf: bool,
        eof: bool,
    },
}

struct LiveHttpBody {
    reader: BufReader<Connection>,
    mode: HttpBodyMode,
    buf: Vec<u8>,
    total_read: usize,
}

/// Live incremental HTTP response line reader backing `StreamOp::HttpLines`.
pub struct HttpStreamReader {
    inner: Option<LiveHttpBody>,
}

impl std::fmt::Debug for HttpStreamReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HttpStreamReader")
    }
}

impl HttpStreamReader {
    #[cfg(test)]
    pub(super) fn empty() -> Self {
        Self { inner: None }
    }

    fn from_opened(opened: OpenedStream, head_only: bool) -> Self {
        let no_body = head_only || matches!(opened.status, 204 | 304);
        let mode = if no_body {
            HttpBodyMode::Empty
        } else if opened.chunked {
            HttpBodyMode::Chunked {
                chunk_rem: 0,
                need_crlf: false,
                eof: false,
            }
        } else if let Some(len) = opened.length {
            HttpBodyMode::ContentLength(len)
        } else {
            HttpBodyMode::CloseDelimited
        };
        Self {
            inner: Some(LiveHttpBody {
                reader: opened.reader,
                mode,
                buf: Vec::new(),
                total_read: 0,
            }),
        }
    }

    pub(crate) fn next_line(&mut self) -> Option<String> {
        let body = self.inner.as_mut()?;
        let line = match body.mode {
            HttpBodyMode::Empty => None,
            HttpBodyMode::CloseDelimited => read_close_line(&mut body.reader, &mut body.total_read),
            HttpBodyMode::ContentLength(ref mut rem) => {
                read_fixed_line(&mut body.reader, rem, &mut body.buf, &mut body.total_read)
            }
            HttpBodyMode::Chunked {
                ref mut chunk_rem,
                ref mut need_crlf,
                ref mut eof,
            } => read_chunked_line(
                &mut body.reader,
                chunk_rem,
                need_crlf,
                eof,
                &mut body.buf,
                &mut body.total_read,
            ),
        };
        if line.is_none() {
            self.inner = None;
        }
        line
    }
}

fn pop_buf_line(buf: &mut Vec<u8>, eof: bool) -> Option<String> {
    if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
        let mut raw: Vec<u8> = buf.drain(..=pos).collect();
        raw.pop();
        if raw.last() == Some(&b'\r') {
            raw.pop();
        }
        return Some(String::from_utf8_lossy(&raw).into_owned());
    }
    if eof && !buf.is_empty() {
        let mut raw = std::mem::take(buf);
        if raw.last() == Some(&b'\r') {
            raw.pop();
        }
        return Some(String::from_utf8_lossy(&raw).into_owned());
    }
    None
}

fn read_close_line(reader: &mut impl BufRead, total_read: &mut usize) -> Option<String> {
    let mut raw = Vec::new();
    let max_bytes = MAX_STREAM_LINE_BYTES.min(MAX_STREAM_BODY_BYTES.saturating_sub(*total_read));
    if max_bytes == 0 {
        return None;
    }
    let n = reader
        .take((max_bytes as u64) + 1)
        .read_until(b'\n', &mut raw)
        .ok()?;
    if n == 0 {
        return None;
    }
    if raw.len() > max_bytes && !raw.ends_with(b"\n") {
        return None;
    }
    *total_read = total_read.saturating_add(n);
    if raw.last() == Some(&b'\n') {
        raw.pop();
    }
    if raw.last() == Some(&b'\r') {
        raw.pop();
    }
    Some(String::from_utf8_lossy(&raw).into_owned())
}

fn read_fixed_line(
    reader: &mut impl BufRead,
    rem: &mut usize,
    buf: &mut Vec<u8>,
    total_read: &mut usize,
) -> Option<String> {
    loop {
        if let Some(line) = pop_buf_line(buf, *rem == 0) {
            return Some(line);
        }
        if *rem == 0 {
            return None;
        }
        let Ok(avail) = reader.fill_buf() else {
            *rem = 0;
            return pop_buf_line(buf, true);
        };
        if avail.is_empty() {
            *rem = 0;
            return pop_buf_line(buf, true);
        }
        let take = avail.len().min(*rem);
        let nl = avail[..take].iter().position(|&b| b == b'\n');
        let consume = nl.map_or(take, |i| i + 1);
        if buf.len().saturating_add(consume) > MAX_STREAM_LINE_BYTES
            || total_read.saturating_add(consume) > MAX_STREAM_BODY_BYTES
        {
            *rem = 0;
            buf.clear();
            return None;
        }
        buf.extend_from_slice(&avail[..consume]);
        reader.consume(consume);
        *rem -= consume;
        *total_read += consume;
    }
}

fn read_chunk_header(reader: &mut impl BufRead, need_crlf: &mut bool) -> Option<usize> {
    if *need_crlf {
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).ok()?;
        if crlf != [b'\r', b'\n'] {
            return None;
        }
        *need_crlf = false;
    }
    let mut hdr = String::new();
    let n = reader
        .take(MAX_CHUNK_HEADER_BYTES as u64)
        .read_line(&mut hdr)
        .ok()?;
    if n == 0 || !hdr.ends_with("\r\n") {
        return None;
    }
    let hex = hdr.trim_end_matches(['\r', '\n']).split(';').next()?.trim();
    if hex.is_empty() {
        return None;
    }
    let sz = usize::from_str_radix(hex, 16).ok()?;
    (sz <= MAX_STREAM_BODY_BYTES).then_some(sz)
}

fn read_chunked_line(
    reader: &mut impl BufRead,
    chunk_rem: &mut usize,
    need_crlf: &mut bool,
    eof: &mut bool,
    buf: &mut Vec<u8>,
    total_read: &mut usize,
) -> Option<String> {
    loop {
        if let Some(line) = pop_buf_line(buf, *eof) {
            return Some(line);
        }
        if *eof {
            return None;
        }
        if *chunk_rem == 0 {
            match read_chunk_header(reader, need_crlf) {
                Some(0) | None => {
                    *eof = true;
                    continue;
                }
                Some(sz) => {
                    *chunk_rem = sz;
                    *need_crlf = true;
                }
            }
        }
        let Ok(avail) = reader.fill_buf() else {
            *eof = true;
            continue;
        };
        if avail.is_empty() {
            *eof = true;
            continue;
        }
        let take = avail.len().min(*chunk_rem);
        let nl = avail[..take].iter().position(|&b| b == b'\n');
        let consume = nl.map_or(take, |i| i + 1);
        if buf.len().saturating_add(consume) > MAX_STREAM_LINE_BYTES
            || total_read.saturating_add(consume) > MAX_STREAM_BODY_BYTES
        {
            *eof = true;
            buf.clear();
            return None;
        }
        buf.extend_from_slice(&avail[..consume]);
        reader.consume(consume);
        *chunk_rem -= consume;
        *total_read += consume;
    }
}

pub(super) fn build_request_wire(
    method: &str,
    host: &str,
    port: u16,
    path: &str,
    headers: Option<&IndexMap<String, Value>>,
    body: Option<&str>,
    connection: &str,
) -> Option<String> {
    if !super::http_input::valid_token(method)
        || host.is_empty()
        || port == 0
        || host.bytes().any(|b| b <= 0x20 || b == 0x7F)
        || path.bytes().any(|b| b <= 0x20 || b == 0x7F)
    {
        return None;
    }
    let mut wire =
        format!("{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: {connection}\r\n");
    if let Some(b) = body
        && !b.is_empty()
    {
        let _ = write!(wire, "Content-Length: {}\r\n", b.len());
    }
    if let Some(hdrs) = headers {
        for (k, v) in hdrs {
            if !super::http_input::valid_token(k) {
                return None;
            }
            let val = crate::value::show_value(v);
            if !super::http_input::valid_header_value(&val) {
                return None;
            }
            let _ = write!(wire, "{k}: {val}\r\n");
        }
    }
    wire.push_str("\r\n");
    if let Some(b) = body {
        wire.push_str(b);
    }
    Some(wire)
}

fn redirect_location(status: i64, headers: &IndexMap<String, Value>) -> Option<String> {
    if !matches!(status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    match headers.get("location") {
        Some(Value::Text(s) | Value::JsonText(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// Open a live incremental HTTP/1.1 response stream yielding lines as they arrive.
pub(super) fn send_fetch_stream(
    pool: &mut Pool,
    url: &str,
    init: Option<&IndexMap<String, Value>>,
) -> Value {
    let mut opts = parse_fetch_opts(init);
    let timeout = Duration::from_millis(opts.timeout_ms.max(100));
    let mut cur_url = url.to_owned();
    let mut stripped_headers: Option<IndexMap<String, Value>> = None;
    for hop in 0..=opts.max_redirects {
        let Some((host, port, path)) = parse_http_url(&cur_url) else {
            return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
        };
        let active_headers = stripped_headers.as_ref().or(opts.headers);
        let Some(wire) = build_request_wire(
            &opts.method,
            &host,
            port,
            &path,
            active_headers,
            opts.body.as_deref(),
            "close",
        ) else {
            return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
        };
        let Some(opened) = pool.open_stream(&host, port, &cur_url, wire.as_bytes(), timeout) else {
            return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
        };
        if opts.redirect_mode != "manual"
            && let Some(loc) = redirect_location(opened.status, &opened.headers)
        {
            if opts.redirect_mode == "error" || hop == opts.max_redirects {
                return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
            }
            let Some(next_url) = resolve_redirect_url(&cur_url, &loc) else {
                return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
            };
            if !same_origin(&cur_url, &next_url)
                && let Some(hdrs) = active_headers
            {
                stripped_headers = Some(strip_sensitive_headers(hdrs));
            }
            cur_url = next_url;
            if matches!(opened.status, 301..=303) {
                "GET".clone_into(&mut opts.method);
                opts.body = None;
            }
            continue;
        }
        let reader = HttpStreamReader::from_opened(opened, opts.method == "HEAD");
        return Value::Stream(Box::new(StreamOp::HttpLines {
            reader: Arc::new(Mutex::new(reader)),
        }));
    }
    http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE)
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
    let Some(wire) = build_request_wire(method, &host, port, &path, headers, body, "keep-alive")
    else {
        return http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE);
    };
    pool.exchange(&host, port, method, wire.as_bytes(), timeout, mode)
        .unwrap_or_else(|| http_err(prpl_diag::native::HTTP_CLIENT_UNAVAILABLE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn owasp_f04_validates_url_method_and_outbound_headers() {
        assert_eq!(
            parse_http_url("https://example.com/a/b#section one"),
            Some(("example.com".into(), 443, "/a/b".into()))
        );
        assert_eq!(
            parse_http_url("http://example.com?k=v#frag"),
            Some(("example.com".into(), 80, "/?k=v".into()))
        );
        for bad in [
            "http://example.com:0/a",
            "http://[::1]:0/a",
            "http://example.com/a\r\nEvil: 1",
            "http://example.com/a b",
            "http://example.com/a\x00",
            "http://example.com/a\x7f",
            "http://example.com/a#f\r\n",
            "http://example.com/a#f\x7f",
            "http://user@example.com/",
        ] {
            assert_eq!(parse_http_url(bad), None, "expected None for {bad:?}");
        }

        assert!(build_request_wire("GET", "example.com", 80, "/", None, None, "close").is_some());
        for (m, h, p, path) in [
            ("", "example.com", 80, "/"),
            ("GET\r\n", "example.com", 80, "/"),
            ("GET HTTP", "example.com", 80, "/"),
            ("G(E)T", "example.com", 80, "/"),
            ("GET", "", 80, "/"),
            ("GET", "example.com", 0, "/"),
            ("GET", "a b", 80, "/"),
            ("GET", "a\x01", 80, "/"),
            ("GET", "a\x7f", 80, "/"),
            ("GET", "example.com", 80, "/a b"),
            ("GET", "example.com", 80, "/a\x01"),
            ("GET", "example.com", 80, "/a\x7f"),
        ] {
            assert!(build_request_wire(m, h, p, path, None, None, "close").is_none());
        }
        let mut bad_h = IndexMap::new();
        bad_h.insert("X-Ok".into(), Value::Text("v\r\nInjected: 1".into()));
        assert!(
            build_request_wire("GET", "example.com", 80, "/", Some(&bad_h), None, "close")
                .is_none()
        );
        let mut bad_k = IndexMap::new();
        bad_k.insert("Bad Name".into(), Value::Text("v".into()));
        assert!(
            build_request_wire("GET", "example.com", 80, "/", Some(&bad_k), None, "close")
                .is_none()
        );
        let mut ok_h = IndexMap::new();
        ok_h.insert("X-Tab".into(), Value::Text("a\tb".into()));
        assert!(
            build_request_wire(
                "POST",
                "example.com",
                80,
                "/",
                Some(&ok_h),
                Some("hi"),
                "close"
            )
            .is_some()
        );
    }

    #[test]
    fn owasp_f06_redirect_url_and_origin_rules() {
        assert_eq!(
            resolve_redirect_url("https://a.test/x", "//b.test/y").as_deref(),
            Some("https://b.test/y")
        );
        assert_eq!(
            resolve_redirect_url("http://a.test/x", "//b.test/y").as_deref(),
            Some("http://b.test/y")
        );
        assert_eq!(
            resolve_redirect_url("http://a.test/x", "https://b.test/y").as_deref(),
            Some("https://b.test/y")
        );
        assert_eq!(
            resolve_redirect_url("http://a.test/x", "rel").as_deref(),
            Some("http://a.test/rel")
        );
        for (base, loc) in [
            ("https://a.test/x", "file:///etc/passwd"),
            ("https://a.test/x", "javascript:alert(1)"),
            ("https://a.test/x", "ftp://evil.test/f"),
            ("https://a.test/x", "data:text/plain,hi"),
            ("https://a.test/x", "/ok\r\nEvil: 1"),
            ("https://a.test/x", "/ok\x01"),
            ("https://a.test/x", "/ok\x7f"),
            ("https://a.test/x", "/ok space"),
            ("https://a.test/x", ""),
            ("ftp://a.test/x", "//b.test/y"),
            ("badbase", "/rel"),
        ] {
            assert_eq!(resolve_redirect_url(base, loc), None);
        }
        assert!(same_origin(
            "http://Example.COM:80/a",
            "http://example.com/b"
        ));
        assert!(same_origin("https://A.test/x", "https://a.test:443/y"));
        assert!(!same_origin("http://a.test/x", "https://a.test/x"));
        assert!(!same_origin("http://a.test:8080/x", "http://a.test:8081/x"));
        assert!(!same_origin("ftp://a.test/x", "ftp://a.test/x"));
    }

    #[test]
    fn owasp_f06_cross_origin_redirect_strips_sensitive_headers() {
        let srv_b = TcpListener::bind("127.0.0.1:0").expect("bind b");
        let port_b = srv_b.local_addr().expect("addr b").port();
        let srv_a = TcpListener::bind("127.0.0.1:0").expect("bind a");
        let port_a = srv_a.local_addr().expect("addr a").port();
        let tb = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = srv_b.accept().expect("accept b");
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{raw}",
                        raw.len()
                    )
                    .as_bytes(),
                );
            }
        });
        let ta = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = srv_a.accept().expect("accept a");
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port_b}/dst\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .as_bytes(),
                );
            }
        });
        let cfg = crate::VmConfig::default();
        let mut pool = Pool::new(&cfg);
        let mut hdrs = IndexMap::new();
        hdrs.insert("Authorization".into(), Value::Text("Bearer secret".into()));
        hdrs.insert("Proxy-Authorization".into(), Value::Text("Basic x".into()));
        hdrs.insert("Cookie".into(), Value::Text("sid=secret".into()));
        hdrs.insert("Api-Key".into(), Value::Text("k123".into()));
        hdrs.insert("X-Keep".into(), Value::Text("yes".into()));
        let mut init = IndexMap::new();
        init.insert("headers".into(), Value::Record(hdrs));

        let resp = send_fetch(
            &mut pool,
            &format!("http://127.0.0.1:{port_a}/go"),
            Some(&init),
        );
        let Value::Record(rec) = resp else {
            panic!("expected record");
        };
        let Value::Text(seen) = &rec["body"] else {
            panic!("expected body");
        };
        assert!(!seen.contains("authorization:") && !seen.contains("proxy-authorization:"));
        assert!(
            !seen.contains("cookie:") && !seen.contains("api-key:") && seen.contains("x-keep: yes")
        );

        let Value::Stream(op) = send_fetch_stream(
            &mut pool,
            &format!("http://127.0.0.1:{port_a}/go"),
            Some(&init),
        ) else {
            panic!("expected stream");
        };
        let mut vm = crate::eval::Vm::new(&cfg);
        let lines: String = vm
            .materialize_stream(*op)
            .expect("mat")
            .into_iter()
            .map(|v| crate::value::show_value(&v))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!lines.contains("authorization:") && lines.contains("x-keep: yes"));
        ta.join().expect("ta");
        tb.join().expect("tb");
    }

    #[test]
    fn owasp_f08_chunk_crlf_and_stream_line_caps() {
        let mut need = true;
        assert_eq!(
            read_chunk_header(&mut BufReader::new(&b"XX5\r\n"[..]), &mut need),
            None
        );
        assert_eq!(
            read_chunk_header(&mut BufReader::new(&b"\r"[..]), &mut need),
            None
        );
        let mut need_ok = true;
        assert_eq!(
            read_chunk_header(&mut BufReader::new(&b"\r\na;ext=1\r\n"[..]), &mut need_ok),
            Some(10)
        );
        assert!(!need_ok);
        for bad_hdr in [&b""[..], &b"5\n"[..], &b"\r\n"[..], &b"zz\r\n"[..]] {
            let mut n = false;
            assert_eq!(
                read_chunk_header(&mut BufReader::new(bad_hdr), &mut n),
                None
            );
        }
        let max_hex = format!("{MAX_STREAM_BODY_BYTES:x}\r\n");
        let over_hex = format!("{:x}\r\n", MAX_STREAM_BODY_BYTES + 1);
        let mut n_max = false;
        assert_eq!(
            read_chunk_header(&mut BufReader::new(max_hex.as_bytes()), &mut n_max),
            Some(MAX_STREAM_BODY_BYTES)
        );
        assert_eq!(
            read_chunk_header(&mut BufReader::new(over_hex.as_bytes()), &mut n_max),
            None
        );
    }

    #[test]
    fn owasp_f08_stream_line_caps() {
        let mut total = 0usize;
        let mut crlf_r = BufReader::new(&b"hi\r\nlast"[..]);
        assert_eq!(
            read_close_line(&mut crlf_r, &mut total).as_deref(),
            Some("hi")
        );
        assert_eq!(
            read_close_line(&mut crlf_r, &mut total).as_deref(),
            Some("last")
        );
        assert_eq!(read_close_line(&mut crlf_r, &mut total), None);
        let mut at_cap = MAX_STREAM_BODY_BYTES;
        assert_eq!(
            read_close_line(&mut BufReader::new(&b"a\n"[..]), &mut at_cap),
            None
        );

        let huge = vec![b'a'; MAX_STREAM_LINE_BYTES + 8];
        let mut total2 = 0usize;
        assert_eq!(
            read_close_line(&mut BufReader::new(&huge[..]), &mut total2),
            None
        );
        let (mut rem, mut buf, mut total3) = (huge.len(), Vec::new(), 0usize);
        assert_eq!(
            read_fixed_line(
                &mut BufReader::new(&huge[..]),
                &mut rem,
                &mut buf,
                &mut total3
            ),
            None
        );
        let (mut rem_eof, mut buf_eof, mut total_eof) = (10usize, Vec::new(), 0usize);
        assert_eq!(
            read_fixed_line(
                &mut BufReader::new(&b""[..]),
                &mut rem_eof,
                &mut buf_eof,
                &mut total_eof
            ),
            None
        );
    }
}
