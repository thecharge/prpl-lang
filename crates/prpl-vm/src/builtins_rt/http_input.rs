//! Strict HTTP length framing and incremental JSON input for the host VM.
use crate::value::Value;
use indexmap::IndexMap;
use prpl_constants::memory::{MAX_BODY_BYTES, MAX_HEADER_BYTES, STREAM_CHUNK_BYTES};
use std::io::{BufRead, BufReader, Read};

#[derive(Clone, Copy)]
pub(super) struct Limits<'a> {
    pub(super) startup: Option<&'a Value>,
    pub(super) maintenance: Option<&'a Value>,
    uploads: Option<&'a str>,
    pub(super) downloads: Option<&'a str>,
    pub(super) relays: Option<&'a [Value]>,
    api_key: Option<&'a str>,
    body: usize,
    chunk: usize,
    json: bool,
}

fn directory(value: Option<&Value>) -> Result<Option<&str>, ()> {
    match value {
        Some(Value::Text(root) | Value::JsonText(root)) => {
            Ok((!root.is_empty()).then_some(root.as_str()))
        }
        None | Some(Value::Null) => Ok(None),
        _ => Err(()),
    }
}

fn callback(value: Option<&Value>) -> Result<Option<&Value>, ()> {
    match value {
        Some(job @ (Value::Function(_) | Value::Closure { .. })) => Ok(Some(job)),
        None | Some(Value::Null) => Ok(None),
        _ => Err(()),
    }
}

fn relays(value: Option<&Value>) -> Result<Option<&[Value]>, ()> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::List(list)) => Ok(Some(list.as_slice())),
        Some(Value::InputList(list)) => Ok(Some(list.as_ref())),
        _ => Err(()),
    }
}

impl<'a> Limits<'a> {
    fn jobs(&mut self, fields: &'a IndexMap<String, Value>) -> Option<()> {
        self.startup = callback(fields.get("startup")).ok()?;
        self.maintenance = callback(fields.get("maintenance")).ok()?;
        let targets = callback(fields.get("maintenance_targets")).ok()?;
        let worker = callback(fields.get("maintenance_worker")).ok()?;
        if targets.is_some() != worker.is_some() || (worker.is_some() && self.maintenance.is_none())
        {
            return None;
        }
        Some(())
    }

    pub(super) fn default_limits() -> Self {
        Self {
            startup: None,
            maintenance: None,
            uploads: None,
            downloads: None,
            relays: None,
            api_key: None,
            body: MAX_BODY_BYTES,
            chunk: STREAM_CHUNK_BYTES,
            json: false,
        }
    }

    pub(super) fn parse(options: Option<&'a Value>) -> Option<Self> {
        let mut limits = Self::default_limits();
        let Some(options) = options else {
            return Some(limits);
        };
        let Value::Record(fields) = options else {
            return None;
        };
        limits.jobs(fields)?;
        limits.relays = relays(fields.get("relay_urls")).ok()?;
        limits.downloads = directory(fields.get("download_dir")).ok()?;
        limits.uploads = directory(fields.get("upload_dir")).ok()?;
        limits.api_key = match fields.get("api_key") {
            Some(Value::Text(key) | Value::JsonText(key))
                if !key.is_empty() && key.bytes().all(|c| c.is_ascii_graphic()) =>
            {
                Some(key.as_str())
            }
            None | Some(Value::Null) => None,
            _ => return None,
        };
        limits.body = size(fields.get("max_body_bytes"), limits.body)?;
        limits.chunk = size(fields.get("stream_chunk_bytes"), limits.chunk)?;
        limits.json = match fields.get("stream_json") {
            Some(Value::Bool(value)) => *value,
            None => false,
            _ => return None,
        };
        (limits.chunk <= STREAM_CHUNK_BYTES).then_some(limits)
    }
}

fn size(field: Option<&Value>, default: usize) -> Option<usize> {
    let n = match field {
        None => default,
        Some(Value::Int(n)) => usize::try_from(*n).ok()?,
        _ => return None,
    };
    (n > 0 && n < usize::MAX).then_some(n)
}

pub(super) type Input<T> = Result<T, &'static str>;
use prpl_constants::http::{BAD_REQUEST, TOO_LARGE, UNAUTHORIZED};

