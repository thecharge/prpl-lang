//! Extended `std/http` runtime for `prpl-vm`: `serve_tls`, `file`, `parse_multipart`,
//! and live WebSocket (`ws_upgrade`, `ws_send`, `ws_recv`, `ws_close`).

use crate::eval::{Control, Vm};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
use prpl_stdlib::http_utils;
use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
use native_tls::{Identity, TlsAcceptor};
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::TcpListener;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

fn http_err(msg: impl Into<String>) -> Value {
    Value::Err {
        kind: "HttpError".to_owned(),
        message: msg.into(),
        fields: BTreeMap::new(),
    }
}

fn sarg(args: &[Value], i: usize) -> String {
    args.get(i).map_or_else(String::new, show_value)
}

fn iarg(args: &[Value], i: usize, default: i64) -> i64 {
    match args.get(i) {
        Some(Value::Int(v)) => *v,
        _ => default,
    }
}

/// Pure `http.parse_multipart(body, boundary)`.
pub(super) fn eval_http_parse_multipart(args: &[Value]) -> Value {
    let body = sarg(args, 0);
    let boundary = sarg(args, 1);
    match http_utils::parse_multipart(&body, &boundary) {
        Ok(parts) => Value::List(
            parts
                .into_iter()
                .map(|p| {
                    let mut rec = IndexMap::new();
                    rec.insert("name".to_owned(), Value::Text(p.name));
                    rec.insert(
                        "filename".to_owned(),
                        p.filename.map_or(Value::Null, Value::Text),
                    );
                    rec.insert("content_type".to_owned(), Value::Text(p.content_type));
                    rec.insert("body".to_owned(), Value::Text(p.body));
                    Value::Record(rec)
                })
                .collect(),
        ),
        Err(msg) => http_err(msg),
    }
}

