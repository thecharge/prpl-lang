//! Native TCP socket `PostgreSQL` v3 (Simple + Extended Query) and Redis RESP2
//! clients for `prpl-vm` (`std/db`). Zero external C/Rust DB driver dependencies.

use crate::value::{Value, show_value};
use indexmap::IndexMap;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

struct DbFail(String);

impl From<std::io::Error> for DbFail {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}

fn db_err(msg: impl Into<String>) -> Value {
    Value::Err {
        kind: "DbError".to_owned(),
        message: msg.into(),
        fields: BTreeMap::new(),
    }
}

struct PgDsn {
    user: String,
    pass: String,
    host: String,
    port: u16,
    database: String,
}

fn parse_pg_dsn(raw: &str) -> Option<PgDsn> {
    let rest = raw
        .strip_prefix("postgres://")
        .or_else(|| raw.strip_prefix("postgresql://"))?;
    let (auth_part, host_db) = match rest.split_once('@') {
        Some((a, b)) => (a, b),
        None => ("postgres", rest),
    };
    let (user, pass) = match auth_part.split_once(':') {
        Some((u, p)) => (u.to_owned(), p.to_owned()),
        None => (auth_part.to_owned(), String::new()),
    };
    let (host_port, db_raw) = match host_db.split_once('/') {
        Some((hp, d)) => (hp, d.split('?').next().unwrap_or(d)),
        None => (host_db, "postgres"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h.to_owned(), p.parse::<u16>().ok()?),
        None => (host_port.to_owned(), 5432),
    };
    Some(PgDsn {
        user: if user.is_empty() {
            "postgres".to_owned()
        } else {
            user
        },
        pass,
        host: if host.is_empty() {
            "127.0.0.1".to_owned()
        } else {
            host
        },
        port,
        database: if db_raw.is_empty() {
            "postgres".to_owned()
        } else {
            db_raw.to_owned()
        },
    })
}

fn pg_read_msg(stream: &mut TcpStream) -> Result<(u8, Vec<u8>), DbFail> {
    let mut hdr = [0u8; 5];
    stream.read_exact(&mut hdr)?;
    let len = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]);
    if !(4..=16 * 1024 * 1024).contains(&len) {
        return Err(DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()));
    }
    let mut body = vec![0u8; (len - 4) as usize];
    stream.read_exact(&mut body)?;
    Ok((hdr[0], body))
}

fn pg_send_tagged(stream: &mut TcpStream, tag: u8, payload: &[u8]) -> Result<(), DbFail> {
    let total = u32::try_from(payload.len() + 4)
        .map_err(|_| DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()))?;
    let mut buf = Vec::with_capacity(payload.len() + 5);
    buf.push(tag);
    buf.extend_from_slice(&total.to_be_bytes());
    buf.extend_from_slice(payload);
    stream.write_all(&buf)?;
    Ok(())
}

fn pg_parse_error_msg(body: &[u8]) -> String {
    let mut i = 0;
    while i < body.len() && body[i] != 0 {
        let code = body[i];
        i += 1;
        let end = body[i..]
            .iter()
            .position(|&b| b == 0)
            .map_or(body.len(), |p| i + p);
        if code == b'M' {
            return String::from_utf8_lossy(&body[i..end]).into_owned();
        }
        i = (end + 1).min(body.len());
    }
    "PostgreSQL error".to_owned()
}

fn pg_scram_client_first(c_nonce: &str) -> (String, Vec<u8>) {
    let bare = format!("n=,r={c_nonce}");
    let first = format!("n,,{bare}");
    let mut payload = Vec::with_capacity(32 + first.len());
    payload.extend_from_slice(b"SCRAM-SHA-256\0");
    let flen = u32::try_from(first.len()).unwrap_or(0);
    payload.extend_from_slice(&flen.to_be_bytes());
    payload.extend_from_slice(first.as_bytes());
    (bare, payload)
}

