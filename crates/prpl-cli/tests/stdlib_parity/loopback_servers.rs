//! Stateful loopback HTTP/1.1, `PostgreSQL` v3, and Redis RESP2 servers for real stdlib parity round-trips.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Default)]
struct PgState {
    rows: BTreeMap<i64, String>,
}

#[derive(Default)]
struct RedisState {
    kv: BTreeMap<String, String>,
    counters: BTreeMap<String, i64>,
}

/// Active loopback HTTP, `PostgreSQL` v3, and Redis RESP2 servers bound to ephemeral ports.
pub struct LoopbackSuite {
    pub http_port: u16,
    pub pg_port: u16,
    pub redis_port: u16,
    stop: Arc<AtomicBool>,
    handles: Vec<thread::JoinHandle<()>>,
}

impl LoopbackSuite {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (http_port, h1) = spawn_loopback_http(Arc::clone(&stop));
        let (pg_port, h2) = spawn_loopback_pg(Arc::clone(&stop));
        let (redis_port, h3) = spawn_loopback_redis(Arc::clone(&stop));
        Self {
            http_port,
            pg_port,
            redis_port,
            stop,
            handles: vec![h1, h2, h3],
        }
    }

    pub fn render_source(&self, template: &str) -> String {
        template
            .replace("__HTTP_PORT__", &self.http_port.to_string())
            .replace("__PG_PORT__", &self.pg_port.to_string())
            .replace("__REDIS_PORT__", &self.redis_port.to_string())
    }
}

impl Drop for LoopbackSuite {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn spawn_accept_loop<F>(stop: Arc<AtomicBool>, handler: F) -> (u16, thread::JoinHandle<()>)
where
    F: Fn(TcpStream) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback listener");
    let port = listener.local_addr().expect("local_addr").port();
    listener.set_nonblocking(true).expect("set_nonblocking");
    let handle = thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    handler(stream);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });
    (port, handle)
}

fn spawn_loopback_http(stop: Arc<AtomicBool>) -> (u16, thread::JoinHandle<()>) {
    spawn_accept_loop(stop, handle_http_conn)
}

fn handle_http_conn(mut stream: TcpStream) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let path = parts.next().unwrap_or("/").to_owned();
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_len];
    if content_len > 0 {
        let _ = reader.read_exact(&mut body);
    }
    let payload = format!("{method}:{path}:{}", String::from_utf8_lossy(&body));
    let wire_body = if method == "HEAD" {
        ""
    } else {
        payload.as_str()
    };
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        wire_body
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn pg_frame(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 5);
    out.push(tag);
    let len = u32::try_from(payload.len() + 4).unwrap_or(4);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn pg_row_desc(cols: &[&str]) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&u16::try_from(cols.len()).unwrap_or(0).to_be_bytes());
    for col in cols {
        p.extend_from_slice(col.as_bytes());
        p.push(0);
        p.extend_from_slice(&[0u8; 18]);
    }
    pg_frame(b'T', &p)
}

fn pg_data_row(vals: &[String]) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend_from_slice(&u16::try_from(vals.len()).unwrap_or(0).to_be_bytes());
    for v in vals {
        p.extend_from_slice(&i32::try_from(v.len()).unwrap_or(0).to_be_bytes());
        p.extend_from_slice(v.as_bytes());
    }
    pg_frame(b'D', &p)
}

fn pg_read_frame(stream: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut hdr = [0u8; 5];
    stream.read_exact(&mut hdr).ok()?;
    let flen = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
    let mut body = vec![0u8; flen.saturating_sub(4)];
    stream.read_exact(&mut body).ok()?;
    Some((hdr[0], body))
}

fn pg_parse_bind_params(body: &[u8]) -> Vec<String> {
    let mut idx = 0usize;
    for _ in 0..2 {
        while idx < body.len() && body[idx] != 0 {
            idx += 1;
        }
        idx = idx.saturating_add(1);
    }
    if idx + 2 > body.len() {
        return Vec::new();
    }
    let fmt_cnt = u16::from_be_bytes([body[idx], body[idx + 1]]) as usize;
    idx += 2 + fmt_cnt * 2;
    if idx + 2 > body.len() {
        return Vec::new();
    }
    let param_cnt = u16::from_be_bytes([body[idx], body[idx + 1]]) as usize;
    idx += 2;
    let mut params = Vec::with_capacity(param_cnt);
    for _ in 0..param_cnt {
        if idx + 4 > body.len() {
            break;
        }
        let plen = usize::try_from(i32::from_be_bytes([
            body[idx],
            body[idx + 1],
            body[idx + 2],
            body[idx + 3],
        ]))
        .ok();
        idx += 4;
        let Some(plen) = plen else {
            params.push(String::new());
            continue;
        };
        let end = (idx + plen).min(body.len());
        params.push(String::from_utf8_lossy(&body[idx..end]).into_owned());
        idx = end;
    }
    params
}

