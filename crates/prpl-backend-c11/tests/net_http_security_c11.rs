//! C11 OWASP Top 10 / RFC 9110 / RFC 9112 / Socket Security regression tests (F-01..F-18).

use prpl_backend_c11::{BuildOptions, compile_c11_to_binary, compile_c11_with_options, emit_c11};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_test_support::ChildGuard;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind ephemeral")
        .local_addr()
        .expect("local_addr")
        .port()
}

fn compile_prpl(source: &str, name: &str, dir: &Path, sanitize: bool) -> PathBuf {
    let parsed = parse(source, name);
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    let c_code = emit_c11(&pir, None).expect("emit_c11");
    let bin = dir.join(name);
    if sanitize {
        let opts = BuildOptions {
            sanitize: true,
            opt_level: 1,
            ..BuildOptions::default()
        };
        compile_c11_with_options(&c_code, &bin, &opts).expect("compile ASan");
    } else {
        compile_c11_to_binary(&c_code, &bin).expect("compile");
    }
    bin
}

fn wait_for_port(port: u16) {
    for _ in 0..80 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("server did not listen on 127.0.0.1:{port}");
}

fn raw_exchange(port: u16, req: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok();
    stream.write_all(req.as_bytes()).expect("write");
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    buf
}

fn build_many_headers_req(count: usize) -> String {
    use std::fmt::Write as _;
    let mut req = String::from("GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n");
    for i in 0..count {
        let _ = write!(req, "X-H-{i}: v\r\n");
    }
    req.push_str("\r\n");
    req
}

fn assert_bad_request_framing(port: u16) {
    for (label, raw) in [
        (
            "dup auth",
            "GET / HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer a\r\nAuthorization: Bearer b\r\nConnection: close\r\n\r\n",
        ),
        (
            "dup host",
            "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\nConnection: close\r\n\r\n",
        ),
        (
            "dup cl",
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1\r\nContent-Length: 2\r\nConnection: close\r\n\r\na",
        ),
        (
            "dup cookie",
            "GET / HTTP/1.1\r\nHost: a\r\nCookie: a=1\r\nCookie: b=2\r\nConnection: close\r\n\r\n",
        ),
        (
            "bad tchar",
            "GET / HTTP/1.1\r\nHost: a\r\nX(bad): 1\r\nConnection: close\r\n\r\n",
        ),
    ] {
        let resp = raw_exchange(port, raw);
        assert!(resp.starts_with("HTTP/1.1 400"), "{label}: {resp}");
    }
    let too_many = raw_exchange(port, &build_many_headers_req(105));
    assert!(too_many.starts_with("HTTP/1.1 400"), "too many: {too_many}");
}

#[test]
fn f01_f05_f12_f18_server_framing_and_response_splitting() {
    let port = free_port();
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/net_http_security_server.prpl"
    ))
    .replace("__PORT__", &port.to_string());
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = compile_prpl(&source, "sec_server", dir.path(), false);
    let server = ChildGuard::spawn_null(&mut Command::new(&bin)).expect("spawn server");
    wait_for_port(port);

    assert_bad_request_framing(port);

    // F-05 & F-18: response header splitting, content_type splitting, invalid status, SSE injection, 4KB head
    let split_hdr = raw_exchange(
        port,
        "GET /split-hdr HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    );
    assert!(
        split_hdr.starts_with("HTTP/1.1 500") && !split_hdr.contains("X-Injected:"),
        "split hdr: {split_hdr}"
    );

    let split_ct = raw_exchange(
        port,
        "GET /split-ct HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    );
    assert!(
        split_ct.starts_with("HTTP/1.1 500") && !split_ct.contains("X-Injected:"),
        "split ct: {split_ct}"
    );

    let bad_st = raw_exchange(
        port,
        "GET /bad-status HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    );
    assert!(bad_st.starts_with("HTTP/1.1 500"), "bad status: {bad_st}");

    let sse = raw_exchange(
        port,
        "GET /sse-inject HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    );
    assert!(
        sse.starts_with("HTTP/1.1 200")
            && !sse.contains("event: forged")
            && sse.contains("data: line1\ndata: line2\ndata: line3\n\n"),
        "sse: {sse}"
    );

    let big = raw_exchange(
        port,
        "GET /big-hdr HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n",
    );
    assert!(
        big.starts_with("HTTP/1.1 200") && big.contains("X-Large: aaaa"),
        "big hdr: {big}"
    );

    // Positive control
    let ok = raw_exchange(
        port,
        "GET / HTTP/1.1\r\nHost: a\r\nAuthorization: Bearer ok\r\nCookie: c=1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        ok.starts_with("HTTP/1.1 200") && ok.ends_with("ok"),
        "ok: {ok}"
    );

    drop(server);
}

fn spawn_redirect_mock(listener: TcpListener, target_port: u16) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        for stream in listener.incoming().flatten().take(5) {
            handle_mock_a(stream, target_port);
        }
    })
}

