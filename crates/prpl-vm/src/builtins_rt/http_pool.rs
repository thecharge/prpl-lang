//! VM-local HTTP/1.1 connections. Only complete, self-delimited replies permit reuse.
use super::http_transport::{Connection, Identity, Trust};
use crate::value::Value;
use indexmap::IndexMap;
use prpl_constants::memory::{MAX_BODY_BYTES, MAX_HEADER_BYTES};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

struct Idle {
    host: String,
    port: u16,
    stream: Connection,
    identity: Identity,
    since: Instant,
}

pub(super) struct OpenedStream {
    pub reader: BufReader<Connection>,
    pub status: i64,
    pub headers: IndexMap<String, Value>,
    pub length: Option<usize>,
    pub chunked: bool,
}

#[derive(Clone, Copy)]
pub(super) struct ResponseMode<'a> {
    pub url: &'a str,
    pub base64: bool,
}

pub(crate) struct Pool {
    idle: VecDeque<Idle>,
    trust: Trust,
}

impl Pool {
    pub(crate) fn new(cfg: &crate::VmConfig) -> Self {
        Self {
            idle: VecDeque::new(),
            trust: Trust::new(cfg),
        }
    }

    fn take(&mut self, host: &str, port: u16, identity: &Identity) -> Option<Connection> {
        self.idle.retain(|entry| {
            entry.since.elapsed().as_secs() < 5
                && (matches!(identity, Identity::Plain)
                    || matches!(entry.identity, Identity::Plain)
                    || entry.identity.eq(identity))
        });
        let index = self.idle.iter().position(|entry| {
            entry.host == host && entry.port == port && entry.identity.eq(identity)
        })?;
        self.idle.remove(index).map(|entry| entry.stream)
    }

    pub(super) fn exchange(
        &mut self,
        host: &str,
        port: u16,
        method: &str,
        wire: &[u8],
        timeout: Duration,
        mode: ResponseMode<'_>,
    ) -> Option<Value> {
        let identity = self.trust.identity(mode.url.starts_with("https://"))?;
        let pooled = self.take(host, port, &identity);
        let retry = pooled.is_some() && matches!(method, "GET" | "HEAD");
        let mut stream = pooled.or_else(|| self.trust.connect(host, port, &identity, timeout))?;
        let mut stale = false;
        let (reply, reuse) = transact(&mut stream, method, wire, timeout, mode, &mut stale)
            .or_else(|| {
                if !retry || !stale {
                    return None;
                }
                stream = self.trust.connect(host, port, &identity, timeout)?;
                transact(&mut stream, method, wire, timeout, mode, &mut stale)
            })?;
        if reuse {
            if self.idle.len() >= 8 {
                self.idle.pop_front();
            }
            self.idle.push_back(Idle {
                identity,
                host: host.into(),
                port,
                stream,
                since: Instant::now(),
            });
        }
        Some(reply)
    }

    pub(super) fn open_stream(
        &mut self,
        host: &str,
        port: u16,
        url: &str,
        wire: &[u8],
        timeout: Duration,
    ) -> Option<OpenedStream> {
        let identity = self.trust.identity(url.starts_with("https://"))?;
        let mut conn = self.trust.connect(host, port, &identity, timeout)?;
        {
            let io = conn.stream(timeout)?;
            io.write_all(wire).and_then(|()| io.flush()).ok()?;
        }
        let mut reader = BufReader::new(conn);
        let (frame, status, _) = read_head(&mut reader)?;
        Some(OpenedStream {
            reader,
            status,
            headers: frame.headers,
            length: frame.length,
            chunked: frame.chunked,
        })
    }
}

fn line(reader: &mut impl BufRead, remaining: &mut usize) -> Option<String> {
    let mut data = String::new();
    let n = reader.take(*remaining as u64).read_line(&mut data).ok()?;
    *remaining = remaining.checked_sub(n)?;
    data.strip_suffix("\r\n")?;
    data.truncate(n - 2);
    Some(data)
}

