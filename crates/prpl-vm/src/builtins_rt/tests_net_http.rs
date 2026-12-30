//! Unit tests for `net_calls.rs`, `http_url_ws.rs`, `http_ext.rs`, `http_client_vm.rs`, and `std/path` dispatch.

use super::http_client_vm::parse_http_url;
use super::http_url_ws::eval_http_url_ws;
use crate::eval::{Vm, VmConfig};
use crate::value::Value;
use indexmap::IndexMap;
use std::io::{Read, Write};
use std::net::TcpListener;

fn txt(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn rec_field<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Record(m) => m.get(k).unwrap_or_else(|| panic!("missing field {k}")),
        other => panic!("expected Record, got {other:?}"),
    }
}

fn as_text(v: &Value) -> &str {
    match v {
        Value::Text(s) => s.as_str(),
        other => panic!("expected Text, got {other:?}"),
    }
}

fn is_err(v: &Value) -> bool {
    matches!(v, Value::Err { .. })
}

#[test]
fn net_tcp_udp_unix_roundtrip() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);

    let lid = vm
        .eval_std_net_call("tcp_listen", &[txt("127.0.0.1:0")])
        .expect("ok");
    let laddr = as_text(
        &vm.eval_std_net_call("local_addr", std::slice::from_ref(&lid))
            .expect("ok"),
    )
    .to_owned();
    let cid = vm
        .eval_std_net_call("tcp_connect", &[txt(&laddr), Value::Int(2000)])
        .expect("ok");
    let sid = vm
        .eval_std_net_call("tcp_accept", std::slice::from_ref(&lid))
        .expect("ok");
    assert_eq!(
        vm.eval_std_net_call("tcp_set_nodelay", &[cid.clone(), Value::Bool(true)]),
        Some(Value::Void)
    );
    assert!(
        !as_text(
            &vm.eval_std_net_call("local_addr", std::slice::from_ref(&cid))
                .expect("ok")
        )
        .is_empty()
    );
    assert_eq!(
        vm.eval_std_net_call("tcp_write", &[cid.clone(), txt("ping")]),
        Some(Value::Int(4))
    );
    assert_eq!(
        vm.eval_std_net_call("tcp_read", &[sid.clone(), Value::Int(16)]),
        Some(txt("ping"))
    );
    for h in [sid, cid, lid] {
        assert_eq!(vm.eval_std_net_call("tcp_close", &[h]), Some(Value::Void));
    }

    let u1 = vm
        .eval_std_net_call("udp_bind", &[txt("127.0.0.1:0")])
        .expect("ok");
    let u2 = vm
        .eval_std_net_call("udp_bind", &[txt("127.0.0.1:0")])
        .expect("ok");
    let u2_addr = as_text(
        &vm.eval_std_net_call("local_addr", std::slice::from_ref(&u2))
            .expect("ok"),
    )
    .to_owned();
    assert_eq!(
        vm.eval_std_net_call("udp_send_to", &[u1.clone(), txt(&u2_addr), txt("hello")]),
        Some(Value::Int(5))
    );
    let urec = vm
        .eval_std_net_call("udp_recv_from", &[u2.clone(), Value::Int(64)])
        .expect("ok");
    assert_eq!(as_text(rec_field(&urec, "data")), "hello");
    assert!(!as_text(rec_field(&urec, "addr")).is_empty());
    for h in [u1, u2] {
        assert_eq!(vm.eval_std_net_call("udp_close", &[h]), Some(Value::Void));
    }
}

#[test]
fn net_unix_socket_roundtrip() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("ok")
        .as_nanos();
    let sock_path =
        std::env::temp_dir().join(format!("prpl_ut_{}_{nanos}.sock", std::process::id()));
    let sp = sock_path.to_string_lossy().into_owned();
    let ul = vm
        .eval_std_net_call("unix_listen", &[txt(&sp)])
        .expect("ok");
    let uc = vm
        .eval_std_net_call("unix_connect", &[txt(&sp)])
        .expect("ok");
    let us = vm
        .eval_std_net_call("unix_accept", std::slice::from_ref(&ul))
        .expect("ok");
    assert_eq!(
        vm.eval_std_net_call("tcp_write", &[uc.clone(), txt("unix")]),
        Some(Value::Int(4))
    );
    assert_eq!(
        vm.eval_std_net_call("tcp_read", &[us.clone(), Value::Int(16)]),
        Some(txt("unix"))
    );
    for h in [us, uc, ul] {
        vm.eval_std_net_call("tcp_close", &[h]);
    }
    let _ = std::fs::remove_file(&sock_path);
}

