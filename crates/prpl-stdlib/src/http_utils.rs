//! Pure RFC 3986 URL, query string, cookie, CORS, and RFC 6455 WebSocket helpers for `std/http`.

/// Parsed URL components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    /// Scheme in lowercase (e.g. `"https"`).
    pub scheme: String,
    /// Optional username.
    pub username: String,
    /// Optional password.
    pub password: String,
    /// Hostname or bracket-stripped IPv6 address.
    pub host: String,
    /// Explicit port or `0` if omitted.
    pub port: i64,
    /// Path component (always starts with `/` if non-empty or defaults to `/`).
    pub path: String,
    /// Query string without leading `?`.
    pub query: String,
    /// Fragment without leading `#`.
    pub fragment: String,
}

/// Parse an RFC 3986 URL string into its components.
pub fn url_parse(raw: &str) -> Result<ParsedUrl, &'static str> {
    let Some(colon) = raw.find("://") else {
        return Err(prpl_diag::native::HTTP_INVALID_LIMITS);
    };
    let scheme = raw[..colon].to_ascii_lowercase();
    if scheme.is_empty()
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return Err(prpl_diag::native::HTTP_INVALID_LIMITS);
    }
    let rest = &raw[colon + 3..];
    let (before_frag, fragment) = match rest.find('#') {
        Some(i) => (&rest[..i], rest[i + 1..].to_owned()),
        None => (rest, String::new()),
    };
    let (before_query, query) = match before_frag.find('?') {
        Some(i) => (&before_frag[..i], before_frag[i + 1..].to_owned()),
        None => (before_frag, String::new()),
    };
    let (authority, path) = match before_query.find('/') {
        Some(i) => (&before_query[..i], before_query[i..].to_owned()),
        None => (before_query, "/".to_owned()),
    };
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(i) => (&authority[..i], &authority[i + 1..]),
        None => ("", authority),
    };
    let (username, password) = match userinfo.find(':') {
        Some(i) => (userinfo[..i].to_owned(), userinfo[i + 1..].to_owned()),
        None => (userinfo.to_owned(), String::new()),
    };
    let (host, port) = parse_host_port(hostport)?;
    Ok(ParsedUrl {
        scheme,
        username,
        password,
        host,
        port,
        path,
        query,
        fragment,
    })
}

fn parse_host_port(hostport: &str) -> Result<(String, i64), &'static str> {
    let bad = prpl_diag::native::HTTP_INVALID_LIMITS;
    if hostport.is_empty() {
        return Err(bad);
    }
    if let Some(rest) = hostport.strip_prefix('[') {
        let Some(close) = rest.find(']') else {
            return Err(bad);
        };
        let host = rest[..close].to_owned();
        let after = &rest[close + 1..];
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>().map(i64::from).map_err(|_| bad)?
        } else if after.is_empty() {
            0
        } else {
            return Err(bad);
        };
        return Ok((host, port));
    }
    if let Some((h, p)) = hostport.rsplit_once(':') {
        let port = p.parse::<u16>().map(i64::from).map_err(|_| bad)?;
        return Ok((h.to_owned(), port));
    }
    Ok((hostport.to_owned(), 0))
}

/// Format URL parts back into a canonical URL string.
#[must_use]
pub fn url_format(parts: &ParsedUrl) -> String {
    let mut out = String::new();
    let scheme = if parts.scheme.is_empty() {
        "http"
    } else {
        parts.scheme.as_str()
    };
    out.push_str(scheme);
    out.push_str("://");
    if !parts.username.is_empty() {
        out.push_str(&parts.username);
        if !parts.password.is_empty() {
            out.push(':');
            out.push_str(&parts.password);
        }
        out.push('@');
    }
    if parts.host.contains(':') && !parts.host.starts_with('[') {
        out.push('[');
        out.push_str(&parts.host);
        out.push(']');
    } else {
        out.push_str(&parts.host);
    }
    if parts.port > 0 {
        out.push(':');
        out.push_str(&parts.port.to_string());
    }
    if parts.path.is_empty() {
        out.push('/');
    } else {
        if !parts.path.starts_with('/') {
            out.push('/');
        }
        out.push_str(&parts.path);
    }
    if !parts.query.is_empty() {
        out.push('?');
        out.push_str(&parts.query);
    }
    if !parts.fragment.is_empty() {
        out.push('#');
        out.push_str(&parts.fragment);
    }
    out
}

