//! Extended `std/http` runtime for `prpl-vm`: `serve_tls`, `file`, `parse_multipart`,
//! and live WebSocket (`ws_upgrade`, `ws_send`, `ws_recv`, `ws_close`).

use crate::eval::{Control, Vm};
use crate::value::{Value, VmFault, show_value};
use indexmap::IndexMap;
use prpl_stdlib::http_utils;
use std::collections::BTreeMap;
use std::io::Read;

#[cfg(not(target_arch = "wasm32"))]
use native_tls::{Identity, Protocol, TlsAcceptor};
#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::net::TcpListener;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

const MAX_HTTP_FILE_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const MAX_WS_FRAME_BYTES: usize = 4 * 1024 * 1024;

fn valid_ct_value(s: &str) -> bool {
    !s.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7F)
}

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
        if path.is_empty() || path.contains('\0') {
            return http_err("invalid file path");
        }
        let explicit_ct = sarg(args, 1);
        let content_type = if explicit_ct.is_empty() {
            http_utils::guess_mime_type(&path).to_owned()
        } else if valid_ct_value(&explicit_ct) {
            explicit_ct
        } else {
            return http_err("invalid content_type header");
        };
        let meta = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(e) => return http_err(e.to_string()),
        };
        if !meta.is_file() {
            return http_err("http.file requires a regular file");
        }
        if meta.len() > MAX_HTTP_FILE_BYTES {
            return http_err("file exceeds maximum size limit");
        }
        let mut bytes = Vec::new();
        let file = match std::fs::File::open(&path) {
            Ok(f) => f,
            Err(e) => return http_err(e.to_string()),
        };
        if let Err(e) = std::io::Read::take(file, MAX_HTTP_FILE_BYTES + 1).read_to_end(&mut bytes) {
            return http_err(e.to_string());
        }
        if bytes.len() as u64 > MAX_HTTP_FILE_BYTES {
            return http_err("file exceeds maximum size limit");
        }
        let size = i64::try_from(bytes.len()).unwrap_or(0);
        let body = String::from_utf8_lossy(&bytes).into_owned();
        let mut rec = IndexMap::new();
        rec.insert("status".to_owned(), Value::Int(200));
        rec.insert("content_type".to_owned(), Value::Text(content_type));
        rec.insert("body".to_owned(), Value::Text(body));
        rec.insert("size".to_owned(), Value::Int(size));
        Value::Record(rec)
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

    #[cfg(not(target_arch = "wasm32"))]
    fn read_ws_payload_len(
        &mut self,
        conn: i64,
        len7: usize,
        raw: &mut Vec<u8>,
    ) -> Result<usize, String> {
        let payload_len = if len7 == 126 {
            let b = self.net_state.read_exact_bytes(conn, 2)?;
            raw.extend_from_slice(&b);
            usize::from(u16::from_be_bytes([b[0], b[1]]))
        } else if len7 == 127 {
            let b = self.net_state.read_exact_bytes(conn, 8)?;
            raw.extend_from_slice(&b);
            let n = u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            if (n >> 63) != 0 || n > MAX_WS_FRAME_BYTES as u64 {
                return Err(prpl_diag::native::HTTP_INVALID_LIMITS.to_owned());
            }
            usize::try_from(n).map_err(|_| prpl_diag::native::HTTP_INVALID_LIMITS.to_owned())?
        } else {
            len7
        };
        Ok(payload_len)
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
            let payload_len = match self.read_ws_payload_len(conn, len7, &mut raw) {
                Ok(n) => n,
                Err(e) => return http_err(e),
            };
            let Some(rest_len) = payload_len.checked_add(if masked { 4 } else { 0 }) else {
                return http_err("WebSocket frame size overflow");
            };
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
        let mut tls_builder = TlsAcceptor::builder(identity);
        tls_builder.min_protocol_version(Some(Protocol::Tlsv12));
        let acceptor = match tls_builder.build() {
            Ok(a) => a,
            Err(e) => return Ok(http_err(format!("TLS acceptor error: {e}"))),
        };
        let listener = match TcpListener::bind(&addr) {
            Ok(l) => l,
            Err(e) => return Ok(http_err(e.to_string())),
        };
        let limits = super::http_input::Limits::default_limits();
        let mut rows = crate::float_row::LiveRows::default();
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
            let available = self.http_available();
            let (req, _reserved, _upload) =
                match super::http_input::request(&mut rows, &mut tls, limits, available) {
                    Ok(parsed) => parsed,
                    Err(err_resp) => {
                        let _ = tls.write_all(err_resp.as_bytes());
                        let _ = tls.flush();
                        continue;
                    }
                };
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
    if !(100..=599).contains(&status) || !valid_ct_value(&ct) {
        return "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned();
    }
    let reason = super::http_client_vm::status_reason(status);
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::VmConfig;

    #[test]
    fn owasp_f05_f11_f18_file_and_response_hardening() {
        let cfg = VmConfig::default();
        let vm = Vm::new(&cfg);

        let dir_path = std::env::temp_dir().to_string_lossy().into_owned();
        for (args, needle) in [
            (vec![Value::Text(String::new())], "invalid file path"),
            (
                vec![Value::Text("bad\0path".to_owned())],
                "invalid file path",
            ),
            (vec![Value::Text(dir_path)], "regular file"),
            (
                vec![
                    Value::Text("/etc/hosts".to_owned()),
                    Value::Text("text/plain\r\nX-Evil: 1".to_owned()),
                ],
                "invalid content_type",
            ),
            (
                vec![
                    Value::Text("/etc/hosts".to_owned()),
                    Value::Text("text/plain\x7f".to_owned()),
                ],
                "invalid content_type",
            ),
        ] {
            let res = vm.eval_http_file(&args);
            assert!(
                matches!(res, Value::Err { ref kind, ref message, .. } if kind == "HttpError" && message.contains(needle)),
                "expected {needle} for {args:?}, got {res:?}"
            );
        }
        assert!(valid_ct_value("text/plain\t"));

        // format_simple_http_resp rejects out-of-range status and CRLF content_type.
        for (st, ct) in [
            (99, "text/plain"),
            (600, "text/plain"),
            (200, "text/plain\r\nX-Evil: 1"),
            (200, "text/plain\x00"),
        ] {
            let mut rec = IndexMap::new();
            rec.insert("status".to_owned(), Value::Int(st));
            rec.insert("content_type".to_owned(), Value::Text(ct.to_owned()));
            rec.insert("body".to_owned(), Value::Text("hi".to_owned()));
            let raw = format_simple_http_resp(&Value::Record(rec));
            assert!(raw.starts_with("HTTP/1.1 500 Internal Server Error\r\n"));
            assert!(raw.contains("Content-Length: 0\r\n"));
        }

        let mut ok_rec = IndexMap::new();
        ok_rec.insert("status".to_owned(), Value::Int(599));
        ok_rec.insert(
            "content_type".to_owned(),
            Value::Text("text/plain".to_owned()),
        );
        ok_rec.insert("body".to_owned(), Value::Text("ok".to_owned()));
        let ok_raw = format_simple_http_resp(&Value::Record(ok_rec));
        assert!(ok_raw.starts_with("HTTP/1.1 599 "));
        assert!(ok_raw.ends_with("\r\n\r\nok"));
    }

    #[test]
    fn owasp_f07_ws_recv_rejects_msb_and_oversized_64bit_frames() {
        let cfg = VmConfig::default();
        let mut vm = Vm::new(&cfg);
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr").to_string();
        let srv = std::thread::spawn(move || {
            // Frame 1: MSB set (RFC 6455 violation).
            let (mut s1, _) = listener.accept().expect("a1");
            let mut f1 = vec![0x81u8, 127u8];
            f1.extend_from_slice(&0x8000_0000_0000_0005u64.to_be_bytes());
            let _ = s1.write_all(&f1);
            // Frame 2: > 4 MiB cap.
            let (mut s2, _) = listener.accept().expect("a2");
            let mut f2 = vec![0x81u8, 127u8];
            f2.extend_from_slice(&((MAX_WS_FRAME_BYTES as u64) + 1).to_be_bytes());
            let _ = s2.write_all(&f2);
            // Frame 3: Valid 64-bit length (5 bytes).
            let (mut s3, _) = listener.accept().expect("a3");
            let mut f3 = vec![0x81u8, 127u8];
            f3.extend_from_slice(&5u64.to_be_bytes());
            f3.extend_from_slice(b"hello");
            let _ = s3.write_all(&f3);
            // Frame 4: Truncated 126-length frame.
            let (mut s4, _) = listener.accept().expect("a4");
            let _ = s4.write_all(&[0x81u8, 126u8]);
            // Frame 5: Truncated 127-length frame.
            let (mut s5, _) = listener.accept().expect("a5");
            let _ = s5.write_all(&[0x81u8, 127u8]);
        });

        for expect_ok in [false, false, true, false, false] {
            let conn = vm
                .eval_std_net_call(
                    "tcp_connect",
                    &[Value::Text(addr.clone()), Value::Int(2000)],
                )
                .expect("connect");
            let res = vm.eval_ws_recv(std::slice::from_ref(&conn));
            if expect_ok {
                let Value::Record(rec) = res else {
                    panic!("expected valid frame, got {res:?}");
                };
                assert_eq!(rec.get("payload"), Some(&Value::Text("hello".to_owned())));
            } else {
                assert!(matches!(res, Value::Err { ref kind, .. } if kind == "HttpError"));
            }
            vm.eval_std_net_call("tcp_close", &[conn]);
        }
        srv.join().expect("srv");
    }
}
