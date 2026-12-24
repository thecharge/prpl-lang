//! Forward measured PRPL spans to a loopback OTLP/HTTP collector.
//! A stalled exporter cannot retain more than one batch and one bounded channel.
use prpl_diag::cli_message;
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

const QUEUE: usize = 256;
const BATCH: usize = 32;
const MAX_LINE: u64 = 4096;
const TIMEOUT: Duration = Duration::from_millis(300);
const DRAIN: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Delivery {
    sent: usize,
    failed: usize,
    retries: usize,
}

#[derive(Default)]
struct Input {
    dropped: usize,
    invalid: usize,
    events: usize,
}

fn identifier(value: &Value, size: usize) -> Option<&str> {
    let id = value.as_str()?;
    (id.len() == size && id.bytes().all(|b| b.is_ascii_hexdigit()) && id.bytes().any(|b| b != b'0'))
        .then_some(id)
}

fn convert(row: &Value) -> Option<Value> {
    let start = row["start_time_unix_nano"].as_u64()?;
    let end = row["end_time_unix_nano"].as_u64()?;
    let name = row["name"].as_str()?;
    if start == 0 || end < start || name.is_empty() || row["duration_ns"].as_u64().is_none() {
        return None;
    }
    let mut span = json!({
        "name":name, "traceId": identifier(&row["trace_id"],32)?,
        "spanId": identifier(&row["span_id"],16)?,
        "startTimeUnixNano":start.to_string(), "endTimeUnixNano":end.to_string(),
    });
    let parent = &row["parent_span_id"];
    if parent != "0000000000000000" {
        span["parentSpanId"] = json!(identifier(parent, 16)?);
    }
    if let Some(status) = row["status"].as_str() {
        span["status"] = json!({"code":match status {"OK"=>1,"ERROR"=>2,_=>0}});
    }
    span["attributes"] = attributes(row);
    Some(span)
}

fn attributes(row: &Value) -> Value {
    let mut attributes = Vec::new();
    for key in [
        "bytes_in",
        "rss_bytes",
        "rss_peak_bytes",
        "socket_read_ns",
        "arena_resets",
    ] {
        if let Some(value) = row["attributes"][key].as_i64() {
            attributes.push(json!({"key": key, "value": {"intValue": value.to_string()}}));
        }
    }
    Value::Array(attributes)
}

fn accept(line: &[u8], sender: &SyncSender<Value>, input: &mut Input) {
    let Ok(row) = serde_json::from_slice::<Value>(line) else {
        input.invalid += 1;
        return;
    };
    if row["kind"] == "span" && row.get("duration_ns").is_none() && row["name"].is_string() {
        input.events += 1;
    } else if let Some(span) = convert(&row) {
        if sender.try_send(span).is_err() {
            input.dropped += 1;
        }
    } else {
        input.invalid += 1;
    }
}

fn feed(mut reader: impl BufRead, sender: &SyncSender<Value>) -> io::Result<Input> {
    let mut input = Input::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        let size = reader
            .by_ref()
            .take(MAX_LINE + 1)
            .read_until(b'\n', &mut line)?;
        if size == 0 {
            return Ok(input);
        }
        if size as u64 > MAX_LINE {
            input.invalid += 1;
            if !line.ends_with(b"\n") {
                reader.skip_until(b'\n')?;
            }
        } else {
            accept(&line, sender, &mut input);
        }
    }
}

enum Reply {
    Accepted(usize),
    Retry,
    Invalid,
}

fn acknowledge(body: &str, count: usize) -> Option<Reply> {
    let doc: Value = serde_json::from_str(body).ok()?;
    let fields = doc.as_object()?;
    if fields.is_empty() {
        return Some(Reply::Accepted(count));
    }
    let partial = fields.get("partialSuccess")?.as_object()?;
    let rejected = match partial.get("rejectedSpans") {
        None => 0,
        Some(Value::String(n)) => n.parse::<usize>().ok()?,
        Some(n) => usize::try_from(n.as_u64()?).ok()?,
    };
    Some(Reply::Accepted(count.checked_sub(rejected)?))
}