fn pg_scram_continue(
    pass: &str,
    c_nonce: &str,
    client_first_bare: &str,
    server_first: &str,
) -> Result<(String, String), DbFail> {
    let mut r_full = "";
    let mut s_b64 = "";
    let mut iters: u32 = 0;
    for part in server_first.split(',') {
        if let Some(v) = part.strip_prefix("r=") {
            r_full = v;
        } else if let Some(v) = part.strip_prefix("s=") {
            s_b64 = v;
        } else if let Some(v) = part.strip_prefix("i=") {
            iters = v.parse::<u32>().unwrap_or(0);
        }
    }
    if !r_full.starts_with(c_nonce) || s_b64.is_empty() || iters == 0 {
        return Err(DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()));
    }
    let salt = prpl_stdlib::encoding::base64_decode_bytes(s_b64)
        .map_err(|_| DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()))?;
    let salted = prpl_stdlib::crypto::pbkdf2_hmac_sha256(pass.as_bytes(), &salt, iters);
    let client_key = prpl_stdlib::crypto::hmac_sha256_bytes(&salted, b"Client Key");
    let stored_key = prpl_stdlib::crypto::sha256_bytes(&client_key);
    let final_no_proof = format!("c=biws,r={r_full}");
    let auth_msg = format!("{client_first_bare},{server_first},{final_no_proof}");
    let client_sig = prpl_stdlib::crypto::hmac_sha256_bytes(&stored_key, auth_msg.as_bytes());
    let mut proof = [0u8; 32];
    for i in 0..32 {
        proof[i] = client_key[i] ^ client_sig[i];
    }
    let server_key = prpl_stdlib::crypto::hmac_sha256_bytes(&salted, b"Server Key");
    let server_sig = prpl_stdlib::crypto::hmac_sha256_bytes(&server_key, auth_msg.as_bytes());
    let proof_b64 = prpl_stdlib::encoding::base64_encode_bytes(&proof);
    let expected_v = format!(
        "v={}",
        prpl_stdlib::encoding::base64_encode_bytes(&server_sig)
    );
    Ok((format!("{final_no_proof},p={proof_b64}"), expected_v))
}

#[derive(Default)]
struct ScramState {
    nonce: String,
    bare: String,
    expected_v: String,
}

fn pg_handle_auth(
    stream: &mut TcpStream,
    dsn: &PgDsn,
    body: &[u8],
    scram: &mut ScramState,
) -> Result<(), DbFail> {
    let auth = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
    match auth {
        0 => Ok(()),
        3 => {
            let mut pw = dsn.pass.as_bytes().to_vec();
            pw.push(0);
            pg_send_tagged(stream, b'p', &pw)
        }
        10 => {
            scram.nonce = prpl_stdlib::crypto::random_hex(18)
                .unwrap_or_else(|_| "prplscramnonce1234567890".to_owned());
            let (bare, init_payload) = pg_scram_client_first(&scram.nonce);
            scram.bare = bare;
            pg_send_tagged(stream, b'p', &init_payload)
        }
        11 => {
            let sf = std::str::from_utf8(&body[4..])
                .map_err(|_| DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()))?;
            let (c_final, exp_v) = pg_scram_continue(&dsn.pass, &scram.nonce, &scram.bare, sf)?;
            scram.expected_v = exp_v;
            pg_send_tagged(stream, b'p', c_final.as_bytes())
        }
        12 => {
            let sv = std::str::from_utf8(&body[4..])
                .map_err(|_| DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()))?;
            if sv != scram.expected_v {
                return Err(DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()));
            }
            Ok(())
        }
        _ => Err(DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned())),
    }
}

fn pg_handshake(stream: &mut TcpStream, dsn: &PgDsn) -> Result<(), DbFail> {
    let mut startup = Vec::new();
    startup.extend_from_slice(&196_608_u32.to_be_bytes()); // protocol 3.0
    for (k, v) in [("user", &dsn.user), ("database", &dsn.database)] {
        startup.extend_from_slice(k.as_bytes());
        startup.push(0);
        startup.extend_from_slice(v.as_bytes());
        startup.push(0);
    }
    startup.push(0);
    let len = u32::try_from(startup.len() + 4)
        .map_err(|_| DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()))?;
    stream.write_all(&len.to_be_bytes())?;
    stream.write_all(&startup)?;

    let mut scram = ScramState::default();
    loop {
        let (tag, body) = pg_read_msg(stream)?;
        match tag {
            b'R' if body.len() >= 4 => pg_handle_auth(stream, dsn, &body, &mut scram)?,
            b'Z' => return Ok(()),
            b'E' => return Err(DbFail(pg_parse_error_msg(&body))),
            _ => {}
        }
    }
}