/// Resolve a relative URL reference against a base URL.
pub fn url_resolve(base: &str, rel: &str) -> Result<String, &'static str> {
    if rel.contains("://") {
        let parsed = url_parse(rel)?;
        return Ok(url_format(&parsed));
    }
    let mut b = url_parse(base)?;
    if let Some(rest) = rel.strip_prefix("//") {
        let full = format!("{}:{rest}", b.scheme);
        let parsed = url_parse(&format!("{}://{rest}", b.scheme))?;
        let _ = full;
        return Ok(url_format(&parsed));
    }
    if let Some(frag) = rel.strip_prefix('#') {
        frag.clone_into(&mut b.fragment);
        return Ok(url_format(&b));
    }
    if let Some(q) = rel.strip_prefix('?') {
        let (query, frag) = match q.find('#') {
            Some(i) => (q[..i].to_owned(), q[i + 1..].to_owned()),
            None => (q.to_owned(), String::new()),
        };
        b.query = query;
        b.fragment = frag;
        return Ok(url_format(&b));
    }
    let (rel_no_frag, frag) = match rel.find('#') {
        Some(i) => (&rel[..i], rel[i + 1..].to_owned()),
        None => (rel, String::new()),
    };
    let (rel_path, query) = match rel_no_frag.find('?') {
        Some(i) => (&rel_no_frag[..i], rel_no_frag[i + 1..].to_owned()),
        None => (rel_no_frag, String::new()),
    };
    let merged = if rel_path.starts_with('/') {
        crate::path::normalize(rel_path)
    } else {
        let base_dir = match b.path.rfind('/') {
            Some(i) => &b.path[..=i],
            None => "/",
        };
        crate::path::normalize(&format!("{base_dir}{rel_path}"))
    };
    b.path = merged;
    b.query = query;
    b.fragment = frag;
    Ok(url_format(&b))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode a query component (`+` decoded as space).
#[must_use]
pub fn percent_decode_query(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encode a query component (RFC 3986 unreserved characters preserved).
#[must_use]
pub fn percent_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0F)]));
        }
    }
    out
}

/// Parse a URL query string (`?a=1&b=2` or `a=1&b=2`) into key-value pairs.
#[must_use]
pub fn query_parse(qs: &str) -> Vec<(String, String)> {
    let trimmed = qs.strip_prefix('?').unwrap_or(qs);
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| match part.find('=') {
            Some(i) => (
                percent_decode_query(&part[..i]),
                percent_decode_query(&part[i + 1..]),
            ),
            None => (percent_decode_query(part), String::new()),
        })
        .collect()
}

/// Stringify key-value pairs into an encoded query string.
#[must_use]
pub fn query_stringify(params: &[(String, String)]) -> String {
    params
        .iter()
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Parse an HTTP `Cookie` header into `(name, value)` pairs.
#[must_use]
pub fn parse_cookies(header: &str) -> Vec<(String, String)> {
    header
        .split(';')
        .filter_map(|part| {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (k, v) = trimmed.split_once('=')?;
            let key = k.trim();
            if key.is_empty() {
                return None;
            }
            Some((key.to_owned(), v.trim().to_owned()))
        })
        .collect()
}

/// Options for `http.set_cookie`.
#[derive(Debug, Default)]
pub struct CookieOpts {
    /// Cookie `Path` attribute.
    pub path: Option<String>,
    /// Cookie `Domain` attribute.
    pub domain: Option<String>,
    /// Cookie `Max-Age` attribute in seconds.
    pub max_age: Option<i64>,
    /// Cookie `SameSite` attribute (`Strict`, `Lax`, `None`).
    pub same_site: Option<String>,
    /// `HttpOnly` flag.
    pub http_only: bool,
    /// `Secure` flag.
    pub secure: bool,
}

fn has_cookie_invalid_char(s: &str) -> bool {
    s.bytes().any(|b| b < 0x20 || b == 0x7F || b == b';')
}

fn has_cookie_name_invalid_char(s: &str) -> bool {
    s.is_empty()
        || s.bytes()
            .any(|b| b <= 0x20 || b == 0x7F || matches!(b, b';' | b'='))
}

fn sanitize_cookie_part(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            let b = c as u32;
            b >= 0x20 && b != 0x7F && c != ';'
        })
        .collect()
}

