//! Track 2 remediation E2E tests for `prpl-vm`:
//! `std/probe`, `std/math` `TargetSupport::ALL`, `http.serve_tls`, `std/net`
//! (`tcp_set_nodelay`, Unix sockets, `tls_connect`), `std/http` (`file`, `parse_multipart`,
//! live `ws_upgrade`/`ws_send`/`ws_recv`/`ws_close`), `std/compress` (`zstd_*`),
//! `std/ui` (`term_width`, `term_height`, `UiNode` + `render`), `std/cert` (`parse_der`),
//! protocol socket transports (`ble`, `wifi`, `mqtt`, `coap`, `quic`, `grpc`),
//! and FIPS 205 `SLH-DSA-SHAKE-128f` (17,088 B signature KAT).

use prpl_stdlib::builtins::TargetProfile;
use prpl_stdlib::effect_modules::check_module_target_support;
use prpl_vm::{VmConfig, run_program};

fn eval_vm(lines: &[&str]) -> Vec<String> {
    let src = lines.join("\n");
    let prog = prpl_syntax::parse(&src, "track2_e2e.prpl");
    assert!(
        prog.diags.is_empty(),
        "parse errors: {:?}\nsrc:\n{src}",
        prog.diags
    );
    let out = run_program(&prog.program, &VmConfig::default());
    assert!(out.fault.is_none(), "vm fault: {:?}", out.fault);
    out.stdout.lines().map(ToOwned::to_owned).collect()
}

#[test]
fn std_math_supports_embedded_and_probe_works_in_vm() {
    assert!(check_module_target_support("std/math", TargetProfile::Embedded, "t.prpl", 1).is_ok());
    let out = eval_vm(&[
        "use `std/probe`",
        "let s1 = probe.steps()",
        "let xs = [1, 2, 3, 4]",
        "let s2 = probe.steps()",
        "let b = probe.bytes()",
        "print(s2 > s1)",
        "print(b >= 0)",
        "print(len(xs))",
    ]);
    assert_eq!(out, vec!["true", "true", "4"]);
}

#[test]
fn cert_parse_der_compress_zstd_and_ui_nodes_vm() {
    let (cert_pem, _) =
        prpl_stdlib::pure_modules::cert::generate_self_signed("demo.local", &["demo.local"], 30)
            .expect("gen cert");
    let parsed = prpl_stdlib::pure_modules::cert::parse_pem(&cert_pem).expect("parse pem");
    let der_hex = prpl_stdlib::crypto::to_hex(&parsed.raw_der);
    let expected_fp = prpl_stdlib::pure_modules::cert::fingerprint_sha256(&parsed);

    let out = eval_vm(&[
        "use `std/cert`",
        "use `std/compress`",
        "use `std/ui`",
        &format!("let from_der = cert.parse_der(`{der_hex}`)"),
        "print(from_der.subject == `CN=demo.local`)",
        &format!("print(from_der.fingerprint_sha256 == `{expected_fp}`)"),
        "let z = compress.zstd_compress(`AAAAAAAAAAAAAAAAAAAAhello zstd`)",
        "print(z.starts_with(`28b52ffd`))",
        "print(compress.zstd_decompress(z))",
        "print(ui.term_width() > 0)",
        "print(ui.term_height() > 0)",
        "let n = ui.box_node(`Panel`, [ui.row_node([ui.text_node(`A`), ui.text_node(`B`)], 2)], true)",
        "let rendered = ui.render(n)",
        "print(rendered.contains(`Panel`) && rendered.contains(`A  B`))",
    ]);
    assert_eq!(
        out,
        vec![
            "true",
            "true",
            "true",
            "AAAAAAAAAAAAAAAAAAAAhello zstd",
            "true",
            "true",
            "true",
        ]
    );
}

