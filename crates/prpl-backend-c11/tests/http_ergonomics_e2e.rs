//! End-to-end VM + native C11 parity tests for ergonomic HTTP decorators
//! (`@get`, `@post`, `@sse`, `@stream`, `@middleware`) and `http.app()`.

use prpl_backend_c11::{
    BuildOptions, CrossTarget, compile_c11_to_binary, compile_c11_with_options, emit_c11,
};
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;
use prpl_test_support::ChildGuard;
use prpl_vm::{VmConfig, run_program};

fn run_vm_and_native(source: &str) -> (String, String) {
    let parsed = parse(source, "http_ergonomics.prpl");
    assert!(parsed.diags.is_empty(), "parse diags: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, "http_ergonomics.prpl");
    assert!(checked.diags.is_empty(), "check diags: {:?}", checked.diags);

    let vm_out = run_program(&parsed.program, &VmConfig::default());
    assert!(
        vm_out.fault.is_none() && vm_out.exit_code == 0,
        "VM failed: {vm_out:?}"
    );

    let pir = lower_program(&parsed.program, &checked);
    let c_code = emit_c11(&pir, None).expect("emit_c11 failed");
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("http_ergonomics");
    compile_c11_to_binary(&c_code, &bin).expect("compile failed");
    let native = std::process::Command::new(&bin)
        .output()
        .expect("run native");
    assert!(
        native.status.success(),
        "native failed: {}",
        String::from_utf8_lossy(&native.stderr)
    );
    (
        vm_out.stdout,
        String::from_utf8_lossy(&native.stdout).into_owned(),
    )
}

#[test]
fn http_decorators_middleware_params_sse_stream_vm_c11_parity() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/http_ergonomics_e2e_http_decorators_middleware_params_sse_stream_vm_.prpl"
    ));
    let (vm_out, native_out) = run_vm_and_native(source);
    let expected = concat!(
        "401 {\"error\":\"unauthorized\"}\n",
        "200 {\"id\":\"42\"}\n",
        "200 text/event-stream\n",
        "200 text/plain\n",
        "404 {\"error\":\"not found\"}\n",
    );
    assert_eq!(vm_out, expected, "VM mismatch");
    assert_eq!(native_out, expected, "Native C11 mismatch");
}

#[test]
fn http_group_validate_and_auto_otel_span_vm_c11_parity() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/http_ergonomics_e2e_http_group_validate_and_auto_otel_span_vm_c11_pa.prpl"
    ));
    let (vm_out, native_out) = run_vm_and_native(source);
    let expected = concat!(
        "400 {\"error\":\"invalid request body\"}\n",
        "201 {\"created\":\"Ada\"}\n",
        "401 {\"error\":\"unauthorized\"}\n",
    );
    assert_eq!(vm_out, expected, "VM mismatch");
    assert_eq!(native_out, expected, "Native C11 mismatch");
}

#[test]
fn middleware_order_and_method_mismatch() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/http_ergonomics_e2e_middleware_order_and_method_mismatch.prpl"
    ));
    let (vm, native) = run_vm_and_native(source);
    let expected = concat!(
        "first\nsecond\nthird\nhandler\n200\n",
        "first\nsecond\n403\n",
        "first\nthird\n202\n",
        "first\nsecond\nthird\n404\n",
        "first\nsecond\nthird\n405 GET, POST\n",
    );
    assert_eq!(vm, expected);
    assert_eq!(native, expected);
}

fn free_loopback_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    listener.local_addr().expect("local_addr").port()
}

fn raw_http_exchange(port: u16, req: &str) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(3)))
        .ok();
    stream.write_all(req.as_bytes()).expect("write");
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    buf
}

fn emit_prpl_source(source: &str, name: &str) -> String {
    let parsed = parse(source, name);
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    assert!(checked.diags.is_empty(), "{:?}", checked.diags);
    let pir = lower_program(&parsed.program, &checked);
    emit_c11(&pir, None).expect("emit_c11")
}