fn pg_parse_row_desc(body: &[u8]) -> Vec<String> {
    if body.len() < 2 {
        return Vec::new();
    }
    let count = usize::from(u16::from_be_bytes([body[0], body[1]]));
    let mut cols = Vec::with_capacity(count);
    let mut i = 2;
    for _ in 0..count {
        let end = body[i..]
            .iter()
            .position(|&b| b == 0)
            .map_or(body.len(), |p| i + p);
        cols.push(String::from_utf8_lossy(&body[i..end]).into_owned());
        i = (end + 1 + 18).min(body.len());
    }
    cols
}

fn pg_parse_data_row(body: &[u8], cols: &[String]) -> Value {
    let mut rec = IndexMap::new();
    if body.len() < 2 {
        return Value::Record(rec);
    }
    let count = usize::from(u16::from_be_bytes([body[0], body[1]]));
    let mut i = 2;
    for c in 0..count {
        if i + 4 > body.len() {
            break;
        }
        let flen = i32::from_be_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]);
        i += 4;
        let key = cols.get(c).cloned().unwrap_or_else(|| format!("col_{c}"));
        if flen < 0 {
            rec.insert(key, Value::Null);
        } else {
            let n = usize::try_from(flen).unwrap_or(0).min(body.len() - i);
            let txt = String::from_utf8_lossy(&body[i..i + n]).into_owned();
            rec.insert(key, Value::Text(txt));
            i += n;
        }
    }
    Value::Record(rec)
}

fn pg_parse_cmd_count(body: &[u8]) -> i64 {
    let s = String::from_utf8_lossy(body);
    let trimmed = s.trim_end_matches('\0').trim();
    trimmed
        .rsplit_once(' ')
        .and_then(|(_, n)| n.parse::<i64>().ok())
        .unwrap_or(0)
}

fn pg_send_extended(stream: &mut TcpStream, sql: &str, params: &[Value]) -> Result<(), DbFail> {
    let mut parse = Vec::new();
    parse.push(0); // unnamed stmt
    parse.extend_from_slice(sql.as_bytes());
    parse.push(0);
    parse.extend_from_slice(&0_u16.to_be_bytes());
    pg_send_tagged(stream, b'P', &parse)?;

    let mut bind = Vec::new();
    bind.extend_from_slice(&[0, 0]); // portal "", stmt ""
    bind.extend_from_slice(&0_u16.to_be_bytes()); // text param formats
    let pcount = u16::try_from(params.len())
        .map_err(|_| DbFail(prpl_diag::native::DB_QUERY_FAILED.to_owned()))?;
    bind.extend_from_slice(&pcount.to_be_bytes());
    for p in params {
        if matches!(p, Value::Null) {
            bind.extend_from_slice(&(-1_i32).to_be_bytes());
        } else {
            let s = show_value(p);
            let l = i32::try_from(s.len())
                .map_err(|_| DbFail(prpl_diag::native::DB_QUERY_FAILED.to_owned()))?;
            bind.extend_from_slice(&l.to_be_bytes());
            bind.extend_from_slice(s.as_bytes());
        }
    }
    bind.extend_from_slice(&0_u16.to_be_bytes()); // text result formats
    pg_send_tagged(stream, b'B', &bind)?;
    pg_send_tagged(stream, b'D', &[b'P', 0])?;
    pg_send_tagged(stream, b'E', &[0, 0, 0, 0, 0])?;
    pg_send_tagged(stream, b'S', &[])
}