/// Build an RFC 6265 `Set-Cookie` header value, rejecting CTLs, NUL, and `;`.
pub fn set_cookie_checked(
    name: &str,
    value: &str,
    opts: &CookieOpts,
) -> Result<String, &'static str> {
    let bad = prpl_diag::native::HTTP_INVALID_LIMITS;
    if has_cookie_name_invalid_char(name) || has_cookie_invalid_char(value) {
        return Err(bad);
    }
    if opts.path.as_deref().is_some_and(has_cookie_invalid_char)
        || opts.domain.as_deref().is_some_and(has_cookie_invalid_char)
        || opts
            .same_site
            .as_deref()
            .is_some_and(has_cookie_invalid_char)
    {
        return Err(bad);
    }
    Ok(set_cookie(name, value, opts))
}

/// Build an RFC 6265 `Set-Cookie` header value.
#[must_use]
pub fn set_cookie(name: &str, value: &str, opts: &CookieOpts) -> String {
    let safe_name = sanitize_cookie_part(name);
    let safe_val = sanitize_cookie_part(value);
    let mut out = format!("{safe_name}={safe_val}");
    if let Some(p) = &opts.path
        && !p.is_empty()
    {
        out.push_str("; Path=");
        out.push_str(&sanitize_cookie_part(p));
    }
    if let Some(d) = &opts.domain
        && !d.is_empty()
    {
        out.push_str("; Domain=");
        out.push_str(&sanitize_cookie_part(d));
    }
    if let Some(ma) = opts.max_age {
        out.push_str("; Max-Age=");
        out.push_str(&ma.to_string());
    }
    if opts.http_only {
        out.push_str("; HttpOnly");
    }
    if opts.secure {
        out.push_str("; Secure");
    }
    if let Some(ss) = &opts.same_site
        && !ss.is_empty()
    {
        out.push_str("; SameSite=");
        out.push_str(&sanitize_cookie_part(ss));
    }
    out
}

/// Pure RFC 3174 SHA-1 (used exclusively for RFC 6455 WebSocket `Sec-WebSocket-Accept`).
#[allow(clippy::many_single_char_names)]
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, &word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn base64_encode_bytes(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((n >> 18) & 0x3F) as usize]));
        out.push(char::from(TABLE[((n >> 12) & 0x3F) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[((n >> 6) & 0x3F) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[(n & 0x3F) as usize])
        } else {
            '='
        });
    }
    out
}

/// Compute RFC 6455 `Sec-WebSocket-Accept` from `Sec-WebSocket-Key`.
#[must_use]
pub fn ws_accept_key(key: &str) -> String {
    const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    let mut input = Vec::with_capacity(key.len() + GUID.len());
    input.extend_from_slice(key.trim().as_bytes());
    input.extend_from_slice(GUID.as_bytes());
    let digest = sha1(&input);
    base64_encode_bytes(&digest)
}

fn random_ws_mask() -> [u8; 4] {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut key = [0u8; 4];
        if let Ok(mut f) = std::fs::File::open("/dev/urandom")
            && f.read_exact(&mut key).is_ok()
        {
            return key;
        }
    }
    let mut h = RandomState::new().build_hasher();
    h.write_u64(0x5753_4D41_534B_5F31);
    #[allow(clippy::cast_possible_truncation)]
    let bits = h.finish() as u32;
    bits.to_ne_bytes()
}