/// Maximum number of HTTP headers accepted per request (RFC 9112 bound).
const MAX_HTTP_HEADERS: usize = 100;

/// RFC 9110 Section 5.6.2 `tchar` check.
pub(super) fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

/// RFC 9110 `token = 1*tchar`.
pub(super) fn valid_token(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(is_tchar)
}

/// Reject CTLs (`< 0x20` except `\t`, and `0x7F`) in HTTP header field values.
pub(super) fn valid_header_value(s: &str) -> bool {
    !s.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7F)
}

/// Singleton and security-sensitive headers that MUST NOT appear more than once.
fn is_singleton_header(name: &str) -> bool {
    matches!(
        name,
        "host"
            | "content-length"
            | "transfer-encoding"
            | "content-type"
            | "authorization"
            | "proxy-authorization"
            | "expect"
            | "max-forwards"
            | "range"
            | "if-modified-since"
            | "if-unmodified-since"
            | "if-range"
            | "origin"
            | "content-location"
            | "content-range"
            | "referer"
            | "location"
            | "cookie"
    )
}

pub(super) fn header_line(reader: &mut impl BufRead, remaining: &mut usize) -> Input<String> {
    let mut line = String::new();
    let n = reader
        .take(*remaining as u64)
        .read_line(&mut line)
        .map_err(|_| BAD_REQUEST)?;
    *remaining -= n;
    if !line.ends_with("\r\n") || line.contains('\0') {
        return Err(if *remaining == 0 {
            TOO_LARGE
        } else {
            BAD_REQUEST
        });
    }
    line.truncate(n - 2);
    Ok(line)
}

fn credential_matches(expected: &str, supplied: &str) -> bool {
    if expected.len() != supplied.len() {
        return false;
    }
    let mut diff = 0;
    for (a, b) in expected.bytes().zip(supplied.bytes()) {
        diff |= std::hint::black_box(a ^ b);
    }
    diff == 0
}

fn update_length(
    name: &str,
    value: &str,
    fields: &IndexMap<String, Value>,
    length: &mut usize,
) -> Input<()> {
    if name == "transfer-encoding" || (name == "content-type" && fields.contains_key(name)) {
        return Err(BAD_REQUEST);
    }
    if name == "content-length" {
        if fields.contains_key(name)
            || value.is_empty()
            || !value.bytes().all(|n| n.is_ascii_digit())
        {
            return Err(BAD_REQUEST);
        }
        *length = value.parse().map_err(|_| TOO_LARGE)?;
    }
    Ok(())
}

fn split_field(line: &str) -> Input<(String, &str)> {
    let (key, raw) = line.split_once(':').ok_or(BAD_REQUEST)?;
    if !valid_token(key) {
        return Err(BAD_REQUEST);
    }
    let name = key.to_ascii_lowercase();
    let value = raw.trim_matches([' ', '\t']);
    if !valid_header_value(value) {
        return Err(BAD_REQUEST);
    }
    if name == "host" && !super::http_authority::valid(value) {
        return Err(BAD_REQUEST);
    }
    Ok((name, value))
}

fn insert_header(
    line: &str,
    fields: &mut IndexMap<String, Value>,
    length: &mut usize,
    api_key: Option<&str>,
) -> Input<()> {
    let (name, value) = split_field(line)?;
    if is_singleton_header(&name) && fields.contains_key(&name) {
        return Err(BAD_REQUEST);
    }
    if name == "api-key"
        && let Some(key) = api_key
    {
        if fields.contains_key(&name) || !credential_matches(key, value) {
            return Err(UNAUTHORIZED);
        }
        fields.insert(name, Value::Text(String::new()));
        return Ok(());
    }
    update_length(&name, value, fields, length)?;
    fields.insert(name, Value::Text(value.to_owned()));
    Ok(())
}

fn headers(
    reader: &mut impl BufRead,
    remaining: &mut usize,
    api_key: Option<&str>,
    require_host: bool,
) -> Input<(Value, usize)> {
    let mut fields = IndexMap::new();
    let mut length = 0;
    let mut count = 0usize;
    loop {
        let line = header_line(reader, remaining)?;
        if line.is_empty() {
            break;
        }
        count += 1;
        if count > MAX_HTTP_HEADERS {
            return Err(BAD_REQUEST);
        }
        insert_header(&line, &mut fields, &mut length, api_key)?;
    }
    if require_host && !fields.contains_key("host") {
        return Err(BAD_REQUEST);
    }
    if api_key.is_some() && fields.shift_remove("api-key").is_none() {
        return Err(UNAUTHORIZED);
    }
    Ok((Value::Record(fields), length))
}

