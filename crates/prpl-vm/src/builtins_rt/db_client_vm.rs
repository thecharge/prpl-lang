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

    loop {
        let (tag, body) = pg_read_msg(stream)?;
        match tag {
            b'R' if body.len() >= 4 => {
                let auth = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                if auth == 3 {
                    let mut pw = dsn.pass.as_bytes().to_vec();
                    pw.push(0);
                    pg_send_tagged(stream, b'p', &pw)?;
                } else if auth != 0 {
                    return Err(DbFail(prpl_diag::native::DB_PROTOCOL_ERROR.to_owned()));
                }
            }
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