fn chunks(reader: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let mut budget = MAX_HEADER_BYTES;
    loop {
        let size = line(reader, &mut budget)?;
        let n = usize::from_str_radix(size.split(';').next()?.trim(), 16).ok()?;
        if n == 0 {
            while !line(reader, &mut budget)?.is_empty() {}
            return Some(data);
        }
        let start = data.len();
        if n > MAX_BODY_BYTES - start {
            return None;
        }
        data.resize(start + n, 0);
        reader.read_exact(&mut data[start..]).ok()?;
        if !line(reader, &mut budget)?.is_empty() {
            return None;
        }
    }
}

#[derive(Default)]
struct Frame {
    length: Option<usize>,
    chunked: bool,
    close: bool,
    headers: IndexMap<String, Value>,
}

fn header_pair(field: &str) -> Option<(String, &str)> {
    let (name, value) = field.split_once(':')?;
    if name.is_empty()
        || name.bytes().any(|b| b <= 32 || b == 127)
        || value.bytes().any(|b| b.is_ascii_control() && b != b'\t')
    {
        return None;
    }
    Some((name.to_ascii_lowercase(), value.trim_matches([' ', '\t'])))
}

impl Frame {
    fn add(&mut self, field: &str) -> Option<()> {
        let (key, value) = header_pair(field)?;
        match key.as_str() {
            "content-type" if self.headers.contains_key(&key) => return None,
            "content-length" if !self.chunked && self.length.is_none() => {
                self.length = Some(decimal_length(value)?);
            }
            "transfer-encoding"
                if !self.chunked
                    && self.length.is_none()
                    && value.eq_ignore_ascii_case("chunked") =>
            {
                self.chunked = true;
            }
            "content-length" | "transfer-encoding" => return None,
            "connection" => {
                self.close |= value
                    .split(',')
                    .any(|v| v.trim().eq_ignore_ascii_case("close"));
            }
            _ => {}
        }
        self.headers.insert(key, Value::Text(value.into()));
        Some(())
    }

    fn body(&mut self, reader: &mut impl BufRead) -> Option<Vec<u8>> {
        if self.chunked {
            return chunks(reader);
        }
        if let Some(size) = self.length {
            if size > MAX_BODY_BYTES {
                return None;
            }
            let mut data = vec![0; size];
            reader.read_exact(&mut data).ok()?;
            return Some(data);
        }
        self.close = true;
        let mut data = Vec::new();
        reader
            .take(MAX_BODY_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .ok()?;
        (data.len() <= MAX_BODY_BYTES).then_some(data)
    }
}

fn transact(
    stream: &mut Connection,
    method: &str,
    wire: &[u8],
    timeout: Duration,
    mode: ResponseMode<'_>,
    stale: &mut bool,
) -> Option<(Value, bool)> {
    use std::io::ErrorKind;
    let disconnected = |err: std::io::Error| {
        matches!(
            err.kind(),
            ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof
        )
    };
    let stream = stream.stream(timeout)?;
    if let Err(err) = stream.write_all(wire).and_then(|()| stream.flush()) {
        *stale = disconnected(err);
        return None;
    }
    let mut reader = BufReader::new(stream);
    // Retry an idle channel closed by its peer, never a timed out or partial response.
    *stale = match reader.fill_buf() {
        Ok(bytes) => bytes.is_empty(),
        Err(err) => {
            *stale = disconnected(err);
            return None;
        }
    };
    if *stale {
        return None;
    }
    let (mut frame, status, persistent) = read_head(&mut reader)?;
    let body = if method == "HEAD" || matches!(status, 204 | 304) {
        String::new()
    } else {
        let bytes = frame.body(&mut reader)?;
        if mode.base64 {
            prpl_stdlib::encoding::base64_encode_bytes(&bytes)
        } else {
            String::from_utf8(bytes).ok()?
        }
    };
    let reuse = !frame.close && persistent && reader.buffer().is_empty();
    let mut record = IndexMap::new();
    record.insert("status".into(), Value::Int(status));
    record.insert("body".into(), Value::Text(body));
    record.insert("headers".into(), Value::Record(frame.headers));
    record.insert("url".into(), Value::Text(mode.url.into()));
    Some((Value::Record(record), reuse))
}

fn decimal_length(value: &str) -> Option<usize> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    usize::try_from(value.parse::<i64>().ok()?).ok()
}