fn read_text(input: &mut impl Read, len: usize, available: u64) -> Input<Value> {
    if len as u64 >= available {
        return Err(TOO_LARGE);
    }
    let mut value = String::new();
    value.try_reserve_exact(len).map_err(|_| TOO_LARGE)?;
    input.read_to_string(&mut value).map_err(|_| BAD_REQUEST)?;
    if value.contains('\0') {
        return Err(BAD_REQUEST);
    }
    Ok(Value::Text(value))
}

fn start_line(line: &str) -> Input<(&str, &str, bool)> {
    let (method, rest) = line.split_once(' ').ok_or(BAD_REQUEST)?;
    let (target, version) = rest.split_once(' ').ok_or(BAD_REQUEST)?;
    if method.is_empty()
        || method.len() > prpl_constants::http::MAX_METHOD
        || target.is_empty()
        || target.len() > prpl_constants::http::MAX_TARGET
        || !matches!(version, "HTTP/1.1" | "HTTP/1.0")
        || method
            .bytes()
            .chain(target.bytes())
            .any(|b| !b.is_ascii_graphic())
    {
        return Err(BAD_REQUEST);
    }
    Ok((method, target, version == "HTTP/1.1"))
}

fn read_body(
    live: &mut crate::float_row::LiveRows,
    input: &mut impl Read,
    limits: Limits<'_>,
    available: u64,
    len: usize,
    uploaded: bool,
) -> Input<(Value, u64)> {
    Ok(if uploaded {
        (Value::Record(IndexMap::new()), 0)
    } else if limits.json && len > 0 {
        super::http_json::read(live, input, limits.chunk.min(len), len, available)?
    } else {
        (read_text(input, len, available)?, len as u64)
    })
}

fn query_text(raw: &str) -> Input<String> {
    use super::collections_calls::hex_nibble;
    let mut bytes = raw.bytes();
    let mut data = Vec::with_capacity(raw.len());
    while let Some(byte) = bytes.next() {
        let value = match byte {
            b'+' => b' ',
            b'%' => {
                let hi = bytes.next().and_then(hex_nibble).ok_or(BAD_REQUEST)?;
                let lo = bytes.next().and_then(hex_nibble).ok_or(BAD_REQUEST)?;
                (hi << 4) | lo
            }
            other => other,
        };
        if value == 0 {
            return Err(BAD_REQUEST);
        }
        data.push(value);
    }
    String::from_utf8(data).map_err(|_| BAD_REQUEST)
}

fn query_fields(query: &str) -> Input<(Value, Value)> {
    let mut fields = IndexMap::new();
    let mut duplicates = IndexMap::new();
    for pair in query.split('&').filter(|part| !part.is_empty()) {
        let (key, val) = pair.split_once('=').unwrap_or((pair, ""));
        let key = query_text(key)?;
        let value = query_text(val)?;
        if !key.is_empty() {
            if fields.contains_key(&key) {
                duplicates.insert(key.clone(), Value::Bool(true));
            }
            fields.insert(key, Value::Text(value));
        }
    }
    Ok((Value::Record(fields), Value::Record(duplicates)))
}