fn spawn_loopback_pg(stop: Arc<AtomicBool>) -> (u16, thread::JoinHandle<()>) {
    let state = Arc::new(Mutex::new(PgState::default()));
    spawn_accept_loop(stop, move |stream| handle_pg_conn(stream, &state))
}

fn pg_accept_startup(stream: &mut TcpStream) -> bool {
    let mut len_buf = [0u8; 4];
    if stream.read_exact(&mut len_buf).is_err() {
        return false;
    }
    let slen = u32::from_be_bytes(len_buf) as usize;
    let mut startup = vec![0u8; slen.saturating_sub(4)];
    if stream.read_exact(&mut startup).is_err() {
        return false;
    }
    let _ = stream.write_all(&pg_frame(b'R', &3_u32.to_be_bytes()));
    let Some((b'p', _)) = pg_read_frame(stream) else {
        return false;
    };
    let _ = stream.write_all(&pg_frame(b'R', &0_u32.to_be_bytes()));
    let _ = stream.write_all(&pg_frame(b'Z', b"I"));
    true
}

fn handle_pg_conn(mut stream: TcpStream, state: &Arc<Mutex<PgState>>) {
    if !pg_accept_startup(&mut stream) {
        return;
    }
    let mut ext_sql = String::new();
    let mut ext_params = Vec::new();
    while let Some((tag, body)) = pg_read_frame(&mut stream) {
        match tag {
            b'Q' => {
                let sql = String::from_utf8_lossy(&body)
                    .trim_end_matches('\0')
                    .to_owned();
                handle_pg_simple(&mut stream, state, &sql);
                return;
            }
            b'P' => {
                let mut parts = body.split(|&b| b == 0);
                let _stmt_name = parts.next();
                ext_sql = String::from_utf8_lossy(parts.next().unwrap_or(&[])).into_owned();
            }
            b'B' => ext_params = pg_parse_bind_params(&body),
            b'S' => {
                handle_pg_extended(&mut stream, state, &ext_sql, &ext_params);
                return;
            }
            b'X' => return,
            _ => {}
        }
    }
}

fn handle_pg_simple(stream: &mut TcpStream, state: &Arc<Mutex<PgState>>, sql: &str) {
    let upper = sql.to_ascii_uppercase();
    if upper.starts_with("CREATE TABLE") {
        state.lock().expect("pg lock").rows.clear();
        let _ = stream.write_all(&pg_frame(b'C', b"CREATE TABLE\0"));
    } else if upper.starts_with("INSERT INTO ITEMS VALUES") {
        let count = insert_item_from_sql(state, sql);
        let cmd = format!("INSERT 0 {count}\0");
        let _ = stream.write_all(&pg_frame(b'C', cmd.as_bytes()));
    } else if upper.starts_with("DELETE FROM ITEMS") {
        let count = delete_item_from_sql(state, sql);
        let cmd = format!("DELETE {count}\0");
        let _ = stream.write_all(&pg_frame(b'C', cmd.as_bytes()));
    } else {
        send_pg_all_rows(stream, state);
    }
    let _ = stream.write_all(&pg_frame(b'Z', b"I"));
}

fn insert_item_from_sql(state: &Arc<Mutex<PgState>>, sql: &str) -> usize {
    let Some(open) = sql.find('(') else { return 0 };
    let Some(close) = sql[open + 1..].find(')') else {
        return 0;
    };
    let inner = &sql[open + 1..open + 1 + close];
    let Some((id_s, name_s)) = inner.split_once(',') else {
        return 0;
    };
    let Ok(id) = id_s.trim().parse::<i64>() else {
        return 0;
    };
    let name = name_s.trim().trim_matches('\'').to_owned();
    state.lock().expect("pg lock").rows.insert(id, name);
    1
}

