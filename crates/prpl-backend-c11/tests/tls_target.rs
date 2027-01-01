//! Compile-time fail-closed TLS target validation, static-musl TLS flags,
//! `<out>.capabilities.json` receipts, static-musl ELF/empty-`PATH` verification,
//! and separate GNU dynamic-OpenSSL empty-`PATH` handshake verification.

use prpl_backend_c11::{
    BuildOptions, CrossTarget, TlsProvider, build_capabilities_receipt, build_compiler_args,
    capabilities_receipt_path, compile_c11_with_options, emit_c11, module_uses_tls,
    validate_tls_target,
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
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_serve_tls.prpl"),
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_net_tls.prpl"),
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_db_require.prpl"),
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_db_verify_ca.prpl"),
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_db_verify_full.prpl"),
    ] {
        assert!(module_uses_tls(&lower(positive, "pos.prpl")), "{positive}");
    }

    for negative in [
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_http_plain.prpl"),
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_db_memory.prpl"),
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
fn tls_server_c_source(cert: &Path, key: &Path, port: u16) -> String {
    let srv_src =
        include_str!("../../../assets/prpl/crates/prpl-backend-c11/tls_target_live_server.prpl")
            .replace("__PORT__", &port.to_string())
            .replace("__CERT__", &cert.display().to_string())
            .replace("__KEY__", &key.display().to_string());
    let pir = lower(&srv_src, "srv_tls.prpl");
    assert!(module_uses_tls(&pir));
    emit_c11(&pir, None).expect("emit_c11")
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn run_live_tls_handshake_under_empty_path(bin: &Path, cert: &Path, port: u16) {
    let mut cmd = Command::new(bin);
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn find_static_musl_tls_provider() -> Option<(TlsProvider, PathBuf)> {
    let zig_ok = Command::new("zig")
        .arg("version")
        .output()
        .is_ok_and(|out| out.status.success());
    if !zig_ok {
        return None;
    }
    let env_candidates = [
        (
            TlsProvider::StaticOpenSsl,
            std::env::var_os(prpl_constants::env::STATIC_OPENSSL_DIR).map(PathBuf::from),
        ),
        (
            TlsProvider::StaticMbedTls,
            std::env::var_os(prpl_constants::env::STATIC_MBEDTLS_DIR).map(PathBuf::from),
        ),
    ];
    for (provider, maybe_dir) in env_candidates {
        if let Some(dir) = maybe_dir.filter(|d| has_static_tls_archives(provider, d)) {
            return Some((provider, dir));
        }
    }
    for dir in [
        Path::new("/usr/lib/x86_64-linux-musl"),
        Path::new("/usr/local/musl/lib"),
        Path::new("/opt/prpl-static-tls/lib"),
    ] {
        for provider in [TlsProvider::StaticOpenSsl, TlsProvider::StaticMbedTls] {
            if has_static_tls_archives(provider, dir) {
                return Some((provider, dir.to_path_buf()));
            }
        }
    }
    None
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn has_static_tls_archives(provider: TlsProvider, dir: &Path) -> bool {
    match provider {
        TlsProvider::StaticOpenSsl => {
            dir.join("libssl.a").is_file() && dir.join("libcrypto.a").is_file()
        }
        TlsProvider::StaticMbedTls => {
            dir.join("libmbedtls.a").is_file()
                && dir.join("libmbedx509.a").is_file()
                && dir.join("libmbedcrypto.a").is_file()
        }
        TlsProvider::DynamicOpenSsl | TlsProvider::None => false,
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn assert_no_dynamic_tls_needed(bin: &Path) {
    let output = Command::new("readelf")
        .args(["-d"])
        .arg(bin)
        .output()
        .expect("readelf -d must succeed on static musl binary");
    assert!(
        output.status.success(),
        "readelf -d failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if line.contains("(NEEDED)") {
            assert!(
                !line.contains("libssl")
                    && !line.contains("libcrypto")
                    && !line.contains("libmbedtls")
                    && !line.contains("libc.so"),
                "static musl binary must not have dynamic TLS/glibc NEEDED entry: {line}"
            );
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn require_static_tls_qualification() -> bool {
    ["PRPL_REQUIRE_STATIC_TLS", "PRPL_QUALIFICATION"]
        .iter()
        .any(|var| std::env::var(var).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")))
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn enforce_static_tls_availability(
    provider: Option<(TlsProvider, PathBuf)>,
    qualification_mode: bool,
) -> Option<(TlsProvider, PathBuf)> {
    if provider.is_none() {
        assert!(
            !qualification_mode,
            "X26 fail-closed: PRPL_REQUIRE_STATIC_TLS/PRPL_QUALIFICATION requires zig and static musl TLS archives (set {} or {})",
            prpl_constants::env::STATIC_OPENSSL_DIR,
            prpl_constants::env::STATIC_MBEDTLS_DIR,
        );
    }
    provider
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn tls_target_gnu_dynamic_openssl_live_handshake_succeeds_under_empty_path() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (cert, key) = generate_self_signed_cert(tmp.path())
        .expect("openssl must be available to generate self-signed TLS test certificate");
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port();
    let c_src = tls_server_c_source(&cert, &key, port);
    let bin = tmp.path().join("srv_tls_gnu_dynamic_openssl");
    let opts = BuildOptions {
        target: CrossTarget::LinuxGnuX86_64,
        tls_provider: TlsProvider::DynamicOpenSsl,
        requires_tls: true,
        emit_capabilities: true,
        ..BuildOptions::default()
    };
    compile_c11_with_options(&c_src, &bin, &opts).expect("compile gnu dynamic-openssl tls server");

    let receipt =
        std::fs::read_to_string(capabilities_receipt_path(&bin)).expect("read gnu receipt");
    assert!(
        receipt.contains("\"target\": \"x86_64-linux-gnu\""),
        "{receipt}"
    );
    assert!(receipt.contains("\"libc\": \"glibc\""), "{receipt}");
    assert!(
        receipt.contains("\"tls_provider\": \"dynamic-openssl\""),
        "{receipt}"
    );

    run_live_tls_handshake_under_empty_path(&bin, &cert, port);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn run_static_musl_live_handshake(tls_provider: TlsProvider, lib_dir: PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (cert, key) = generate_self_signed_cert(tmp.path())
        .expect("openssl must be available to generate self-signed TLS test certificate");
    let port = TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port();
    let c_src = tls_server_c_source(&cert, &key, port);
    let bin = tmp.path().join("srv_tls_static_musl");
    let opts = BuildOptions {
        target: CrossTarget::LinuxX86_64,
        tls_provider,
        requires_tls: true,
        emit_capabilities: true,
        static_tls_lib_dir: Some(lib_dir),
        ..BuildOptions::default()
    };
    compile_c11_with_options(&c_src, &bin, &opts).expect("compile static-musl tls server");

    let receipt =
        std::fs::read_to_string(capabilities_receipt_path(&bin)).expect("read static-musl receipt");
    for expected in [
        "\"target\": \"x86_64-linux-musl\"",
        "\"libc\": \"musl\"",
        &format!("\"tls_provider\": \"{}\"", tls_provider.as_str()),
        "\"tls1.2\"",
        "\"tls1.3\"",
        "\"cert-verify\"",
    ] {
        assert!(
            receipt.contains(expected),
            "missing {expected} in {receipt}"
        );
    }
    assert!(
        tls_provider.as_str().contains("static"),
        "expected static TLS provider, got {}",
        tls_provider.as_str()
    );
    assert_no_dynamic_tls_needed(&bin);

    run_live_tls_handshake_under_empty_path(&bin, &cert, port);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn tls_target_static_musl_live_handshake_succeeds_under_empty_path() {
    for provider in [TlsProvider::StaticOpenSsl, TlsProvider::StaticMbedTls] {
        let preview_opts = BuildOptions {
            target: CrossTarget::LinuxX86_64,
            tls_provider: provider,
            requires_tls: true,
            emit_capabilities: true,
            ..BuildOptions::default()
        };
        let preview = build_capabilities_receipt("zig", &preview_opts).to_json();
        assert!(
            preview.contains("\"target\": \"x86_64-linux-musl\""),
            "{preview}"
        );
        assert!(preview.contains("\"libc\": \"musl\""), "{preview}");
        assert!(
            preview.contains(&format!("\"tls_provider\": \"{}\"", provider.as_str())),
            "{preview}"
        );
    }

    let qualification = require_static_tls_qualification();
    if let Some((tls_provider, lib_dir)) =
        enforce_static_tls_availability(find_static_musl_tls_provider(), qualification)
    {
        run_static_musl_live_handshake(tls_provider, lib_dir);
    } else {
        eprintln!(
            "[UNAVAILABLE:static-musl-tls] live x86_64-linux-musl static-TLS link/handshake unavailable on dev host; set PRPL_REQUIRE_STATIC_TLS=1 with {} or {} for qualification",
            prpl_constants::env::STATIC_OPENSSL_DIR,
            prpl_constants::env::STATIC_MBEDTLS_DIR,
        );
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
#[should_panic(expected = "X26 fail-closed")]
fn tls_target_qualification_mode_fails_closed_without_static_archives() {
    let _ = enforce_static_tls_availability(None, true);
}
