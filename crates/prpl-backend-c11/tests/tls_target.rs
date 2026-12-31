//! Compile-time fail-closed TLS target validation, static-musl TLS flags,
//! `<out>.capabilities.json` receipts, and live TLS handshake under empty `PATH`.

use prpl_backend_c11::{
    BuildOptions, CrossTarget, TlsProvider, build_compiler_args, capabilities_receipt_path,
    compile_c11_with_options, emit_c11, module_uses_tls, validate_tls_target,
};
use prpl_check::check_program;
use prpl_pir::{PirModule, lower_program};
use prpl_syntax::parse;
use prpl_test_support::ChildGuard;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

fn lower(src: &str, name: &str) -> PirModule {
    let parsed = parse(src, name);
    assert!(parsed.diags.is_empty(), "{name}: {:?}", parsed.diags);
    let checked = check_program(&parsed.program, name);
    lower_program(&parsed.program, &checked)
}

#[test]
fn tls_target_module_detection_matrix() {
    let https_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/tls_target_https_client.prpl"
    ));
    let plain_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/tls_target_plain.prpl"
    ));
    assert!(module_uses_tls(&lower(https_src, "https.prpl")));
    assert!(!module_uses_tls(&lower(plain_src, "plain.prpl")));

    for positive in [
        "use `std/http`\nlet _ = http.serve_tls(`127.0.0.1:0`, {}, r => r, 1)\n",
        "use `std/net`\nlet _ = net.tls_connect(`127.0.0.1:443`, `example.com`)\n",
        "use `std/db`\nlet _ = db.open(`postgres://u:p@h/db?sslmode=require`)\n",
        "use `std/db`\nlet _ = db.open(`postgres://u:p@h/db?sslmode=verify-ca`)\n",
        "use `std/db`\nlet _ = db.open(`postgres://u:p@h/db?sslmode=verify-full`)\n",
    ] {
        assert!(module_uses_tls(&lower(positive, "pos.prpl")), "{positive}");
    }

    for negative in [
        "use `std/http`\nlet _ = http.get(`http://127.0.0.1:8080/health`)\n",
        "use `std/db`\nlet _ = db.open(`:memory:`)\n",
    ] {
        assert!(!module_uses_tls(&lower(negative, "neg.prpl")), "{negative}");
    }
}

#[test]
fn tls_target_rejects_static_musl_dynamic_openssl_and_accepts_linux_gnu() {
    for musl in [
        CrossTarget::LinuxX86_64,
        CrossTarget::LinuxAarch64,
        CrossTarget::LinuxArmv7,
        CrossTarget::LinuxRiscv64,
    ] {
        let err = validate_tls_target(musl, TlsProvider::DynamicOpenSsl, true)
            .expect_err("static musl without static TLS must fail closed")
            .to_string();
        assert!(err.contains("static musl"), "{err}");
        assert!(err.contains("x86_64-linux-gnu"), "{err}");
        assert!(err.contains("static-openssl"), "{err}");

        assert!(validate_tls_target(musl, TlsProvider::StaticOpenSsl, true).is_ok());
        assert!(validate_tls_target(musl, TlsProvider::StaticMbedTls, true).is_ok());
        assert!(validate_tls_target(musl, TlsProvider::DynamicOpenSsl, false).is_ok());
    }

    assert!(
        validate_tls_target(
            CrossTarget::LinuxGnuX86_64,
            TlsProvider::DynamicOpenSsl,
            true
        )
        .is_ok()
    );
    assert!(
        validate_tls_target(
            CrossTarget::LinuxGnuAarch64,
            TlsProvider::DynamicOpenSsl,
            true
        )
        .is_ok()
    );
    assert!(validate_tls_target(CrossTarget::LinuxGnuX86_64, TlsProvider::None, true).is_err());
}

#[test]
fn tls_target_gnu_triples_and_static_openssl_flags() {
    assert_eq!(
        CrossTarget::parse_native_target("x86_64-linux-gnu"),
        Some(CrossTarget::LinuxGnuX86_64)
    );
    assert_eq!(
        CrossTarget::parse_native_target("aarch64-linux-gnu"),
        Some(CrossTarget::LinuxGnuAarch64)
    );
    assert_eq!(CrossTarget::LinuxGnuX86_64.zig_triple(), "x86_64-linux-gnu");
    assert_eq!(
        CrossTarget::LinuxGnuAarch64.zig_triple(),
        "aarch64-linux-gnu"
    );

    let static_opts = BuildOptions {
        target: CrossTarget::LinuxX86_64,
        tls_provider: TlsProvider::StaticOpenSsl,
        requires_tls: true,
        ..BuildOptions::default()
    };
    let (_, args) = build_compiler_args(Path::new("u.c"), Path::new("u"), &static_opts)
        .expect("static openssl args");
    assert!(args.iter().any(|a| a == "-DPRPL_TLS_STATIC_OPENSSL=1"));
    assert!(args.iter().any(|a| a == "-lssl"));
    assert!(args.iter().any(|a| a == "-lcrypto"));
}