fn compile_prpl_bin(source: &str, name: &str, dir: &std::path::Path) -> std::path::PathBuf {
    let c_code = emit_prpl_source(source, name);
    let bin = dir.join(name.trim_end_matches(".prpl"));
    compile_c11_to_binary(&c_code, &bin).expect("compile");
    bin
}

#[test]
fn live_epoll_http_sse_stream_and_outbound_post_parity() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let port = free_loopback_port();
    let src = format!(
        r"
use `std/http`

@get(`/users/:id`)
fn user(req: record): record {{
    return http.json(200, {{ id: req.params.id, q: req.query_params.q }})
}}

@post(`/echo`)
fn echo(req: record): record {{
    return http.text(200, req.body)
}}

@sse(`/events`)
fn events(req: record): record {{
    return http.sse([{{ event: `tick`, data: `1` }}, {{ event: `tick`, data: `2` }}])
}}

@stream(`/chunks`)
fn chunks(req: record): record {{
    return http.stream([`hello `, `world`], `text/plain`)
}}

fn main() {{
    let served = http.serve(`127.0.0.1:{port}`, http.app(), 4) or exit `serve failed`
    print(served)
}}
"
    );
    let bin = compile_prpl_bin(&src, "live_http.prpl", tmp.path());
    let child = ChildGuard::spawn_piped(&mut std::process::Command::new(&bin)).expect("spawn");
    std::thread::sleep(std::time::Duration::from_millis(120));

    let r1 = raw_http_exchange(
        port,
        "GET /users/99?q=hi HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r1.contains("200 OK") && r1.contains("\"id\":\"99\"") && r1.contains("\"q\":\"hi\""),
        "r1={r1}"
    );
    let r2 = raw_http_exchange(
        port,
        "GET /events HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r2.contains("Content-Type: text/event-stream")
            && r2.contains("Cache-Control: no-cache")
            && r2.contains("event: tick\ndata: 1\n\nevent: tick\ndata: 2\n\n"),
        "r2={r2}"
    );
    let r3 = raw_http_exchange(
        port,
        "GET /chunks HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r3.contains("Transfer-Encoding: chunked")
            && r3.contains("6\r\nhello \r\n5\r\nworld\r\n0\r\n\r\n"),
        "r3={r3}"
    );
    let client_src = format!(
        "use `std/http`\nfn main() {{\n    let r = http.post(`http://127.0.0.1:{port}/echo`, `payload-ok`) or exit `post failed`\n    print(r.status, r.body)\n}}\n"
    );
    let cp = parse(&client_src, "client.prpl");
    let vm_out = run_program(&cp.program, &VmConfig::default());
    assert_eq!(vm_out.stdout, "200 payload-ok\n", "vm client: {vm_out:?}");

    let out = child.wait_with_output().expect("wait");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "4\n");
}

fn generate_self_signed_cert(
    dir: &std::path::Path,
) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let cert = dir.join("cert.pem");
    let key = dir.join("key.pem");
    let status = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-keyout",
            key.to_str()?,
            "-out",
            cert.to_str()?,
            "-days",
            "1",
            "-nodes",
            "-subj",
            "/CN=127.0.0.1",
            "-addext",
            "subjectAltName=IP:127.0.0.1",
        ])
        .output()
        .ok()?;
    status.status.success().then_some((cert, key))
}

fn compile_tls_prpl_bin(source: &str, name: &str, dir: &std::path::Path) -> std::path::PathBuf {
    let c_code = emit_prpl_source(source, name);
    let bin = dir.join(name.trim_end_matches(".prpl"));
    let target = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        CrossTarget::LinuxGnuX86_64
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        CrossTarget::LinuxGnuAarch64
    } else {
        CrossTarget::HostNative
    };
    let opts = BuildOptions {
        target,
        requires_tls: true,
        ..BuildOptions::default()
    };
    compile_c11_with_options(&c_code, &bin, &opts).expect("compile tls binary");
    bin
}