/// Encode a single RFC 6455 WebSocket frame (FIN=1) with an explicit optional mask key.
#[must_use]
pub fn ws_frame_encode_with_mask(opcode: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | (opcode & 0x0F));
    let mask_bit = if mask.is_some() { 0x80u8 } else { 0u8 };
    let len = payload.len();
    if len < 126 {
        out.push(mask_bit | u8::try_from(len).unwrap_or(0));
    } else if let Ok(len_u16) = u16::try_from(len) {
        out.push(mask_bit | 0x7E);
        out.extend_from_slice(&len_u16.to_be_bytes());
    } else {
        out.push(mask_bit | 0x7F);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    if let Some(key) = mask {
        out.extend_from_slice(&key);
        for (i, &b) in payload.iter().enumerate() {
            out.push(b ^ key[i & 3]);
        }
    } else {
        out.extend_from_slice(payload);
    }
    out
}

/// Encode a single RFC 6455 WebSocket frame (FIN=1) using a cryptographically random mask when masked.
#[must_use]
pub fn ws_frame_encode(opcode: u8, payload: &[u8], masked: bool) -> Vec<u8> {
    ws_frame_encode_with_mask(opcode, payload, masked.then(random_ws_mask))
}

/// Decoded RFC 6455 WebSocket frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsFrame {
    /// FIN bit.
    pub fin: bool,
    /// 4-bit opcode (`1`=text, `2`=binary, `8`=close, `9`=ping, `10`=pong).
    pub opcode: u8,
    /// MASK bit.
    pub masked: bool,
    /// Unmasked payload as UTF-8 text.
    pub payload: String,
    /// Total bytes consumed from the input buffer.
    pub consumed: usize,
}

/// Decode a single RFC 6455 WebSocket frame.
pub fn ws_frame_decode(frame: &[u8]) -> Result<WsFrame, &'static str> {
    let bad = prpl_diag::native::HTTP_INVALID_LIMITS;
    if frame.len() < 2 {
        return Err(bad);
    }
    let fin = (frame[0] & 0x80) != 0;
    let opcode = frame[0] & 0x0F;
    let masked = (frame[1] & 0x80) != 0;
    let mut pos = 2usize;
    let len_code = frame[1] & 0x7F;
    let payload_len = match len_code.cmp(&126) {
        std::cmp::Ordering::Less => usize::from(len_code),
        std::cmp::Ordering::Equal => {
            if frame.len() < pos + 2 {
                return Err(bad);
            }
            let n = u16::from_be_bytes([frame[pos], frame[pos + 1]]);
            pos += 2;
            usize::from(n)
        }
        std::cmp::Ordering::Greater => {
            if frame.len() < pos + 8 {
                return Err(bad);
            }
            let n = u64::from_be_bytes([
                frame[pos],
                frame[pos + 1],
                frame[pos + 2],
                frame[pos + 3],
                frame[pos + 4],
                frame[pos + 5],
                frame[pos + 6],
                frame[pos + 7],
            ]);
            pos += 8;
            usize::try_from(n).map_err(|_| bad)?
        }
    };
    let mask_key = if masked {
        if frame.len() < pos + 4 {
            return Err(bad);
        }
        let k = [frame[pos], frame[pos + 1], frame[pos + 2], frame[pos + 3]];
        pos += 4;
        Some(k)
    } else {
        None
    };
    if frame.len() < pos.saturating_add(payload_len) {
        return Err(bad);
    }
    let mut data = frame[pos..pos + payload_len].to_vec();
    if let Some(k) = mask_key {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= k[i & 3];
        }
    }
    Ok(WsFrame {
        fin,
        opcode,
        masked,
        payload: String::from_utf8_lossy(&data).into_owned(),
        consumed: pos + payload_len,
    })
}

/// Infer a canonical MIME Content-Type from a file path extension.
#[must_use]
pub fn guess_mime_type(path: &str) -> &'static str {
    let ext = path
        .rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "json" => "application/json",
        "txt" | "md" | "prpl" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

/// One parsed part from an RFC 7578 `multipart/form-data` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultipartPart {
    /// Form field `name` attribute from `Content-Disposition`.
    pub name: String,
    /// Optional `filename` attribute from `Content-Disposition`.
    pub filename: Option<String>,
    /// Part `Content-Type` header value (defaults to `text/plain`).
    pub content_type: String,
    /// Raw part body text.
    pub body: String,
}