#[test]
fn net_dns_and_error_paths() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);

    for (q, want) in [
        ("127.0.0.1", "127.0.0.1"),
        ("::1", "::1"),
        ("[::1]:0", "::1"),
    ] {
        assert_eq!(
            vm.eval_std_net_call("dns_lookup", &[txt(q)]),
            Some(Value::List(vec![txt(want)]))
        );
    }
    let bad_calls: Vec<(&str, Vec<Value>)> = vec![
        ("tcp_accept", vec![Value::Int(999)]),
        ("tcp_connect", vec![txt("invalid_addr_no_port")]),
        ("tcp_read", vec![Value::Int(999), Value::Int(16)]),
        ("tcp_write", vec![Value::Int(999), txt("a")]),
        ("tcp_set_nodelay", vec![Value::Int(999), Value::Bool(true)]),
        ("unix_accept", vec![Value::Int(999)]),
        ("unix_connect", vec![txt("/nonexistent_sock_prpl")]),
        (
            "udp_send_to",
            vec![Value::Int(999), txt("127.0.0.1:9"), txt("x")],
        ),
        ("udp_recv_from", vec![Value::Int(999), Value::Int(16)]),
        ("local_addr", vec![Value::Int(999)]),
        ("tls_connect", vec![txt("127.0.0.1:1")]),
    ];
    for (func, args) in bad_calls {
        assert!(is_err(&vm.eval_std_net_call(func, &args).expect("ok")));
    }
    assert_eq!(vm.eval_std_net_call("unknown", &[]), None);
}

#[test]
fn http_url_query_cookie_and_cors_helpers() {
    let u = eval_http_url_ws(
        "url_parse",
        &[txt("https://user:pass@example.com:8443/a/b?x=1#top")],
    )
    .expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&u, "scheme")),
            as_text(rec_field(&u, "username")),
            as_text(rec_field(&u, "password")),
            as_text(rec_field(&u, "host")),
            rec_field(&u, "port"),
        ),
        ("https", "user", "pass", "example.com", &Value::Int(8443))
    );
    assert_eq!(
        (
            as_text(rec_field(&u, "path")),
            as_text(rec_field(&u, "query")),
            as_text(rec_field(&u, "fragment"))
        ),
        ("/a/b", "x=1", "top")
    );
    assert_eq!(
        eval_http_url_ws("url_format", &[u]),
        Some(txt("https://user:pass@example.com:8443/a/b?x=1#top"))
    );
    assert_eq!(
        eval_http_url_ws("url_format", &[Value::Null]),
        Some(txt(""))
    );
    assert!(is_err(
        &eval_http_url_ws("url_parse", &[txt("://bad")]).expect("ok")
    ));
    assert_eq!(
        eval_http_url_ws(
            "url_resolve",
            &[txt("https://example.com/a/b"), txt("../c")]
        ),
        Some(txt("https://example.com/c"))
    );

    let qp = eval_http_url_ws("query_parse", &[txt("a=1&b=two")]).expect("ok");
    assert_eq!(
        (as_text(rec_field(&qp, "a")), as_text(rec_field(&qp, "b"))),
        ("1", "two")
    );
    let qs = eval_http_url_ws("query_stringify", &[qp]).expect("ok");
    assert!(as_text(&qs).contains("a=1") && as_text(&qs).contains("b=two"));

    let ck = eval_http_url_ws("parse_cookies", &[txt("sid=abc; theme=dark")]).expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&ck, "sid")),
            as_text(rec_field(&ck, "theme"))
        ),
        ("abc", "dark")
    );
}