impl Vm<'_> {
    /// Dispatch extended `std/http` methods (`serve_tls`, `file`, `parse_multipart`, `ws_*`).
    pub(super) fn eval_http_ext(
        &mut self,
        func: &str,
        args: &[Value],
        line: usize,
    ) -> Result<Option<Value>, Control> {
        match func {
            "parse_multipart" => Ok(Some(eval_http_parse_multipart(args))),
            "file" => Ok(Some(self.eval_http_file(args))),
            "serve_tls" => self.eval_http_serve_tls(args, line).map(Some),
            "ws_upgrade" => Ok(Some(self.eval_ws_upgrade(args))),
            "ws_send" => Ok(Some(self.eval_ws_send(args))),
            "ws_recv" => Ok(Some(self.eval_ws_recv(args))),
            "ws_close" => Ok(Some(self.eval_ws_close(args))),
            _ => Ok(None),
        }
    }

    fn eval_http_file(&self, args: &[Value]) -> Value {
        if self.cfg.forbid_io {
            return http_err("http.file is disabled in unit tests");
        }
        let path = sarg(args, 0);
        let explicit_ct = sarg(args, 1);
        let content_type = if explicit_ct.is_empty() {
            http_utils::guess_mime_type(&path).to_owned()
        } else {
            explicit_ct
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let size = i64::try_from(bytes.len()).unwrap_or(0);
                let body = String::from_utf8_lossy(&bytes).into_owned();
                let mut rec = IndexMap::new();
                rec.insert("status".to_owned(), Value::Int(200));
                rec.insert("content_type".to_owned(), Value::Text(content_type));
                rec.insert("body".to_owned(), Value::Text(body));
                rec.insert("size".to_owned(), Value::Int(size));
                Value::Record(rec)
            }
            Err(e) => http_err(e.to_string()),
        }
    }

    fn eval_ws_upgrade(&mut self, args: &[Value]) -> Value {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
            return http_err("ws_upgrade is unavailable on wasm32");
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let conn = iarg(args, 0, 0);
            let key = sarg(args, 1);
            let accept = http_utils::ws_accept_key(&key);
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            match self.net_state.write_all_bytes(conn, resp.as_bytes()) {
                Ok(_) => Value::Int(conn),
                Err(e) => http_err(e),
            }
        }
    }

    fn eval_ws_send(&mut self, args: &[Value]) -> Value {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
            return http_err("ws_send is unavailable on wasm32");
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let conn = iarg(args, 0, 0);
            let data = sarg(args, 1);
            let opcode = u8::try_from(iarg(args, 2, 1).clamp(0, 15)).unwrap_or(1);
            let frame = http_utils::ws_frame_encode(opcode, data.as_bytes(), false);
            match self.net_state.write_all_bytes(conn, &frame) {
                Ok(n) => Value::Int(i64::try_from(n).unwrap_or(0)),
                Err(e) => http_err(e),
            }
        }
    }

    fn eval_ws_recv(&mut self, args: &[Value]) -> Value {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
            return http_err("ws_recv is unavailable on wasm32");
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let conn = iarg(args, 0, 0);
            let hdr = match self.net_state.read_exact_bytes(conn, 2) {
                Ok(h) => h,
                Err(e) => return http_err(e),
            };
            let mut raw = hdr.clone();
            let masked = (hdr[1] & 0x80) != 0;
            let len7 = usize::from(hdr[1] & 0x7f);
            let payload_len = if len7 == 126 {
                match self.net_state.read_exact_bytes(conn, 2) {
                    Ok(b) => {
                        raw.extend_from_slice(&b);
                        usize::from(u16::from_be_bytes([b[0], b[1]]))
                    }
                    Err(e) => return http_err(e),
                }
            } else if len7 == 127 {
                match self.net_state.read_exact_bytes(conn, 8) {
                    Ok(b) => {
                        raw.extend_from_slice(&b);
                        let n =
                            u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
                        usize::try_from(n).unwrap_or(0)
                    }
                    Err(e) => return http_err(e),
                }
            } else {
                len7
            };
            let rest_len = payload_len + if masked { 4 } else { 0 };
            if rest_len > 0 {
                match self.net_state.read_exact_bytes(conn, rest_len) {
                    Ok(b) => raw.extend_from_slice(&b),
                    Err(e) => return http_err(e),
                }
            }
            match http_utils::ws_frame_decode(&raw) {
                Ok(f) => {
                    let mut rec = IndexMap::new();
                    rec.insert("fin".to_owned(), Value::Bool(f.fin));
                    rec.insert("opcode".to_owned(), Value::Int(i64::from(f.opcode)));
                    rec.insert("masked".to_owned(), Value::Bool(f.masked));
                    rec.insert("payload".to_owned(), Value::Text(f.payload));
                    Value::Record(rec)
                }
                Err(msg) => http_err(msg),
            }
        }
    }

    fn eval_ws_close(&mut self, args: &[Value]) -> Value {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let conn = iarg(args, 0, 0);
            let code = u16::try_from(iarg(args, 1, 1000).clamp(1000, 4999)).unwrap_or(1000);
            let reason = sarg(args, 2);
            let mut payload = Vec::with_capacity(2 + reason.len());
            payload.extend_from_slice(&code.to_be_bytes());
            payload.extend_from_slice(reason.as_bytes());
            let frame = http_utils::ws_frame_encode(8, &payload, false);
            let _ = self.net_state.write_all_bytes(conn, &frame);
            self.net_state.close_handle(conn);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
        }
        Value::Void
    }

    fn eval_http_serve_tls(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        if self.cfg.forbid_io {
            let tname = self.cfg.test_name.as_deref().unwrap_or("unit");
            return Err(Control::Fault(VmFault::new(
                prpl_diag::code::F007,
                line,
                prpl_diag::runtime::unit_http_serve(tname),
            )));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = args;
            return Ok(http_err(prpl_diag::runtime::HTTP_BROWSER_UNAVAILABLE));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.serve_tls_host(args, line)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn serve_tls_host(&mut self, args: &[Value], line: usize) -> Result<Value, Control> {
        let addr = sarg(args, 0);
        let Some(Value::Record(tls_opts)) = args.get(1) else {
            return Ok(http_err("serve_tls requires a tls options record"));
        };
        let Some(handler) = args.get(2).cloned() else {
            return Ok(http_err("serve_tls requires a handler function"));
        };
        let max_req = iarg(args, 3, 0);
        let (cert_pem, key_pem) = match resolve_tls_pem(tls_opts) {
            Ok(pair) => pair,
            Err(msg) => return Ok(http_err(msg)),
        };
        let identity = match Identity::from_pkcs8(&cert_pem, &key_pem) {
            Ok(id) => id,
            Err(e) => return Ok(http_err(format!("invalid TLS identity: {e}"))),
        };
        let acceptor = match TlsAcceptor::new(identity) {
            Ok(a) => a,
            Err(e) => return Ok(http_err(format!("TLS acceptor error: {e}"))),
        };
        let listener = match TcpListener::bind(&addr) {
            Ok(l) => l,
            Err(e) => return Ok(http_err(e.to_string())),
        };
        let mut served = 0i64;
        while max_req <= 0 || served < max_req {
            let Ok((tcp, _)) = listener.accept() else {
                break;
            };
            let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
            let Ok(mut tls) = acceptor.accept(tcp) else {
                continue;
            };
            let mut buf = vec![0u8; 65536];
            let Ok(n) = tls.read(&mut buf) else {
                continue;
            };
            if n == 0 {
                continue;
            }
            let req = parse_simple_http_req(&buf[..n]);
            let resp = self.invoke_value(handler.clone(), vec![req], line)?;
            let raw_resp = format_simple_http_resp(&resp);
            let _ = tls.write_all(raw_resp.as_bytes());
            let _ = tls.flush();
            served += 1;
        }
        Ok(Value::Int(served))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_tls_pem(opts: &IndexMap<String, Value>) -> Result<(Vec<u8>, Vec<u8>), String> {
    let cert = if let Some(Value::Text(p)) = opts.get("cert_path") {
        std::fs::read(p).map_err(|e| e.to_string())?
    } else if let Some(Value::Text(pem)) = opts.get("cert_pem") {
        pem.as_bytes().to_vec()
    } else {
        return Err(prpl_diag::error_text!(missing_tls_cert).to_owned());
    };
    let key = if let Some(Value::Text(p)) = opts.get("key_path") {
        std::fs::read(p).map_err(|e| e.to_string())?
    } else if let Some(Value::Text(pem)) = opts.get("key_pem") {
        pem.as_bytes().to_vec()
    } else {
        return Err(prpl_diag::error_text!(missing_tls_key).to_owned());
    };
    Ok((cert, key))
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_simple_http_req(raw: &[u8]) -> Value {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_ref(), ""));
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let full_path = parts.next().unwrap_or("/");
    let (path, query) = full_path.split_once('?').unwrap_or((full_path, ""));
    let mut headers = IndexMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(
                k.trim().to_ascii_lowercase(),
                Value::Text(v.trim().to_owned()),
            );
        }
    }
    let mut rec = IndexMap::new();
    rec.insert("method".to_owned(), Value::Text(method.to_owned()));
    rec.insert("path".to_owned(), Value::Text(path.to_owned()));
    rec.insert("query".to_owned(), Value::Text(query.to_owned()));
    rec.insert("headers".to_owned(), Value::Record(headers));
    rec.insert("body".to_owned(), Value::Text(body.to_owned()));
    Value::Record(rec)
}

#[cfg(not(target_arch = "wasm32"))]
fn format_simple_http_resp(resp: &Value) -> String {
    let (status, ct, body) = match resp {
        Value::Record(r) => {
            let st = match r.get("status") {
                Some(Value::Int(s)) => *s,
                _ => 200,
            };
            let ct = r
                .get("content_type")
                .map_or_else(|| "text/plain; charset=utf-8".to_owned(), show_value);
            let body = r.get("body").map_or_else(String::new, show_value);
            (st, ct, body)
        }
        other => (
            200,
            "text/plain; charset=utf-8".to_owned(),
            show_value(other),
        ),
    };
    format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