#[test]
fn tls_target_compile_fails_closed_on_static_musl_and_emits_capabilities_on_gnu() {
    let https_src = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-backend-c11/tls_target_https_client.prpl"
    ));
    let pir = lower(https_src, "https.prpl");
    let c_src = emit_c11(&pir, None).expect("emit_c11");
    assert!(module_uses_tls(&pir));

    let tmp = tempfile::tempdir().expect("tempdir");
    let musl_bin = tmp.path().join("musl_tls");
    let musl_opts = BuildOptions {
        target: CrossTarget::LinuxX86_64,
        tls_provider: TlsProvider::DynamicOpenSsl,
        requires_tls: true,
        emit_capabilities: true,
        ..BuildOptions::default()
    };
    let err = compile_c11_with_options(&c_src, &musl_bin, &musl_opts)
        .expect_err("static musl TLS build must fail closed");
    assert!(err.contains("static musl"), "{err}");
    assert!(!musl_bin.exists());

    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let gnu_bin = tmp.path().join("gnu_tls");
        let gnu_opts = BuildOptions {
            target: CrossTarget::LinuxGnuX86_64,
            tls_provider: TlsProvider::DynamicOpenSsl,
            requires_tls: true,
            emit_capabilities: true,
            ..BuildOptions::default()
        };
        compile_c11_with_options(&c_src, &gnu_bin, &gnu_opts).expect("linux-gnu TLS build");
        let receipt_path = capabilities_receipt_path(&gnu_bin);
        let receipt = std::fs::read_to_string(&receipt_path).expect("read capabilities receipt");
        for expected in [
            "\"target\": \"x86_64-linux-gnu\"",
            "\"libc\": \"glibc\"",
            "\"pie\": true",
            "\"tls_provider\": \"dynamic-openssl\"",
            "\"tls1.2\"",
            "\"tls1.3\"",
            "\"cert-verify\"",
        ] {
            assert!(
                receipt.contains(expected),
                "missing {expected} in {receipt}"
            );
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn generate_self_signed_cert(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let cert = dir.join("cert.pem");
    let key = dir.join("key.pem");
    let status = Command::new("openssl")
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn tls_target_live_handshake_succeeds_under_empty_path() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let Some((cert, key)) = generate_self_signed_cert(tmp.path()) else {
        return;
    };
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port();
    let srv_src = format!(
        "use `std/http`\nfn handle(req: record): record {{\n    return http.json(200, {{ ok: true, path: req.path }})\n}}\nfn main() {{\n    let r = http.serve_tls(`127.0.0.1:{port}`, {{ cert_path: `{}`, key_path: `{}` }}, handle, 1)\n    if r is HttpError {{ exit r.message }}\n    print(r)\n}}\n",
        cert.display(),
        key.display()
    );
    let pir = lower(&srv_src, "srv_tls.prpl");
    assert!(module_uses_tls(&pir));
    let c_src = emit_c11(&pir, None).expect("emit_c11");
    let bin = tmp.path().join("srv_tls");
    let opts = BuildOptions {
        target: CrossTarget::LinuxGnuX86_64,
        tls_provider: TlsProvider::DynamicOpenSsl,
        requires_tls: true,
        emit_capabilities: true,
        ..BuildOptions::default()
    };
    compile_c11_with_options(&c_src, &bin, &opts).expect("compile gnu tls server");

    let mut cmd = Command::new(&bin);
    cmd.env("PATH", "");
    let child = ChildGuard::spawn_piped(&mut cmd).expect("spawn tls server under empty PATH");
    std::thread::sleep(std::time::Duration::from_millis(120));

    let curl = Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "5",
            "--cacert",
            cert.to_str().unwrap(),
            &format!("https://127.0.0.1:{port}/health"),
        ])
        .output()
        .expect("curl");
    assert!(
        curl.status.success(),
        "curl failed: {}",
        String::from_utf8_lossy(&curl.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&curl.stdout),
        "{\"ok\":true,\"path\":\"/health\"}"
    );
    let srv_out = child.wait_with_output().expect("wait server");
    assert!(
        srv_out.status.success(),
        "server failed: {}",
        String::from_utf8_lossy(&srv_out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&srv_out.stdout), "1\n");
}