#[test]
fn http_set_cookie_and_cors_helpers() {
    let mut copts = IndexMap::new();
    copts.insert("path".to_owned(), txt("/"));
    copts.insert("domain".to_owned(), txt("example.com"));
    copts.insert("max_age".to_owned(), Value::Int(3600));
    copts.insert("same_site".to_owned(), txt("Strict"));
    copts.insert("http_only".to_owned(), Value::Bool(true));
    copts.insert("secure".to_owned(), Value::Bool(true));
    let sc = as_text(
        &eval_http_url_ws(
            "set_cookie",
            &[txt("sid"), txt("123"), Value::Record(copts)],
        )
        .expect("ok"),
    )
    .to_owned();
    for part in [
        "sid=123",
        "Path=/",
        "Domain=example.com",
        "Max-Age=3600",
        "SameSite=Strict",
        "HttpOnly",
        "Secure",
    ] {
        assert!(sc.contains(part));
    }

    let cors_def = eval_http_url_ws("cors_headers", &[]).expect("ok");
    assert_eq!(
        as_text(rec_field(&cors_def, "Access-Control-Allow-Origin")),
        "*"
    );
    let mut cors_in = IndexMap::new();
    cors_in.insert("origin".to_owned(), txt("https://a.test"));
    cors_in.insert("methods".to_owned(), txt("GET"));
    cors_in.insert("headers".to_owned(), txt("X-Custom"));
    cors_in.insert("credentials".to_owned(), Value::Bool(true));
    let cors_c = eval_http_url_ws("cors_headers", &[Value::Record(cors_in)]).expect("ok");
    assert_eq!(
        (
            as_text(rec_field(&cors_c, "Access-Control-Allow-Origin")),
            as_text(rec_field(&cors_c, "Access-Control-Allow-Methods")),
            as_text(rec_field(&cors_c, "Access-Control-Allow-Headers")),
            as_text(rec_field(&cors_c, "Access-Control-Allow-Credentials")),
        ),
        ("https://a.test", "GET", "X-Custom", "true")
    );
}

#[test]
fn http_ws_codec_helpers() {
    assert_eq!(
        eval_http_url_ws("ws_accept_key", &[txt("dGhlIHNhbXBsZSBub25jZQ==")]),
        Some(txt("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="))
    );
    let enc = eval_http_url_ws(
        "ws_frame_encode",
        &[Value::Int(1), txt("hello"), Value::Bool(true)],
    )
    .expect("ok");
    let dec = eval_http_url_ws("ws_frame_decode", &[enc]).expect("ok");
    assert_eq!(
        (
            rec_field(&dec, "fin"),
            rec_field(&dec, "opcode"),
            rec_field(&dec, "masked"),
            as_text(rec_field(&dec, "payload")),
        ),
        (
            &Value::Bool(true),
            &Value::Int(1),
            &Value::Bool(true),
            "hello"
        )
    );
    assert!(matches!(rec_field(&dec, "consumed"), Value::Int(n) if *n > 0));
    for bad in [
        txt("bad"),
        Value::List(vec![txt("x")]),
        Value::List(vec![Value::Int(300)]),
        Value::List(vec![Value::Int(0x81)]),
    ] {
        assert!(is_err(
            &eval_http_url_ws("ws_frame_decode", &[bad]).expect("ok")
        ));
    }
    assert_eq!(eval_http_url_ws("unknown", &[]), None);
}

#[test]
fn http_ext_multipart_file_and_serve_tls_errors() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);

    let body = "--B\r\nContent-Disposition: form-data; name=\"f1\"\r\n\r\nval1\r\n--B\r\nContent-Disposition: form-data; name=\"up\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n--B--\r\n";
    let Value::List(xs) = vm
        .eval_http_ext("parse_multipart", &[txt(body), txt("B")], 1)
        .expect("ok")
        .expect("ok")
    else {
        panic!("expected list");
    };
    assert_eq!(xs.len(), 2);
    assert_eq!(
        (
            as_text(rec_field(&xs[0], "name")),
            rec_field(&xs[0], "filename"),
            as_text(rec_field(&xs[0], "body"))
        ),
        ("f1", &Value::Null, "val1")
    );
    assert_eq!(
        (
            as_text(rec_field(&xs[1], "filename")),
            as_text(rec_field(&xs[1], "content_type"))
        ),
        ("a.txt", "text/plain")
    );
    assert!(is_err(
        &vm.eval_http_ext("parse_multipart", &[txt(""), txt("")], 1)
            .expect("ok")
            .expect("ok")
    ));

    let tmp = std::env::temp_dir().join(format!("prpl_http_file_{}.json", std::process::id()));
    std::fs::write(&tmp, r#"{"ok":true}"#).expect("ok");
    let tp = tmp.to_string_lossy().into_owned();
    let f1 = vm
        .eval_http_ext("file", &[txt(&tp)], 1)
        .expect("ok")
        .expect("ok");
    assert_eq!(
        (
            rec_field(&f1, "status"),
            as_text(rec_field(&f1, "content_type")),
            rec_field(&f1, "size")
        ),
        (&Value::Int(200), "application/json", &Value::Int(11))
    );
    let f2 = vm
        .eval_http_ext("file", &[txt(&tp), txt("text/custom")], 1)
        .expect("ok")
        .expect("ok");
    assert_eq!(as_text(rec_field(&f2, "content_type")), "text/custom");
    assert!(is_err(
        &vm.eval_http_ext("file", &[txt("/nonexistent_prpl_file")], 1)
            .expect("ok")
            .expect("ok")
    ));
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn http_ext_serve_tls_and_forbid_io_errors() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    for args in [
        vec![txt("127.0.0.1:0")],
        vec![txt("127.0.0.1:0"), Value::Record(IndexMap::new())],
        vec![
            txt("127.0.0.1:0"),
            Value::Record(IndexMap::new()),
            Value::Null,
        ],
    ] {
        assert!(is_err(
            &vm.eval_http_ext("serve_tls", &args, 1)
                .expect("ok")
                .expect("ok")
        ));
    }
    assert_eq!(vm.eval_http_ext("unknown", &[], 1).expect("ok"), None);

    let unit_cfg = VmConfig {
        forbid_io: true,
        ..VmConfig::default()
    };
    let mut unit_vm = Vm::new(&unit_cfg);
    assert!(is_err(
        &unit_vm
            .eval_http_ext("file", &[txt("a.txt")], 1)
            .expect("ok")
            .expect("ok")
    ));
    assert!(unit_vm.eval_http_ext("serve_tls", &[], 1).is_err());
}