fn response(raw: &[u8], count: usize) -> Reply {
    let Ok(text) = std::str::from_utf8(raw) else {
        return Reply::Invalid;
    };
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Reply::Invalid;
    };
    let mut fields = head.split_ascii_whitespace();
    if !matches!(fields.next(), Some("HTTP/1.0" | "HTTP/1.1")) {
        return Reply::Invalid;
    }
    match fields.next() {
        Some("200") => acknowledge(body, count).unwrap_or(Reply::Invalid),
        Some("408" | "429" | "502" | "503" | "504") => Reply::Retry,
        _ => Reply::Invalid,
    }
}

fn send(address: SocketAddr, data: &[u8], count: usize) -> io::Result<Reply> {
    let until = Instant::now() + TIMEOUT;
    let mut socket = TcpStream::connect_timeout(&address, TIMEOUT)?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    write!(
        socket,
        "POST /v1/traces HTTP/1.0\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        data.len()
    )?;
    socket.write_all(data)?;
    let mut buf = [0; 8192];
    let mut used = 0;
    while used < buf.len() {
        let Some(left) = until.checked_duration_since(Instant::now()) else {
            return Ok(Reply::Retry);
        };
        socket.set_read_timeout(Some(left))?;
        let n = socket.read(&mut buf[used..])?;
        if n == 0 {
            return Ok(response(&buf[..used], count));
        }
        used += n;
    }
    Ok(Reply::Invalid)
}

fn expired(end: &OnceLock<Instant>) -> bool {
    end.get().is_some_and(|time| time.elapsed() >= DRAIN)
}

fn export(address: SocketAddr, queue: &Receiver<Value>, end: &OnceLock<Instant>) -> Delivery {
    let mut result = Delivery::default();
    while let Ok(first) = queue.recv() {
        let mut spans = vec![first];
        while spans.len() < BATCH {
            let Ok(next) = queue.recv_timeout(Duration::from_millis(2)) else {
                break;
            };
            spans.push(next);
        }
        let count = spans.len();
        let data = json!({"resourceSpans":[{
            "resource":{"attributes":[{"key":"service.name","value":{"stringValue":"prpl"}}]},
            "scopeSpans":[{"scope":{"name":"prpl"},"spans":spans}]
        }]})
        .to_string();
        let mut delay = Duration::from_millis(50);
        let mut accepted = 0;
        while !expired(end) {
            match send(address, data.as_bytes(), count).unwrap_or(Reply::Retry) {
                Reply::Accepted(n) => {
                    accepted = n;
                    break;
                }
                Reply::Invalid => break,
                Reply::Retry => {
                    result.retries += 1;
                    std::thread::sleep(delay);
                    delay = (delay * 2).min(TIMEOUT);
                }
            }
        }
        result.sent += accepted;
        result.failed += count - accepted;
    }
    result
}

pub(super) fn cmd_otlp(args: &[String]) -> u8 {
    let Some(port) = args
        .first()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|p| *p > 0 && args.len() == 1)
    else {
        eprintln!(cli_message!(otlp_usage));
        return 3;
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let end = OnceLock::new();
    let (input, delivered) = std::thread::scope(|scope| {
        let (sender, queue) = sync_channel(QUEUE);
        let deadline = &end;
        let worker = scope.spawn(move || export(address, &queue, deadline));
        let input = feed(io::stdin().lock(), &sender);
        let _ = end.set(Instant::now());
        drop(sender);
        (input, worker.join())
    });
    let Ok(result) = delivered else {
        eprintln!(cli_message!(otlp_worker));
        return 4;
    };
    let input = match input {
        Ok(input) => input,
        Err(err) => {
            eprintln!(cli_message!(otlp_read), err);
            return 1;
        }
    };
    println!(
        "{}",
        json!({"sent":result.sent,"failed":result.failed,"retries":result.retries,
        "dropped":input.dropped,"invalid":input.invalid,"events":input.events,
        "queue":QUEUE,"batch":BATCH,"maxLineBytes":MAX_LINE})
    );
    u8::from(result.sent == 0 || result.failed + input.dropped + input.invalid > 0)
}