#[test]
fn live_tls_serve_and_untrusted_cert_rejection() {
    check_tls_server(compile_tls_prpl_bin);
}

// Zig's static Linux binary uses the openssl process. Also exercise the libssl loop.
#[cfg(target_os = "linux")]
#[test]
fn live_tls_host_rejection_preserves_the_request_budget() {
    check_tls_server(|source, name, dir| {
        let file = dir.join("server.c");
        let bin = dir.join("host-server");
        std::fs::write(&file, emit_prpl_source(source, name)).unwrap();
        let build = std::process::Command::new("cc")
            .arg(file)
            .args(["-pthread", "-ldl", "-lm", "-o"])
            .arg(&bin)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        bin
    });
}

fn check_tls_server(compile: fn(&str, &str, &std::path::Path) -> std::path::PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let Some((cert, key)) = generate_self_signed_cert(tmp.path()) else {
        return;
    };
    let port = free_loopback_port();
    let srv_src = format!(
        "use `std/http`\nfn handle(req: record): record {{\n    return http.json(200, {{ tls: true, path: req.path }})\n}}\nfn main() {{\n    let r = http.serve_tls(`127.0.0.1:{port}`, {{ cert_path: `{}`, key_path: `{}` }}, handle, 1)\n    if r is HttpError {{ exit `tls fail: ` + r.message }}\n    print(r)\n}}\n",
        cert.display(),
        key.display()
    );
    let bin = compile(&srv_src, "tls_srv.prpl", tmp.path());
    let child = ChildGuard::spawn_piped(&mut std::process::Command::new(&bin)).expect("spawn tls");
    std::thread::sleep(std::time::Duration::from_millis(150));

    let rej_src = format!(
        "use `std/http`\nfn main() {{\n    let r = http.get(`https://127.0.0.1:{port}/ping`)\n    assert(r is HttpError)\n    print(`rejected`)\n}}\n"
    );
    let rbin = compile_prpl_bin(&rej_src, "tls_rej.prpl", tmp.path());
    let rout = std::process::Command::new(&rbin).output().expect("run rej");
    assert!(
        rout.status.success(),
        "{}",
        String::from_utf8_lossy(&rout.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&rout.stdout), "rejected\n");
    let curl = std::process::Command::new("curl")
        .args([
            "-sS",
            // The static fallback starts a new listener after each handshake.
            "--retry-connrefused",
            "--retry",
            "3",
            "--max-time",
            "5",
            "--cacert",
            cert.to_str().unwrap(),
            &format!("https://127.0.0.1:{port}/ping"),
        ])
        .output()
        .expect("curl");
    assert!(
        curl.status.success(),
        "{}",
        String::from_utf8_lossy(&curl.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&curl.stdout),
        "{\"tls\":true,\"path\":\"/ping\"}"
    );
    let out = child.wait_with_output().expect("wait tls");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n");
}

fn assert_live_sse_fetch_stream(port: u16, dir: &std::path::Path) {
    let client_src = [
        "use `std/http`",
        "use `std/time`",
        "fn main() {",
        "    let start = time.utc_now_ms()",
        &format!(
            "    let lines = http.fetch_stream(`http://127.0.0.1:{port}/gen-sse`, {{ method: `GET` }}) or exit `no`"
        ),
        "    for l in lines {",
        "        if l != `` { print(`{time.utc_now_ms() - start}:{l}`) }",
        "    }",
        "}",
    ]
    .join("\n");
    let cbin = compile_prpl_bin(&client_src, "live_fetch_cli.prpl", dir);
    let cout = std::process::Command::new(&cbin)
        .output()
        .expect("run c11 fetch_stream");
    assert!(
        cout.status.success(),
        "{}",
        String::from_utf8_lossy(&cout.stderr)
    );
    let clines: Vec<String> = String::from_utf8_lossy(&cout.stdout)
        .lines()
        .map(ToOwned::to_owned)
        .collect();
    assert_eq!(clines.len(), 2, "clines={clines:?}");
    let (t0_s, l0) = clines[0].split_once(':').expect("t0:l0");
    let (t1_s, l1) = clines[1].split_once(':').expect("t1:l1");
    assert_eq!((l0, l1), ("data: ev-0", "data: ev-1"));
    let t0: i64 = t0_s.parse().expect("t0");
    let t1: i64 = t1_s.parse().expect("t1");
    assert!(
        t1 - t0 >= 90,
        "expected live incremental SSE arrival, got t0={t0}ms t1={t1}ms"
    );
}