#[test]
fn http_ext_live_websocket_loopback() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let listener = TcpListener::bind("127.0.0.1:0").expect("ok");
    let laddr = listener.local_addr().expect("ok").to_string();
    let med = "x".repeat(200);
    let med_clone = med.clone();
    let srv = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().expect("ok");
        let mut req_buf = [0u8; 256];
        let n = s.read(&mut req_buf).expect("ok");
        assert!(String::from_utf8_lossy(&req_buf[..n]).contains("101 Switching Protocols"));
        s.write_all(&prpl_stdlib::http_utils::ws_frame_encode(1, b"hi", true))
            .expect("ok");
        s.write_all(&prpl_stdlib::http_utils::ws_frame_encode(
            1,
            med_clone.as_bytes(),
            false,
        ))
        .expect("ok");
        let mut drain = [0u8; 64];
        let _ = s.read(&mut drain);
    });
    let conn = vm
        .eval_std_net_call("tcp_connect", &[txt(&laddr), Value::Int(2000)])
        .expect("ok");
    assert_eq!(
        vm.eval_http_ext(
            "ws_upgrade",
            &[conn.clone(), txt("dGhlIHNhbXBsZSBub25jZQ==")],
            1
        )
        .expect("ok"),
        Some(conn.clone())
    );
    let r1 = vm
        .eval_http_ext("ws_recv", std::slice::from_ref(&conn), 1)
        .expect("ok")
        .expect("ok");
    assert_eq!(
        (as_text(rec_field(&r1, "payload")), rec_field(&r1, "masked")),
        ("hi", &Value::Bool(true))
    );
    let r2 = vm
        .eval_http_ext("ws_recv", std::slice::from_ref(&conn), 1)
        .expect("ok")
        .expect("ok");
    assert_eq!(as_text(rec_field(&r2, "payload")), med);
    assert!(matches!(
        vm.eval_http_ext("ws_send", &[conn.clone(), txt("bye"), Value::Int(1)], 1).expect("ok"),
        Some(Value::Int(n)) if n > 0
    ));
    assert_eq!(
        vm.eval_http_ext("ws_close", &[conn, Value::Int(1000), txt("ok")], 1)
            .expect("ok"),
        Some(Value::Void)
    );
    srv.join().expect("ok");
}

