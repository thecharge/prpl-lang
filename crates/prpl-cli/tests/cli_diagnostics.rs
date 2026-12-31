//! End-to-end CLI diagnostic and workflow regression tests
//! (Tasks 1.4, 1.11, 1.25, 1.26, 1.29, 1.37, 1.38, and 15.4).

use prpl_test_support::TempWorkspace;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn prpl_bin() -> PathBuf {
    let raw = std::env::var_os(prpl_constants::env::BIN)
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_prpl").into());
    PathBuf::from(raw).canonicalize().unwrap()
}

fn run_cli(dir: &Path, args: &[&str]) -> Output {
    Command::new(prpl_bin())
        .current_dir(dir)
        .env_remove(prpl_constants::env::SIGNING_KEY)
        .env(prpl_constants::env::NO_CACHE, "1")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn version_embeds_deterministic_eight_char_git_sha() {
    let work = TempWorkspace::new("cli-version-sha");
    let out = run_cli(work.path(), &["--version"]);
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap();
    let line = text.trim();
    let expected_prefix = format!("prpl {} (", env!("CARGO_PKG_VERSION"));
    assert!(
        line.starts_with(&expected_prefix) && line.ends_with(')'),
        "unexpected version format: {line}"
    );
    let sha = &line[expected_prefix.len()..line.len() - 1];
    assert_eq!(sha.len(), 8, "expected 8-char SHA: {line}");
    assert!(
        sha.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "expected lowercase hex SHA: {line}"
    );
}

#[test]
fn missing_zig_emits_actionable_diagnostic_for_llvm_and_wasi() {
    let work = TempWorkspace::new("cli-missing-zig");
    let empty_path = work.path().join("empty_bin");
    std::fs::create_dir_all(&empty_path).unwrap();
    let src = work.path().join("app.prpl");
    std::fs::write(&src, "print(1)\n").unwrap();

    for args in [
        vec!["build", "--backend", "llvm", "app.prpl", "-o", "app_llvm"],
        vec![
            "build",
            "--target",
            "wasm32-wasip1",
            "app.prpl",
            "-o",
            "app.wasm",
        ],
    ] {
        let out = Command::new(prpl_bin())
            .current_dir(work.path())
            .env(prpl_constants::env::PATH, &empty_path)
            .env(prpl_constants::env::NO_CACHE, "1")
            .args(&args)
            .output()
            .unwrap();
        assert_ne!(out.status.code(), Some(0), "{args:?} must fail without zig");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("missing prerequisite `zig`") && stderr.contains("PATH"),
            "expected actionable zig diagnostic for {args:?}, got: {stderr}"
        );
        assert!(
            !stderr.contains("os error 2"),
            "must not leak raw os error 2 for {args:?}: {stderr}"
        );
    }
}

#[test]
fn tls_target_validation_fails_closed_for_disabled_and_static_musl() {
    let work = TempWorkspace::new("cli-tls-target");
    let src = work.path().join("tls_app.prpl");
    let lines = [
        "use `std/http`",
        "let resp = http.get(`https://example.com`)",
        "print(resp)",
    ];
    std::fs::write(&src, format!("{}\n", lines.join("\n"))).unwrap();

    let disabled = run_cli(
        work.path(),
        &["build", "--tls", "none", "tls_app.prpl", "-o", "tls_none"],
    );
    assert_eq!(disabled.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&disabled.stderr);
    assert!(
        stderr.contains("TLS is required") && stderr.contains("--tls none"),
        "expected fail-closed TLS diagnostic, got: {stderr}"
    );

    let musl = run_cli(
        work.path(),
        &[
            "build",
            "--target",
            "x86_64-linux-musl",
            "tls_app.prpl",
            "-o",
            "tls_musl",
        ],
    );
    assert_eq!(musl.status.code(), Some(3));
    let musl_err = String::from_utf8_lossy(&musl.stderr);
    assert!(
        musl_err.contains("TLS") && musl_err.contains("static"),
        "expected static-musl TLS rejection, got: {musl_err}"
    );

    let bad_flag = run_cli(
        work.path(),
        &["build", "--tls", "bogus", "tls_app.prpl", "-o", "tls_bad"],
    );
    assert_eq!(bad_flag.status.code(), Some(3));
}