fn read_head(reader: &mut impl BufRead) -> Option<(Frame, i64, bool)> {
    let mut budget = MAX_HEADER_BYTES;
    let first = line(reader, &mut budget)?;
    let mut fields = first.split(' ');
    let version = fields.next()?;
    let code = fields.next()?;
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let status: i64 = code.parse().ok()?;
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") || !(200..=599).contains(&status) {
        return None;
    }
    let mut frame = Frame::default();
    loop {
        let field = line(reader, &mut budget)?;
        if field.is_empty() {
            break;
        }
        frame.add(&field)?;
    }
    Some((frame, status, version == "HTTP/1.1"))
}

fn open_report(
    urls: &[Value],
    fields: &IndexMap<String, Value>,
) -> Option<(BufReader<TcpStream>, usize, i64)> {
    let Value::Int(index) = fields.get("relay_index")? else {
        return None;
    };
    let Value::Int(revision @ 1..) = fields.get("route_revision")? else {
        return None;
    };
    let (Value::Text(url) | Value::JsonText(url)) = urls.get(usize::try_from(*index).ok()?)? else {
        return None;
    };
    let mut reader = report_reader(url)?;
    let length = report_length(&mut reader)?;
    Some((reader, length, *revision))
}

fn report_reader(url: &str) -> Option<BufReader<TcpStream>> {
    if !url.starts_with("http://")
        || url.contains('#')
        || !url.bytes().all(|b| b.is_ascii_graphic())
    {
        return None;
    }
    let (host, port, path) = super::http_client_vm::parse_http_url(url)?;
    let addr = SocketAddr::from((host.parse::<Ipv4Addr>().ok()?, port));
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
    let timeout = Some(Duration::from_secs(5));
    socket.set_read_timeout(timeout).ok()?;
    socket.set_write_timeout(timeout).ok()?;
    write!(
        socket,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    Some(BufReader::new(socket))
}

fn report_length(reader: &mut BufReader<TcpStream>) -> Option<usize> {
    let (frame, status, _) = read_head(reader)?;
    let length = frame.length?;
    let (Value::Text(media) | Value::JsonText(media)) = frame.headers.get("content-type")? else {
        return None;
    };
    if status != 200
        || frame.headers.contains_key("content-encoding")
        || !media.eq_ignore_ascii_case("application/octet-stream")
        || reader.buffer().len() > length
    {
        return None;
    }
    Some(length)
}

/// Dropping the upstream reader cancels a failed or disconnected download.
pub(super) fn relay(mut client: TcpStream, urls: &[Value], fields: &IndexMap<String, Value>) {
    use prpl_constants::http::{RELAY_ERROR, RELAY_HEADER};
    let Some((mut upstream, mut remaining, revision)) = open_report(urls, fields) else {
        let _ = client.write_all(RELAY_ERROR.as_bytes());
        return;
    };
    let reload = if fields.get("reload_rejected") == Some(&Value::Bool(true)) {
        "rejected"
    } else {
        "current"
    };
    if write!(client, "{RELAY_HEADER}{revision}\r\nX-Route-Reload: {reload}\r\nContent-Length: {remaining}\r\n\r\n").is_err() {
        return;
    }
    let mut bytes = [0; MAX_HEADER_BYTES];
    while remaining > 0 {
        let cap = remaining.min(bytes.len());
        let Ok(count) = upstream.read(&mut bytes[..cap]) else {
            break;
        };
        if count == 0 || client.write_all(&bytes[..count]).is_err() {
            break;
        }
        remaining -= count;
    }
}