#[test]
fn http_client_parse_url_and_std_path_dispatch() {
    assert_eq!(
        parse_http_url("https://[::1]:8443/a/b"),
        Some(("::1".to_owned(), 8443, "/a/b".to_owned()))
    );
    assert_eq!(
        parse_http_url("http://[::1]"),
        Some(("::1".to_owned(), 80, "/".to_owned()))
    );
    for bad in [
        "http://[::1",
        "http://[::1]junk",
        "http://[::1]:bad",
        "http://host:bad",
        "http://",
    ] {
        assert_eq!(parse_http_url(bad), None);
    }

    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let cases: Vec<(&str, Vec<Value>, Value)> = vec![
        ("join", vec![txt("/a"), txt("b")], txt("/a/b")),
        ("dirname", vec![txt("/a/b")], txt("/a")),
        ("basename", vec![txt("/a/b.txt")], txt("b.txt")),
        ("ext", vec![txt("/a/b.txt")], txt("txt")),
        ("stem", vec![txt("/a/b.txt")], txt("b")),
        ("normalize", vec![txt("/a/../b")], txt("/b")),
        ("is_abs", vec![txt("/a")], Value::Bool(true)),
        ("relative", vec![txt("/a/b"), txt("/a/c")], txt("../c")),
        (
            "split",
            vec![txt("/a/b")],
            Value::List(vec![txt("/"), txt("a"), txt("b")]),
        ),
        ("with_ext", vec![txt("a.txt"), txt("md")], txt("a.md")),
        ("sep", vec![], txt("/")),
    ];
    for (func, args, want) in cases {
        assert_eq!(
            vm.eval_std_call("path", func, &args, 1).expect("ok"),
            Some(want)
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_stream_fixture_server() -> (u16, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let handle = std::thread::spawn(move || {
        for _ in 0..6 {
            let Ok((mut s, _)) = listener.accept() else {
                break;
            };
            let mut req = [0u8; 1024];
            let n = s.read(&mut req).unwrap_or(0);
            let head = String::from_utf8_lossy(&req[..n]);
            let first = head.lines().next().unwrap_or("");
            if first.starts_with("GET /slow ") {
                let _ = s.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/event-stream\r\n\r\n");
                let _ = s.write_all(b"data: 0\n");
                let _ = s.flush();
                std::thread::sleep(std::time::Duration::from_millis(160));
                let _ = s.write_all(b"data: 1\n");
                let _ = s.flush();
            } else if first.starts_with("GET /chunked ") {
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
                      5\r\nhel\r\n\r\n6\r\nlo\nend\r\n0\r\n\r\n",
                );
            } else if first.starts_with("GET /fixed ") {
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\na\r\nb\ncdefg",
                );
            } else if first.starts_with("HEAD /fixed ") {
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\n",
                );
            } else if first.starts_with("GET /redir ") {
                let _ = s.write_all(
                    b"HTTP/1.1 302 Found\r\nLocation: /fixed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
            let _ = s.flush();
        }
    });
    (port, handle)
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn http_fetch_stream_live_incremental_chunked_fixed_and_redirects() {
    use std::time::Instant;
    let (port, handle) = spawn_stream_fixture_server();
    let cfg = VmConfig::default();
    let mut pool = super::http_pool::Pool::new(&cfg);

    // 1. Live incremental arrival (close-delimited): line 0 arrives before line 1 is sent.
    let val = super::http_client_vm::send_fetch_stream(
        &mut pool,
        &format!("http://127.0.0.1:{port}/slow"),
        None,
    );
    let Value::Stream(op) = val else {
        panic!("expected Stream, got {val:?}");
    };
    let crate::value::StreamOp::HttpLines { reader } = *op else {
        panic!("expected HttpLines");
    };
    let t0 = Instant::now();
    let first = reader.lock().expect("lock").next_line();
    let t_first = t0.elapsed();
    let second = reader.lock().expect("lock").next_line();
    let t_second = t0.elapsed();
    let third = reader.lock().expect("lock").next_line();
    assert_eq!(first.as_deref(), Some("data: 0"));
    assert_eq!(second.as_deref(), Some("data: 1"));
    assert_eq!(third, None);
    assert!(
        t_second.saturating_sub(t_first).as_millis() >= 100,
        "lines must arrive live (t_first={t_first:?}, t_second={t_second:?})"
    );

    // 2. Chunked transfer-encoding (including mid-line chunk split + trailing partial line).
    let mut vm = Vm::new(&cfg);
    let chunked = super::http_client_vm::send_fetch_stream(
        &mut pool,
        &format!("http://127.0.0.1:{port}/chunked"),
        None,
    );
    let Value::Stream(op) = chunked else {
        panic!("expected chunked stream");
    };
    assert_eq!(
        vm.materialize_stream(*op).expect("materialize"),
        vec![txt("hel"), txt("lo"), txt("end")]
    );

    // 3. Redirect follow -> Content-Length body.
    let redir = super::http_client_vm::send_fetch_stream(
        &mut pool,
        &format!("http://127.0.0.1:{port}/redir"),
        None,
    );
    let Value::Stream(op) = redir else {
        panic!("expected redir stream");
    };
    assert_eq!(
        vm.materialize_stream(*op).expect("materialize"),
        vec![txt("a"), txt("b"), txt("cdefg")]
    );

    // 4. HEAD returns empty stream.
    let mut head_init = IndexMap::new();
    head_init.insert("method".to_owned(), txt("HEAD"));
    let head = super::http_client_vm::send_fetch_stream(
        &mut pool,
        &format!("http://127.0.0.1:{port}/fixed"),
        Some(&head_init),
    );
    let Value::Stream(op) = head else {
        panic!("expected head stream");
    };
    assert_eq!(vm.materialize_stream(*op).expect("materialize"), vec![]);

    // 5. redirect: "error" rejects redirect.
    let mut err_init = IndexMap::new();
    err_init.insert("redirect".to_owned(), txt("error"));
    let rejected = super::http_client_vm::send_fetch_stream(
        &mut pool,
        &format!("http://127.0.0.1:{port}/redir"),
        Some(&err_init),
    );
    assert!(matches!(rejected, Value::Err { ref kind, .. } if kind == "HttpError"));
    handle.join().expect("server");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn tcp_accept_timeout_and_accurate_error_diagnostics() {
    let cfg = VmConfig::default();
    let mut vm = Vm::new(&cfg);
    let lid = vm
        .eval_std_net_call("tcp_listen", &[txt("127.0.0.1:0")])
        .expect("listen");
    let bad = vm
        .eval_std_net_call("tcp_accept", &[Value::Int(999)])
        .expect("bad handle");
    assert!(
        matches!(bad, Value::Err { ref kind, ref message, .. }
            if kind == "NetError" && !message.contains("HTTP GET")),
        "unexpected bad handle error: {bad:?}"
    );
    let timed = vm
        .eval_std_net_call("tcp_accept", &[lid.clone(), Value::Int(40)])
        .expect("timeout");
    assert!(
        matches!(timed, Value::Err { ref kind, ref message, .. }
            if kind == "NetError" && message.contains("timed out") && !message.contains("HTTP GET")),
        "unexpected timeout error: {timed:?}"
    );
    let addr = as_text(
        &vm.eval_std_net_call("local_addr", std::slice::from_ref(&lid))
            .expect("addr"),
    )
    .to_owned();
    let connector = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::net::TcpStream::connect(addr).expect("connect")
    });
    let accepted = vm
        .eval_std_net_call("tcp_accept", &[lid.clone(), Value::Int(500)])
        .expect("accept with timeout");
    assert!(matches!(accepted, Value::Int(h) if h > 0));
    let _client = connector.join().expect("join");
    let _ = vm.eval_std_net_call("tcp_close", &[accepted]);

    let addr2 = as_text(
        &vm.eval_std_net_call("local_addr", std::slice::from_ref(&lid))
            .expect("addr2"),
    )
    .to_owned();
    let connector2 = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::net::TcpStream::connect(addr2).expect("connect2")
    });
    let accepted2 = vm
        .eval_std_net_call("tcp_accept", std::slice::from_ref(&lid))
        .expect("blocking accept");
    assert!(matches!(accepted2, Value::Int(h) if h > 0));
    let _client2 = connector2.join().expect("join2");
    let _ = vm.eval_std_net_call("tcp_close", &[accepted2]);
    let _ = vm.eval_std_net_call("tcp_close", &[lid]);
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_edge_http_server() -> (u16, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let handle = std::thread::spawn(move || {
        for _ in 0..12 {
            let Ok((mut s, _)) = listener.accept() else {
                break;
            };
            let mut req = [0u8; 2048];
            let n = s.read(&mut req).unwrap_or(0);
            let raw = String::from_utf8_lossy(&req[..n]);
            let first = raw.lines().next().unwrap_or("");
            let body = raw.split("\r\n\r\n").nth(1).unwrap_or("");
            let has_cl = raw.to_ascii_lowercase().contains("content-length:");
            if first.starts_with("GET /split ") {
                let _ = s.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nLocation: /echo\r\nConnection: close\r\n\r\nab",
                );
                let _ = s.flush();
                std::thread::sleep(std::time::Duration::from_millis(20));
                let _ = s.write_all(b"c\ndEXTRA");
                let _ = s.flush();
                continue;
            }
            let resp = if first.starts_with("POST /echo ") {
                let hdr = raw
                    .lines()
                    .find(|l| l.to_ascii_lowercase().starts_with("x-k:"))
                    .unwrap_or("");
                let payload = format!("POST|{has_cl}|{hdr}|{body}\r");
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                )
            } else if first.starts_with("GET /echo ") {
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nGET\nEXTRA"
                    .to_owned()
            } else if first.starts_with("GET /204 ") {
                "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".to_owned()
            } else if first.starts_with("POST /r302 ") {
                "HTTP/1.1 302 Found\r\nLocation: /echo\r\nContent-Length: 3\r\nConnection: close\r\n\r\nman".to_owned()
            } else if first.starts_with("POST /r307 ") {
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: /echo\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
            } else if first.starts_with("GET /emptyloc ") {
                "HTTP/1.1 302 Found\r\nLocation: \r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_owned()
            } else {
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nhead".to_owned()
            };
            let _ = s.write_all(resp.as_bytes()).and_then(|()| s.flush());
        }
    });
    (port, handle)
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_stream_lines(
    pool: &mut super::http_pool::Pool,
    vm: &mut Vm<'_>,
    url: &str,
    init: Option<&IndexMap<String, Value>>,
) -> Vec<Value> {
    let Value::Stream(op) = super::http_client_vm::send_fetch_stream(pool, url, init) else {
        panic!("expected stream for {url}");
    };
    vm.materialize_stream(*op).expect("materialize")
}