#[test]
fn http_file_and_multipart_and_live_ws_vm() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fpath = dir.path().join("hello.json");
    std::fs::write(&fpath, r#"{"ok":true}"#).expect("write");
    let fpath_s = fpath.to_string_lossy().replace('\\', "/");

    let out = eval_vm(&[
        "use `std/http`",
        "use `std/net`",
        &format!("let f = http.file(`{fpath_s}`)"),
        "print(f.status)",
        "print(f.content_type)",
        "print(f.body)",
        "let mp_body = `--bnd\\r\\nContent-Disposition: form-data; name=\"k\"\\r\\n\\r\\nval1\\r\\n--bnd--\\r\\n`",
        "let parts = http.parse_multipart(mp_body, `bnd`)",
        "print(len(parts))",
        "print(parts[0].name)",
        "print(parts[0].body)",
        "let srv = net.tcp_listen(`127.0.0.1:0`)",
        "let addr = net.local_addr(srv)",
        "let cli = net.tcp_connect(addr)",
        "let acc = net.tcp_accept(srv)",
        "net.tcp_set_nodelay(cli, true)",
        "http.ws_upgrade(acc, `dGhlIHNhbXBsZSBub25jZQ==`)",
        "let hs = net.tcp_read(cli, 512)",
        "print(hs.contains(`101 Switching Protocols`) && hs.contains(`s3pPLMBiTxaQ9kYGzzhZRbK+xOo=`))",
        "http.ws_send(acc, `ping-ws`, 1)",
        "let frame = http.ws_recv(cli)",
        "print(frame.opcode)",
        "print(frame.payload)",
        "http.ws_close(acc, 1000, `bye`)",
        "net.tcp_close(cli)",
        "net.tcp_close(srv)",
    ]);
    assert_eq!(
        out,
        vec![
            "200",
            "application/json",
            r#"{"ok":true}"#,
            "1",
            "k",
            "val1",
            "true",
            "1",
            "ping-ws",
        ]
    );
}

#[cfg(unix)]
#[test]
fn unix_sockets_and_protocol_transports_vm() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sock_path = dir.path().join("prpl_test.sock");
    let sock_s = sock_path.to_string_lossy().to_string();

    let out = eval_vm(&[
        "use `std/net`",
        "use `std/ble`",
        "use `std/wifi`",
        "use `std/mqtt`",
        "use `std/coap`",
        "use `std/quic`",
        "use `std/grpc`",
        &format!("let ul = net.unix_listen(`{sock_s}`)"),
        &format!("let uc = net.unix_connect(`{sock_s}`)"),
        "let ua = net.unix_accept(ul)",
        "net.tcp_write(uc, `unix-ok`)",
        "print(net.tcp_read(ua, 64))",
        "net.tcp_close(ua)",
        "net.tcp_close(uc)",
        "net.tcp_close(ul)",
        "let u1 = net.udp_bind(`127.0.0.1:0`)",
        "let u2 = net.udp_bind(`127.0.0.1:0`)",
        "let a2 = net.local_addr(u2)",
        "let adv = ble.encode_adv(`PRPL`, `180f`, 6)",
        "ble.send_adv(u1, a2, adv)",
        "let br = ble.recv_adv(u2, 256)",
        "print(ble.decode_adv(br.frame_hex).name)",
        "wifi.send_frame(u1, a2, `deadbeef`)",
        "print(wifi.recv_frame(u2, 256).frame_hex)",
        "let cpkt = coap.encode_packet(0, 1, 7, `temp`, `22C`)",
        "coap.send_packet(u1, a2, cpkt)",
        "let cr = coap.recv_packet(u2, 256)",
        "print(coap.decode_packet(cr.packet_hex).payload)",
        "quic.send_datagram(u1, a2, `c000000001`)",
        "print(quic.recv_datagram(u2, 256).payload_hex)",
        "net.udp_close(u1)",
        "net.udp_close(u2)",
        "let tl = net.tcp_listen(`127.0.0.1:0`)",
        "let ta = net.local_addr(tl)",
        "let tc = net.tcp_connect(ta)",
        "let ts = net.tcp_accept(tl)",
        "let mp = mqtt.encode_publish(`t/1`, `hi-mqtt`, 0)",
        "mqtt.send_frame(tc, mp)",
        "let mr = mqtt.recv_frame(ts, 256)",
        "print(mqtt.decode_publish(mr).payload)",
        "grpc.send_frame(tc, `68656c6c6f`, false)",
        "let gr = grpc.recv_frame(ts)",
        "print(gr.payload_hex)",
        "net.tcp_close(ts)",
        "net.tcp_close(tc)",
        "net.tcp_close(tl)",
    ]);
    assert_eq!(
        out,
        vec![
            "unix-ok",
            "PRPL",
            "deadbeef",
            "22C",
            "c000000001",
            "hi-mqtt",
            "68656c6c6f",
        ]
    );
}