#[test]
fn prove_discovers_proof_blocks_in_package_directory() {
    let work = TempWorkspace::new("cli-prove-dir");
    let init = run_cli(work.path(), &["init", "proof_pkg"]);
    assert_eq!(init.status.code(), Some(0));
    let pkg_dir = work.path().join("proof_pkg");
    let proof_lines = [
        "fn clamp_pos(x: int): int {",
        "    if x < 0 {",
        "        return 0",
        "    }",
        "    return x",
        "}",
        "prove `clamp_non_negative` {",
        "    let x: int = any()",
        "    assert(clamp_pos(x) >= 0, `result is non-negative`)",
        "}",
    ];
    std::fs::write(
        pkg_dir.join("main.prpl"),
        format!("{}\n", proof_lines.join("\n")),
    )
    .unwrap();

    let out = run_cli(&pkg_dir, &["prove", "--json", "."]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["evidence"], "PROVED");
    assert_eq!(parsed["proved"], 1);
}

#[test]
fn fuzz_discovers_package_directory_and_emits_structured_json() {
    let work = TempWorkspace::new("cli-fuzz-dir");
    let init = run_cli(work.path(), &["init", "fuzz_pkg"]);
    assert_eq!(init.status.code(), Some(0));
    let pkg_dir = work.path().join("fuzz_pkg");
    let lines = [
        "fn identity(x: int): int {",
        "    return x",
        "}",
        "print(identity(2))",
    ];
    std::fs::write(pkg_dir.join("main.prpl"), format!("{}\n", lines.join("\n"))).unwrap();

    let out = run_cli(
        &pkg_dir,
        &[
            "test", "--level", "3", "--vm", "--fuzz", "--seed", "32901", "--json", ".",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let parsed: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(parsed["seed"], 32901);
    assert_eq!(parsed["faults"], 0);
    assert!(parsed["iterations"].as_u64().unwrap_or(0) > 0);
    assert!(parsed["crashes"].is_array());
    assert!(!parsed["files"].as_array().unwrap().is_empty());
}

#[test]
fn mutate_discovers_sibling_test_file_for_implementation_file() {
    let work = TempWorkspace::new("cli-mutate-sibling");
    let init = run_cli(work.path(), &["init", "mut_pkg"]);
    assert_eq!(init.status.code(), Some(0));
    let pkg_dir = work.path().join("mut_pkg");
    let core_lines = ["fn add_one(x: int): int {", "    return x + 1", "}"];
    let test_lines = [
        "test `add_one increments` {",
        "    assert(add_one(4) == 5, `4 + 1 == 5`)",
        "}",
    ];
    std::fs::write(
        pkg_dir.join("core.prpl"),
        format!("{}\n", core_lines.join("\n")),
    )
    .unwrap();
    std::fs::write(
        pkg_dir.join("core_test.prpl"),
        format!("{}\n", test_lines.join("\n")),
    )
    .unwrap();

    let out = run_cli(&pkg_dir, &["mutate", "core.prpl"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("mutation score:"),
        "expected mutation score summary, got: {stdout}"
    );
}

#[test]
fn zero_test_invocation_fails_closed() {
    let work = TempWorkspace::new("cli-zero-tests");
    let empty_dir = work.path().join("empty_pkg");
    std::fs::create_dir_all(&empty_dir).unwrap();
    std::fs::write(empty_dir.join("main.prpl"), "print(1)\n").unwrap();

    let text_out = run_cli(&empty_dir, &["test", "--vm", "main.prpl"]);
    assert_ne!(
        text_out.status.code(),
        Some(0),
        "0 executed tests must fail closed in text mode"
    );

    let json_out = run_cli(&empty_dir, &["test", "--vm", "--json", "main.prpl"]);
    assert_ne!(
        json_out.status.code(),
        Some(0),
        "0 executed tests must fail closed in JSON mode"
    );
    let parsed: serde_json::Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(parsed["evidence"], "UNKNOWN");
    assert_eq!(parsed["cases"].as_array().unwrap().len(), 0);
}

#[test]
fn publish_accepts_default_auto_memory_backend() {
    let work = TempWorkspace::new("cli-publish-auto");
    let init = run_cli(work.path(), &["init", "pub_pkg"]);
    assert_eq!(init.status.code(), Some(0));
    let pkg_dir = work.path().join("pub_pkg");
    let registry_dir = work.path().join("registry");
    std::fs::create_dir_all(&registry_dir).unwrap();
    let manifest_lines = [
        "[package]",
        "name = \"pub_pkg\"",
        "version = \"0.1.0\"",
        "license = \"MIT\"",
        "owner = \"prpl-team\"",
        "description = \"Publish test package\"",
        "[[package.authors]]",
        "name = \"PRPL Test\"",
    ];
    std::fs::write(
        pkg_dir.join("pkg.toml"),
        format!("{}\n", manifest_lines.join("\n")),
    )
    .unwrap();

    let out = run_cli(
        &pkg_dir,
        &[
            "publish",
            "--allow-dirty",
            "--registry",
            registry_dir.to_str().unwrap(),
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