fn handle_mock_a(mut stream: TcpStream, target_port: u16) {
    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf).unwrap_or(0);
    let req = String::from_utf8_lossy(&buf[..n]);
    let resp = if req.starts_with("GET /cross ") {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{target_port}/dest\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    } else if req.starts_with("GET /same ") {
        "HTTP/1.1 302 Found\r\nLocation: /same-dest\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_string()
    } else if req.starts_with("GET /same-dest ") {
        let has_auth = req
            .to_ascii_lowercase()
            .contains("authorization: bearer samesecret");
        let body = if has_auth { "auth_kept" } else { "auth_lost" };
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    } else if req.starts_with("GET /bad-scheme ") {
        "HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_string()
    } else {
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: notchunked\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello"
            .to_string()
    };
    let _ = stream.write_all(resp.as_bytes());
}

fn spawn_target_mock(listener: TcpListener) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            let leaked = req.contains("authorization:")
                || req.contains("cookie:")
                || req.contains("api-key:");
            let kept_safe = req.contains("x-safe: keepme");
            let body = if !leaked && kept_safe {
                "stripped_ok"
            } else {
                "leaked_creds"
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    })
}

#[test]
fn f04_f06_f17_client_crlf_redirect_stripping_and_tokens() {
    let la = TcpListener::bind("127.0.0.1:0").expect("bind A");
    let pa = la.local_addr().expect("addr A").port();
    let lb = TcpListener::bind("127.0.0.1:0").expect("bind B");
    let pb = lb.local_addr().expect("addr B").port();

    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/net_http_security_client.prpl"
    ))
    .replace("__URL_A__", &format!("http://127.0.0.1:{pa}/cross"))
    .replace("__URL_SAME__", &format!("http://127.0.0.1:{pa}/same"))
    .replace(
        "__URL_BAD_SCHEME__",
        &format!("http://127.0.0.1:{pa}/bad-scheme"),
    )
    .replace(
        "__URL_NOTCHUNKED__",
        &format!("http://127.0.0.1:{pa}/notchunked"),
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = compile_prpl(&source, "sec_client", dir.path(), false);

    let ta = spawn_redirect_mock(la, pb);
    let tb = spawn_target_mock(lb);

    let out = Command::new(&bin).output().expect("run client");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let expected = concat!(
        "crlf_hdr true\n",
        "bad_method true\n",
        "cross_ok 200 stripped_ok\n",
        "same_ok 200 auth_kept\n",
        "bad_scheme true\n",
        "notchunked_ok 200 hello\n",
    );
    assert_eq!(stdout, expected);
    let _ = ta.join();
    let _ = tb.join();
}

#[test]
fn f10_tcp_read_preserves_embedded_nul_bytes_asan_clean() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr").to_string();
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/net_http_security_nul_tcp.prpl"
    ))
    .replace("__ADDR__", &addr);
    let dir = tempfile::tempdir().expect("tempdir");
    let bin = compile_prpl(&source, "sec_nul_tcp", dir.path(), true);

    let srv = thread::spawn(move || {
        if let Ok((mut s, _)) = listener.accept() {
            let _ = s.write_all(b"AB\0CD\0EF");
        }
    });

    let out = Command::new(&bin).output().expect("run");
    assert!(
        out.status.success(),
        "ASan stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "len 8\n");
    let _ = srv.join();
}

#[test]
fn f11_f13_f16_f17_f18_file_cors_cookie_url_multipart_and_ws() {
    let dir = tempfile::tempdir().expect("tempdir");
    let reg = dir.path().join("hello.txt");
    std::fs::write(&reg, "world").expect("write reg");

    let fifo = dir.path().join("pipe.fifo");
    let status = Command::new("mkfifo").arg(&fifo).status().expect("mkfifo");
    assert!(status.success(), "mkfifo failed");

    let link = dir.path().join("link.txt");
    std::os::unix::fs::symlink(&reg, &link).expect("symlink");

    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/net_http_security_helpers.prpl"
    ))
    .replace("__REG_PATH__", reg.to_str().unwrap())
    .replace("__FIFO_PATH__", fifo.to_str().unwrap())
    .replace("__LINK_PATH__", link.to_str().unwrap());
    let bin = compile_prpl(&source, "sec_helpers", dir.path(), false);

    let out = Command::new(&bin).output().expect("run helpers");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 10, "stdout:\n{stdout}");
    assert_eq!(lines[0], "file_ok 200 5 world");
    assert_eq!(lines[1], "fifo_err true");
    assert_eq!(lines[2], "symlink_err true");
    assert_eq!(lines[3], "cors_star_err true");
    assert_eq!(lines[4], "cors_crlf_err true");
    assert!(
        lines[5].starts_with("cookie_semi HttpError("),
        "{}",
        lines[5]
    );
    assert!(
        lines[6].starts_with("cookie_crlf HttpError("),
        "{}",
        lines[6]
    );
    assert_eq!(lines[7], "bad_url_err true");
    assert_eq!(lines[8], "mp field1 doc.txt hello");
    assert_eq!(lines[9], "ws hello hello true true");
}