fn delete_item_from_sql(state: &Arc<Mutex<PgState>>, sql: &str) -> usize {
    let Some(eq) = sql.rfind('=') else { return 0 };
    let Ok(id) = sql[eq + 1..].trim().parse::<i64>() else {
        return 0;
    };
    usize::from(state.lock().expect("pg lock").rows.remove(&id).is_some())
}

fn send_pg_all_rows(stream: &mut TcpStream, state: &Arc<Mutex<PgState>>) {
    let rows: Vec<(i64, String)> = state
        .lock()
        .expect("pg lock")
        .rows
        .iter()
        .map(|(&k, v)| (k, v.clone()))
        .collect();
    let _ = stream.write_all(&pg_row_desc(&["id", "name"]));
    for (id, name) in &rows {
        let _ = stream.write_all(&pg_data_row(&[id.to_string(), name.clone()]));
    }
    let cmd = format!("SELECT {}\0", rows.len());
    let _ = stream.write_all(&pg_frame(b'C', cmd.as_bytes()));
}

fn handle_pg_extended(
    stream: &mut TcpStream,
    state: &Arc<Mutex<PgState>>,
    _sql: &str,
    params: &[String],
) {
    let target_id = params.first().and_then(|s| s.parse::<i64>().ok());
    let matched = target_id.and_then(|id| {
        state
            .lock()
            .expect("pg lock")
            .rows
            .get(&id)
            .map(|name| (id, name.clone()))
    });
    let _ = stream.write_all(&pg_row_desc(&["id", "name"]));
    let count = if let Some((id, name)) = matched {
        let _ = stream.write_all(&pg_data_row(&[id.to_string(), name]));
        1
    } else {
        0
    };
    let cmd = format!("SELECT {count}\0");
    let _ = stream.write_all(&pg_frame(b'C', cmd.as_bytes()));
    let _ = stream.write_all(&pg_frame(b'Z', b"I"));
}

fn spawn_loopback_redis(stop: Arc<AtomicBool>) -> (u16, thread::JoinHandle<()>) {
    let state = Arc::new(Mutex::new(RedisState::default()));
    spawn_accept_loop(stop, move |stream| handle_redis_conn(stream, &state))
}

fn handle_redis_conn(mut stream: TcpStream, state: &Arc<Mutex<RedisState>>) {
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut hdr = String::new();
    if reader.read_line(&mut hdr).unwrap_or(0) == 0 {
        return;
    }
    let n: usize = hdr.trim().trim_start_matches('*').parse().unwrap_or(0);
    let mut parts = Vec::with_capacity(n);
    for _ in 0..n {
        let mut len_line = String::new();
        if reader.read_line(&mut len_line).unwrap_or(0) == 0 {
            return;
        }
        let blen: usize = len_line.trim().trim_start_matches('$').parse().unwrap_or(0);
        let mut buf = vec![0u8; blen + 2];
        if reader.read_exact(&mut buf).is_err() {
            return;
        }
        parts.push(String::from_utf8_lossy(&buf[..blen]).into_owned());
    }
    let reply = eval_redis_cmd(state, &parts);
    let _ = stream.write_all(reply.as_bytes());
}

fn eval_redis_cmd(state: &Arc<Mutex<RedisState>>, parts: &[String]) -> String {
    let cmd = parts.first().map_or("", String::as_str);
    let k = parts.get(1).cloned().unwrap_or_default();
    let v = parts.get(2).cloned().unwrap_or_default();
    let mut guard = state.lock().expect("redis lock");
    match cmd {
        "PING" => "+PONG\r\n".to_owned(),
        "SET" => {
            guard.kv.insert(k, v);
            "+OK\r\n".to_owned()
        }
        "GET" => match guard.kv.get(&k) {
            Some(val) => format!("${}\r\n{val}\r\n", val.len()),
            None => "$-1\r\n".to_owned(),
        },
        "DEL" => {
            let removed = i32::from(guard.kv.remove(&k).is_some());
            format!(":{removed}\r\n")
        }
        "INCR" => {
            let entry = guard.counters.entry(k).or_insert(0);
            *entry += 1;
            format!(":{entry}\r\n")
        }
        _ => "-ERR unknown\r\n".to_owned(),
    }
}