fn pg_collect_result(stream: &mut TcpStream, want_rows: bool) -> Result<Value, DbFail> {
    let mut cols: Vec<String> = Vec::new();
    let mut rows: Vec<Value> = Vec::new();
    let mut affected: i64 = 0;
    let mut first_err: Option<String> = None;
    loop {
        let (tag, body) = pg_read_msg(stream)?;
        match tag {
            b'T' => cols = pg_parse_row_desc(&body),
            b'D' => rows.push(pg_parse_data_row(&body, &cols)),
            b'C' => affected = pg_parse_cmd_count(&body),
            b'E' => first_err = Some(pg_parse_error_msg(&body)),
            b'Z' => break,
            _ => {}
        }
    }
    let _ = pg_send_tagged(stream, b'X', &[]);
    if let Some(err) = first_err {
        return Err(DbFail(err));
    }
    Ok(if want_rows {
        Value::List(rows)
    } else {
        Value::Int(affected)
    })
}

/// Run a `PostgreSQL` v3 query or exec over a native TCP socket.
pub(super) fn pg_run(dsn_str: &str, sql: &str, params: Option<&[Value]>, want_rows: bool) -> Value {
    let Some(dsn) = parse_pg_dsn(dsn_str) else {
        return db_err(prpl_diag::native::DB_DRIVER_UNAVAILABLE);
    };
    let Ok(mut stream) = TcpStream::connect((dsn.host.as_str(), dsn.port)) else {
        return db_err(prpl_diag::native::DB_CONNECT_FAILED);
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    if let Err(e) = pg_handshake(&mut stream, &dsn) {
        return db_err(e.0);
    }
    let send_res = if let Some(ps) = params {
        pg_send_extended(&mut stream, sql, ps)
    } else {
        let mut q = sql.as_bytes().to_vec();
        q.push(0);
        pg_send_tagged(&mut stream, b'Q', &q)
    };
    if let Err(e) = send_res {
        return db_err(e.0);
    }
    match pg_collect_result(&mut stream, want_rows) {
        Ok(val) => val,
        Err(e) => db_err(e.0),
    }
}

fn pg_connect_fresh(dsn_str: &str) -> Result<TcpStream, Value> {
    let Some(dsn) = parse_pg_dsn(dsn_str) else {
        return Err(db_err(prpl_diag::native::DB_DRIVER_UNAVAILABLE));
    };
    let Ok(mut stream) = TcpStream::connect((dsn.host.as_str(), dsn.port)) else {
        return Err(db_err(prpl_diag::native::DB_CONNECT_FAILED));
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    if let Err(e) = pg_handshake(&mut stream, &dsn) {
        return Err(db_err(e.0));
    }
    Ok(stream)
}

/// Bulk-stream rows into `PostgreSQL` via `COPY ... FROM STDIN` wire frames.
pub(super) fn pg_copy_in(dsn_str: &str, copy_sql: &str, data: &str) -> Value {
    let mut stream = match pg_connect_fresh(dsn_str) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let mut q = copy_sql.as_bytes().to_vec();
    q.push(0);
    if let Err(e) = pg_send_tagged(&mut stream, b'Q', &q) {
        return db_err(e.0);
    }
    loop {
        let (tag, body) = match pg_read_msg(&mut stream) {
            Ok(m) => m,
            Err(e) => return db_err(e.0),
        };
        if tag == b'G' {
            break;
        }
        if tag == b'E' {
            return db_err(pg_parse_error_msg(&body));
        }
    }
    for chunk in data.as_bytes().chunks(65536) {
        if let Err(e) = pg_send_tagged(&mut stream, b'd', chunk) {
            return db_err(e.0);
        }
    }
    if let Err(e) = pg_send_tagged(&mut stream, b'c', &[]) {
        return db_err(e.0);
    }
    match pg_collect_result(&mut stream, false) {
        Ok(v) => v,
        Err(e) => db_err(e.0),
    }
}

fn pg_parse_notify(body: &[u8]) -> Value {
    if body.len() < 5 {
        return Value::Null;
    }
    let pid = i64::from(i32::from_be_bytes([body[0], body[1], body[2], body[3]]));
    let rest = &body[4..];
    let c_end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    let channel = String::from_utf8_lossy(&rest[..c_end]).into_owned();
    let payload_slice = rest.get(c_end + 1..).unwrap_or(&[]);
    let p_end = payload_slice
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(payload_slice.len());
    let payload = String::from_utf8_lossy(&payload_slice[..p_end]).into_owned();
    let mut rec = IndexMap::new();
    rec.insert("pid".to_owned(), Value::Int(pid));
    rec.insert("channel".to_owned(), Value::Text(channel));
    rec.insert("payload".to_owned(), Value::Text(payload));
    Value::Record(rec)
}

/// Subscribe to a `PostgreSQL` `LISTEN` channel and collect `NOTIFY` payloads until `timeout_ms`.
pub(super) fn pg_listen(dsn_str: &str, channel: &str, timeout_ms: u64) -> Value {
    if channel.is_empty()
        || !channel
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return db_err("invalid PostgreSQL LISTEN channel identifier");
    }
    let mut stream = match pg_connect_fresh(dsn_str) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let q = format!("LISTEN {channel}\0");
    if let Err(e) = pg_send_tagged(&mut stream, b'Q', q.as_bytes()) {
        return db_err(e.0);
    }
    let mut events = Vec::new();
    loop {
        let (tag, body) = match pg_read_msg(&mut stream) {
            Ok(m) => m,
            Err(e) => return db_err(e.0),
        };
        if tag == b'A' {
            events.push(pg_parse_notify(&body));
        } else if tag == b'E' {
            return db_err(pg_parse_error_msg(&body));
        } else if tag == b'Z' {
            break;
        }
    }
    let _ = stream.set_read_timeout(Some(Duration::from_millis(timeout_ms.max(1))));
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    while std::time::Instant::now() < deadline {
        match pg_read_msg(&mut stream) {
            Ok((b'A', body)) => events.push(pg_parse_notify(&body)),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = pg_send_tagged(&mut stream, b'X', &[]);
    Value::List(events)
}

fn read_resp_line(reader: &mut BufReader<TcpStream>) -> Result<String, DbFail> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_owned())
}

fn decode_resp(reader: &mut BufReader<TcpStream>) -> Result<Value, DbFail> {
    let line = read_resp_line(reader)?;
    let prefix = line.as_bytes().first().copied().unwrap_or(0);
    let rest = line.get(1..).unwrap_or("");
    match prefix {
        b'+' => Ok(Value::Text(rest.to_owned())),
        b'-' => Err(DbFail(rest.to_owned())),
        b':' => Ok(Value::Int(rest.parse::<i64>().unwrap_or(0))),
        b'$' => {
            let n = rest.parse::<i64>().unwrap_or(-1);
            if n < 0 {
                return Ok(Value::Null);
            }
            let len = usize::try_from(n).unwrap_or(0);
            let mut buf = vec![0u8; len + 2];
            reader.read_exact(&mut buf)?;
            Ok(Value::Text(
                String::from_utf8_lossy(&buf[..len]).into_owned(),
            ))
        }
        b'*' => {
            let n = rest.parse::<i64>().unwrap_or(-1);
            if n < 0 {
                return Ok(Value::Null);
            }
            let mut items = Vec::new();
            for _ in 0..n {
                items.push(decode_resp(reader)?);
            }
            Ok(Value::List(items))
        }
        _ => Err(DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned())),
    }
}

/// Execute a Redis RESP2 command over a native TCP socket.
pub(super) fn redis_cmd(addr: &str, cmd: &[Value]) -> Value {
    let host_port = addr.strip_prefix("redis://").unwrap_or(addr);
    let host_port = host_port.split('/').next().unwrap_or(host_port);
    let Ok(mut stream) = TcpStream::connect(host_port) else {
        return db_err(prpl_diag::native::DB_CONNECT_FAILED);
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut wire = format!("*{}\r\n", cmd.len());
    for arg in cmd {
        let s = show_value(arg);
        let _ = write!(wire, "${}\r\n{s}\r\n", s.len());
    }
    if let Err(e) = stream.write_all(wire.as_bytes()) {
        return db_err(e.to_string());
    }
    let mut reader = BufReader::new(stream);
    match decode_resp(&mut reader) {
        Ok(v) => v,
        Err(e) => db_err(e.0),
    }
}