fn extract_cd_param(header: &str, key: &str) -> Option<String> {
    for part in header.split(';').skip(1) {
        let trimmed = part.trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        if k.trim().eq_ignore_ascii_case(key) {
            let v = v.trim();
            if let Some(inner) = v.strip_prefix('"') {
                let end = inner.find('"')?;
                return Some(inner[..end].to_owned());
            }
            return Some(v.to_owned());
        }
    }
    None
}

/// Parse an RFC 7578 `multipart/form-data` body given its boundary token.
pub fn parse_multipart(body: &str, boundary: &str) -> Result<Vec<MultipartPart>, &'static str> {
    if boundary.is_empty() {
        return Err(prpl_diag::error_text!(empty_multipart_boundary));
    }
    let delim = format!("--{boundary}");
    let mut parts = Vec::new();
    for raw_section in body.split(&delim).skip(1) {
        if raw_section.starts_with("--") {
            break;
        }
        let section = raw_section
            .strip_prefix("\r\n")
            .or_else(|| raw_section.strip_prefix('\n'))
            .unwrap_or(raw_section);
        let (head, rest) = if let Some((h, b)) = section.split_once("\r\n\r\n") {
            (h, b.strip_suffix("\r\n").unwrap_or(b))
        } else if let Some((h, b)) = section.split_once("\n\n") {
            (h, b.strip_suffix('\n').unwrap_or(b))
        } else {
            continue;
        };
        let mut name = String::new();
        let mut filename = None;
        let mut content_type = "text/plain".to_owned();
        for line in head.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let kl = k.trim().to_ascii_lowercase();
                let vt = v.trim();
                if kl == "content-disposition" {
                    if let Some(n) = extract_cd_param(vt, "name") {
                        name = n;
                    }
                    filename = extract_cd_param(vt, "filename");
                } else if kl == "content-type" {
                    vt.clone_into(&mut content_type);
                }
            }
        }
        parts.push(MultipartPart {
            name,
            filename,
            content_type,
            body: rest.to_owned(),
        });
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multipart_and_mime_parsing() {
        assert_eq!(guess_mime_type("index.html"), "text/html; charset=utf-8");
        assert_eq!(guess_mime_type("data.json"), "application/json");
        let body = "--abc\r\nContent-Disposition: form-data; name=\"user\"\r\n\r\nalice\r\n--abc\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nhello world\r\n--abc--\r\n";
        let parts = parse_multipart(body, "abc").expect("multipart");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].name, "user");
        assert_eq!(parts[0].body, "alice");
        assert_eq!(parts[1].name, "doc");
        assert_eq!(parts[1].filename.as_deref(), Some("a.txt"));
        assert_eq!(parts[1].body, "hello world");
    }

    #[test]
    fn rfc6455_accept_key_and_frame_roundtrip() {
        // RFC 6455 §1.3 normative test vector!
        assert_eq!(
            ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        let enc = ws_frame_encode(1, b"hello ws", true);
        let dec = ws_frame_decode(&enc).expect("decode masked");
        assert!(dec.fin);
        assert_eq!(dec.opcode, 1);
        assert!(dec.masked);
        assert_eq!(dec.payload, "hello ws");
        assert_eq!(dec.consumed, enc.len());
    }

    #[test]
    fn url_and_query_roundtrip() {
        let u = url_parse("https://user:pw@[::1]:8443/a/b?x=1&y=hello%20world#top").expect("parse");
        assert_eq!(u.scheme, "https");
        assert_eq!(u.host, "::1");
        assert_eq!(u.port, 8443);
        assert_eq!(u.path, "/a/b");
        assert_eq!(u.query, "x=1&y=hello%20world");
        assert_eq!(u.fragment, "top");
        assert_eq!(
            url_resolve("https://example.com/a/b/c", "../d?k=v").expect("resolve"),
            "https://example.com/a/d?k=v"
        );
        let q = query_parse("a=1&b=hello+world");
        assert_eq!(
            q,
            vec![("a".into(), "1".into()), ("b".into(), "hello world".into())]
        );
    }
}
