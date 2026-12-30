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