pub(super) fn request(
    live: &mut crate::float_row::LiveRows,
    stream: impl Read,
    limits: Limits<'_>,
    available: u64,
) -> Input<(Value, u64, Option<tempfile::NamedTempFile>)> {
    let mut reader = BufReader::with_capacity(limits.chunk.min(MAX_HEADER_BYTES), stream);
    let mut remaining = MAX_HEADER_BYTES;
    let head = header_line(&mut reader, &mut remaining)?;
    let (method, target, require_host) = start_line(&head)?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (headers, len) = headers(&mut reader, &mut remaining, limits.api_key, require_host)?;
    if len > limits.body || len as u64 > available {
        return Err(TOO_LARGE);
    }
    if reader.buffer().len() > len {
        return Err(BAD_REQUEST);
    }
    let mut input = reader.take(len as u64);
    let upload = super::http_upload::receive(&mut input, &headers, limits.uploads)?;
    let (body, reserved) = read_body(live, &mut input, limits, available, len, upload.is_some())?;
    if input.limit() != 0 {
        return Err(BAD_REQUEST);
    }
    let (params, duplicates) = query_fields(query)?;
    let mut request = IndexMap::from([
        ("method".into(), Value::Text(method.into())),
        ("path".into(), Value::Text(path.into())),
        ("query".into(), Value::Text(query.into())),
        ("query_params".into(), params),
        ("query_duplicates".into(), duplicates),
        ("headers".into(), headers),
        ("body".into(), body),
    ]);
    if let Some(file) = &upload {
        request.insert(
            "upload".into(),
            Value::Text(file.path().to_str().ok_or(BAD_REQUEST)?.to_owned()),
        );
    }
    Ok((Value::Record(request), reserved, upload))
}