#[test]
fn fips205_slh_dsa_17088_bytes_vm() {
    let out = eval_vm(&[
        "use `std/pqc`",
        "let kp = pqc.slh_dsa_keygen(`000102030405060708090a0b0c0d0e0f`, `101112131415161718191a1b1c1d1e1f`, `202122232425262728292a2b2c2d2e2f`)",
        "print(kp.pk)",
        "let sig = pqc.slh_dsa_sign(kp.sk, ``)",
        "print(sig.byte_len)",
        "print(pqc.sha3_256(sig))",
        "print(pqc.slh_dsa_verify(kp.pk, ``, sig))",
    ]);
    assert_eq!(
        out,
        vec![
            "202122232425262728292a2b2c2d2e2fa90e4715b9a925c332801767fd786371",
            "34176",
            "40e58c9d04dfa76f17feef7f7ec5ae68154b587ec890bf366ea424617af5993b",
            "true",
        ]
    );
}

#[test]
fn http_serve_tls_and_net_tls_connect_vm() {
    // Generate a real RSA self-signed cert/key via openssl CLI if available, and run a real
    // loopback HTTPS server in `http.serve_tls` queried by `net.tls_connect`!
    let dir = tempfile::tempdir().expect("tempdir");
    let cert_p = dir.path().join("cert.pem");
    let key_p = dir.path().join("key.pem");
    let ok = std::process::Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-keyout",
            key_p.to_str().unwrap(),
            "-out",
            cert_p.to_str().unwrap(),
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=DNS:localhost,IP:127.0.0.1",
        ])
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        return;
    }
    let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let addr = format!("127.0.0.1:{port}");
    let cert_s = cert_p.to_string_lossy().to_string();
    let key_s = key_p.to_string_lossy().to_string();
    let addr_srv = addr.clone();
    let cert_srv = cert_s.clone();
    let key_srv = key_s.clone();

    let srv_handle = std::thread::spawn(move || {
        eval_vm(&[
            "use `std/http`",
            "fn h(req: record): record { return http.text(200, `tls-ok:` + req.path) }",
            &format!(
                "let n = http.serve_tls(`{addr_srv}`, {{ cert_path: `{cert_srv}`, key_path: `{key_srv}` }}, h, 1)"
            ),
            "print(n)",
        ])
    });

    std::thread::sleep(std::time::Duration::from_millis(120));
    let cli_out = eval_vm(&[
        "use `std/net`",
        &format!("let c = net.tls_connect(`{addr}`, `localhost`, `{cert_s}`)"),
        "net.tcp_write(c, `GET /secure HTTP/1.1\\r\\nHost: localhost\\r\\nConnection: close\\r\\n\\r\\n`)",
        "let resp = net.tcp_read(c, 4096)",
        "net.tcp_close(c)",
        "print(resp.contains(`200 OK`) && resp.contains(`tls-ok:/secure`))",
    ]);
    let srv_out = srv_handle.join().expect("server thread");
    assert_eq!(srv_out, vec!["1"]);
    assert_eq!(cli_out, vec!["true"]);
}