#[cfg(not(target_arch = "wasm32"))]
fn assert_stream_redirect_edges(
    pool: &mut super::http_pool::Pool,
    vm: &mut Vm<'_>,
    base: &str,
    post_init: IndexMap<String, Value>,
) {
    assert_eq!(
        fetch_stream_lines(pool, vm, &format!("{base}/r302"), Some(&post_init)),
        vec![txt("GET")]
    );
    assert_eq!(
        fetch_stream_lines(pool, vm, &format!("{base}/r307"), Some(&post_init)),
        vec![txt("POST|true|X-K: v1|hi")]
    );
    let mut man = post_init.clone();
    man.insert("redirect".to_owned(), txt("manual"));
    assert_eq!(
        fetch_stream_lines(pool, vm, &format!("{base}/r302"), Some(&man)),
        vec![txt("man")]
    );
    let mut zero = post_init;
    zero.insert("max_redirects".to_owned(), Value::Int(0));
    for (url, init) in [
        (format!("{base}/r302"), Some(&zero)),
        ("not-a-url".to_owned(), None),
        ("http://127.0.0.1:1/".to_owned(), None),
    ] {
        let err = super::http_client_vm::send_fetch_stream(pool, &url, init);
        assert!(matches!(err, Value::Err { ref kind, .. } if kind == "HttpError"));
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn http_fetch_stream_edge_cases_and_wire_killers() {
    let (port, handle) = spawn_edge_http_server();
    let cfg = VmConfig::default();
    let mut pool = super::http_pool::Pool::new(&cfg);
    let mut vm = Vm::new(&cfg);
    let base = format!("http://127.0.0.1:{port}");

    let mut hdrs = IndexMap::new();
    hdrs.insert("X-K".to_owned(), txt("v1"));
    let mut post_init = IndexMap::new();
    post_init.insert("method".to_owned(), txt("POST"));
    post_init.insert("headers".to_owned(), Value::Record(hdrs));
    post_init.insert("body".to_owned(), txt("hi"));
    assert_eq!(
        fetch_stream_lines(
            &mut pool,
            &mut vm,
            &format!("{base}/echo"),
            Some(&post_init)
        ),
        vec![txt("POST|true|X-K: v1|hi")]
    );
    let mut empty_post = post_init.clone();
    empty_post.insert("body".to_owned(), txt(""));
    assert_eq!(
        fetch_stream_lines(
            &mut pool,
            &mut vm,
            &format!("{base}/echo"),
            Some(&empty_post)
        ),
        vec![txt("POST|false|X-K: v1|")]
    );
    assert_eq!(
        fetch_stream_lines(&mut pool, &mut vm, &format!("{base}/split"), None),
        vec![txt("abc"), txt("d")]
    );
    assert_eq!(
        fetch_stream_lines(&mut pool, &mut vm, &format!("{base}/emptyloc"), None),
        vec![txt("ok")]
    );
    assert_eq!(
        fetch_stream_lines(&mut pool, &mut vm, &format!("{base}/204"), None),
        vec![]
    );
    let mut head_init = IndexMap::new();
    head_init.insert("method".to_owned(), txt("HEAD"));
    assert_eq!(
        fetch_stream_lines(
            &mut pool,
            &mut vm,
            &format!("{base}/head"),
            Some(&head_init)
        ),
        vec![]
    );
    assert_stream_redirect_edges(&mut pool, &mut vm, &base, post_init);
    handle.join().expect("server");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn vm_http_serve_generator_stream_sse_and_pipeline_stages() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    drop(listener);
    let server_src = [
        "use `std/http`",
        "fn gen_chunks(): yield text { yield ``",
        "    yield `c0\\n`",
        "    yield `c1\\n` }",
        "fn gen_sse(): yield text { yield `e0`",
        "    yield `e1` }",
        "fn handler(req: record): record {",
        "    if req.path == `/chunks` { return http.stream(gen_chunks(), `text/plain`) }",
        "    if req.path == `/bin` { return http.stream(gen_chunks(), ``) }",
        "    if req.path == `/sse` { return http.sse(gen_sse()) }",
        "    return http.text(200, `ok`)",
        "}",
        "fn main() {",
        &format!("    let n = http.serve(`127.0.0.1:{port}`, handler, 5) or exit `no`"),
        "    print(n)",
        "}",
    ]
    .join("\n");
    let parsed = prpl_syntax::parse(&server_src, "vm_stream_srv.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let prog = parsed.program;
    let srv = std::thread::spawn(move || crate::run_program(&prog, &VmConfig::default()));
    std::thread::sleep(std::time::Duration::from_millis(80));

    {
        use std::io::{Read, Write};
        for (path, want_ct) in [
            ("/bin", "Content-Type: application/octet-stream"),
            ("/chunks", "Content-Type: text/plain"),
        ] {
            let mut raw = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
            let req =
                format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
            let _ = raw.write_all(req.as_bytes());
            let mut resp = String::new();
            let _ = raw.read_to_string(&mut resp);
            assert!(
                resp.contains(want_ct) && resp.contains("3\r\nc0\n\r\n3\r\nc1\n\r\n0\r\n\r\n"),
                "raw={resp}"
            );
        }
    }

    let client_src = [
        "use `std/http`",
        "fn first_chunk(url: text): text {",
        "    let s = http.fetch_stream(url) or exit `c`",
        "    for l in filter(s, x => x == `c0`) { return `ret:{l}` }",
        "    return `none`",
        "}",
        "fn main() {",
        &format!("    print(first_chunk(`http://127.0.0.1:{port}/chunks`))"),
        &format!("    let e = http.fetch_stream(`http://127.0.0.1:{port}/sse`) or exit `e`"),
        "    for l in e { if l != `` { print(l) } }",
        &format!("    let p = http.get(`http://127.0.0.1:{port}/plain`) or exit `p`"),
        "    print(p.body)",
        "}",
    ]
    .join("\n");
    let cp = prpl_syntax::parse(&client_src, "vm_stream_cli.prpl");
    assert!(cp.diags.is_empty(), "{:?}", cp.diags);
    let cli_out = crate::run_program(&cp.program, &VmConfig::default());
    assert_eq!(cli_out.stdout, "ret:c0\ndata: e0\ndata: e1\nok\n");
    let srv_out = srv.join().expect("srv");
    assert_eq!(srv_out.stdout, "5\n");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn owasp_f05_f18_std_calls_status_and_response_header_validation() {
    let mut hdrs = IndexMap::new();
    hdrs.insert("X-Ok".into(), txt("a\tb"));
    hdrs.insert("Bad Name".into(), txt("1"));
    hdrs.insert("X-Ctl".into(), txt("v\x01"));
    hdrs.insert("X-Crlf".into(), txt("v\r\nEvil: 1"));
    let mut rec = IndexMap::new();
    rec.insert("status".into(), Value::Int(599));
    rec.insert("content_type".into(), txt("text/plain"));
    rec.insert("body".into(), txt("ok"));
    rec.insert("headers".into(), Value::Record(hdrs));
    let (st, ct, body, h_wire) = super::std_calls::extract_http_response(Value::Record(rec));
    assert_eq!(
        (st, ct.as_str(), body.as_slice()),
        (599, "text/plain", b"ok".as_slice())
    );
    assert_eq!(h_wire, "X-Ok: a\tb\r\n");

    for (bad_st, bad_ct) in [
        (99, "text/plain"),
        (600, "text/plain"),
        (200, "text/plain\x7f"),
    ] {
        let mut r = IndexMap::new();
        r.insert("status".into(), Value::Int(bad_st));
        r.insert("content_type".into(), txt(bad_ct));
        r.insert("body".into(), txt("x"));
        let (s, _, b, _) = super::std_calls::extract_http_response(Value::Record(r));
        assert_eq!((s, b.is_empty()), (500, true));
    }
}