// Send FIN before discarding already queued input. Never wait for more body bytes.
pub(super) fn reject(mut stream: std::net::TcpStream, response: &str) {
    use std::io::Write;
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.shutdown(std::net::Shutdown::Write);
    if stream.set_nonblocking(true).is_ok() {
        let _ = std::io::copy(
            &mut stream.take(STREAM_CHUNK_BYTES as u64),
            &mut std::io::sink(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticated_callback_receives_only_public_headers() {
        let limits = Limits {
            downloads: None,
            relays: None,
            startup: None,
            maintenance: None,
            uploads: None,
            api_key: Some("example"),
            body: 4,
            chunk: 2,
            json: false,
        };
        let raw = b"GET / HTTP/1.1\r\nApi-Key: example\r\nHost: local\r\n\r\n";
        let (Value::Record(req), _, _) = request(
            &mut crate::float_row::LiveRows::default(),
            &raw[..],
            limits,
            5,
        )
        .unwrap() else {
            panic!("missing request");
        };
        let Value::Record(fields) = &req["headers"] else {
            panic!("missing headers")
        };
        assert_eq!(fields.len(), 1);
        assert_eq!(fields["host"], Value::Text("local".into()));
    }

    #[test]
    fn exact_boundary_and_truncation() {
        let limits = Limits {
            downloads: None,
            relays: None,
            startup: None,
            maintenance: None,
            uploads: None,
            api_key: None,
            body: 4,
            chunk: 2,
            json: false,
        };
        let raw = b"POST / HTTP/1.1\r\nHost: local\r\nContent-Length: 4\r\n\r\ntest";
        assert!(
            request(
                &mut crate::float_row::LiveRows::default(),
                &raw[..],
                limits,
                5
            )
            .is_ok()
        );
        assert_eq!(
            request(
                &mut crate::float_row::LiveRows::default(),
                &raw[..],
                limits,
                3
            )
            .unwrap_err(),
            TOO_LARGE
        );
        assert_eq!(
            request(
                &mut crate::float_row::LiveRows::default(),
                &raw[..raw.len() - 1],
                limits,
                10
            )
            .unwrap_err(),
            BAD_REQUEST
        );
        assert!(
            request(
                &mut crate::float_row::LiveRows::default(),
                &raw[..],
                limits,
                5
            )
            .is_ok()
        );
    }

    #[test]
    fn typed_json_handles_scalar_splits_and_duplicate_keys() {
        let limits = Limits {
            downloads: None,
            relays: None,
            startup: None,
            maintenance: None,
            uploads: None,
            api_key: None,
            body: 4096,
            chunk: 1,
            json: true,
        };
        let parse = |s: &str, budget| {
            let frame = format!(
                "POST / HTTP/1.1\r\nHost: local\r\nContent-Length: {}\r\n\r\n{s}",
                s.len()
            );
            request(
                &mut crate::float_row::LiveRows::default(),
                frame.as_bytes(),
                limits,
                budget,
            )
        };
        let valid = r#"{"vector":[-3.1e-2,0.2],"label":"🌍\u00df"}"#;
        assert!(parse(valid, 8192).is_ok());
        assert_eq!(parse(valid, 1024).unwrap_err(), TOO_LARGE);
        assert_eq!(parse(r#"{"x":1,"x":2}"#, 8192).unwrap_err(), BAD_REQUEST);
        assert!(parse(valid, 8192).is_ok());
    }

    #[test]
    fn owasp_f01_rejects_duplicate_singleton_headers() {
        let limits = Limits::default_limits();
        let singletons = [
            "Host",
            "Content-Length",
            "Transfer-Encoding",
            "Content-Type",
            "Authorization",
            "Proxy-Authorization",
            "Expect",
            "Max-Forwards",
            "Range",
            "If-Modified-Since",
            "If-Unmodified-Since",
            "If-Range",
            "Origin",
            "Content-Location",
            "Content-Range",
            "Referer",
            "Location",
            "Cookie",
        ];
        for hdr in singletons {
            let val = if hdr == "Content-Length" { "0" } else { "a" };
            let raw = if hdr == "Host" {
                "GET / HTTP/1.1\r\nHost: a\r\nhost: b\r\n\r\n".to_owned()
            } else {
                format!(
                    "GET / HTTP/1.1\r\nHost: local\r\n{hdr}: {val}\r\n{}: {val}\r\n\r\n",
                    hdr.to_ascii_lowercase()
                )
            };
            assert_eq!(
                request(
                    &mut crate::float_row::LiveRows::default(),
                    raw.as_bytes(),
                    limits,
                    4096,
                )
                .unwrap_err(),
                BAD_REQUEST,
                "duplicate {hdr} must be rejected"
            );
        }
    }

    #[test]
    fn owasp_f12_enforces_header_count_tchar_and_ctl_rules() {
        use std::fmt::Write as _;
        let limits = Limits::default_limits();
        // Exactly 100 headers (Host + 99 custom) succeeds.
        let mut ok_req = String::from("GET / HTTP/1.1\r\nHost: local\r\n");
        for i in 0..99 {
            let _ = write!(ok_req, "X-H-{i}: v\r\n");
        }
        ok_req.push_str("\r\n");
        assert!(
            request(
                &mut crate::float_row::LiveRows::default(),
                ok_req.as_bytes(),
                limits,
                8192,
            )
            .is_ok()
        );

        // 101 headers fails with 400.
        let mut too_many = String::from("GET / HTTP/1.1\r\nHost: local\r\n");
        for i in 0..100 {
            let _ = write!(too_many, "X-H-{i}: v\r\n");
        }
        too_many.push_str("\r\n");
        assert_eq!(
            request(
                &mut crate::float_row::LiveRows::default(),
                too_many.as_bytes(),
                limits,
                8192,
            )
            .unwrap_err(),
            BAD_REQUEST
        );

        let valid_tchar =
            b"GET / HTTP/1.1\r\nHost: local\r\nX-!#$%&'*+.^_`|~: a\tb\r\nX-Custom: 1\r\nX-Custom: 2\r\n\r\n";
        assert!(
            request(
                &mut crate::float_row::LiveRows::default(),
                &valid_tchar[..],
                limits,
                4096,
            )
            .is_ok()
        );
    }

    #[test]
    fn owasp_f12_api_key_and_bad_headers() {
        let limits = Limits::default_limits();
        let auth_limits = Limits {
            api_key: Some("secret"),
            ..Limits::default_limits()
        };
        for raw_auth in [
            "GET / HTTP/1.1\r\nHost: local\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: local\r\nApi-Key: wrong\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: local\r\nApi-Key: secret\r\nApi-Key: secret\r\n\r\n",
        ] {
            assert_eq!(
                request(
                    &mut crate::float_row::LiveRows::default(),
                    raw_auth.as_bytes(),
                    auth_limits,
                    4096,
                )
                .unwrap_err(),
                UNAUTHORIZED
            );
        }

        // Non-tchar header names and CTLs in values fail with 400.
        for bad in [
            "GET / HTTP/1.1\r\nHost: local\r\nBad Name: v\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: local\r\nBad(Name): v\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: local\r\nBad/Name: v\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: local\r\n: v\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: local\r\nX-Ctl: a\x01b\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: local\r\nX-Del: a\x7fb\r\n\r\n",
        ] {
            assert_eq!(
                request(
                    &mut crate::float_row::LiveRows::default(),
                    bad.as_bytes(),
                    limits,
                    4096,
                )
                .unwrap_err(),
                BAD_REQUEST,
                "expected BAD_REQUEST for {bad:?}"
            );
        }
    }
}