#[test]
fn live_fetch_stream_and_generator_stream_routes_vm_c11_parity() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let port = free_loopback_port();
    let server_src = [
        "use `std/http`",
        "use `std/time`",
        "@stream(`/numbers`)",
        "fn numbers(req: record): yield text {",
        "    for i in 0..3 { yield `line {i}\\n` }",
        "}",
        "@stream(`POST`, `/gen-post`)",
        "fn gen_post(req: record): yield text {",
        "    yield `got:{req.body}`",
        "}",
        "@sse(`/gen-sse`)",
        "fn gen_sse(req: record): yield text {",
        "    yield `ev-0`",
        "    let t0 = time.utc_now_ms()",
        "    for _ in 0..10000000 {",
        "        if time.utc_now_ms() - t0 >= 140 { stop }",
        "    }",
        "    yield `ev-1`",
        "}",
        "fn main() {",
        &format!("    let n = http.serve(`127.0.0.1:{port}`, http.app(), 3) or exit `no`"),
        "    print(n)",
        "}",
    ]
    .join("\n");
    let bin = compile_prpl_bin(&server_src, "gen_stream_srv.prpl", tmp.path());
    let child = ChildGuard::spawn_piped(&mut std::process::Command::new(&bin)).expect("spawn");
    std::thread::sleep(std::time::Duration::from_millis(120));

    let r_get = raw_http_exchange(
        port,
        "GET /numbers HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert!(
        r_get.contains("200 OK")
            && r_get.contains("Transfer-Encoding: chunked")
            && r_get.contains("line 0\n")
            && r_get.contains("line 2\n"),
        "r_get={r_get}"
    );
    let r_post = raw_http_exchange(
        port,
        "POST /gen-post HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 4\r\nConnection: close\r\n\r\nping",
    );
    assert!(
        r_post.contains("200 OK") && r_post.contains("got:ping"),
        "r_post={r_post}"
    );
    assert_live_sse_fetch_stream(port, tmp.path());
    let out = child.wait_with_output().expect("wait");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3\n");
}

#[test]
fn tcp_accept_blocking_and_diagnostics_c11() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let port = free_loopback_port();
    let src = [
        "use `std/net`",
        "fn main() {",
        "    let bad = net.tcp_accept(999)",
        "    print(bad)",
        &format!("    let door = net.tcp_listen(`127.0.0.1:{port}`) or exit `listen`"),
        "    let conn = net.tcp_accept(door) or exit `accept`",
        "    print(conn > 0)",
        "    net.tcp_close(conn)",
        "    net.tcp_close(door)",
        "}",
    ]
    .join("\n");
    let bin = compile_prpl_bin(&src, "tcp_accept_diag.prpl", tmp.path());
    let child = ChildGuard::spawn_piped(&mut std::process::Command::new(&bin))
        .expect("spawn tcp_accept_diag");
    std::thread::sleep(std::time::Duration::from_millis(120));
    let _client = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let out = child.wait_with_output().expect("wait");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!text.contains("HTTP GET"), "bogus HTTP GET error: {text}");
    assert!(
        text.contains("invalid tcp listener handle") && text.contains("true"),
        "unexpected tcp_accept diagnostics: {text}"
    );
}
