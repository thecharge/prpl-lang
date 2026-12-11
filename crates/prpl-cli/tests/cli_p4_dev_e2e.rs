//! E2E tests for Phase P4 CLI developer ecosystem commands (`Task 9.3`).

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use tempfile::tempdir;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

#[test]
fn cli_learn_and_help_man_work() {
    let out = Command::new(prpl_bin())
        .args(["learn", "errors"])
        .output()
        .expect("run learn");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("PRPL Errors:"));

    let man = Command::new(prpl_bin())
        .args(["help", "--man"])
        .output()
        .expect("run help --man");
    assert!(man.status.success());
    let man_out = String::from_utf8_lossy(&man.stdout);
    assert!(man_out.contains(".TH PRPL 1"));
    assert!(man_out.contains(".SH EXIT STATUS"));
}

fn create_demo_package(pkg_dir: &std::path::Path) -> &'static str {
    fs::create_dir_all(pkg_dir).expect("mkdir pkg");
    let manifest = r#"
[package]
name = "demo_pkg"
version = "1.0.0"
license = "MIT"
owner = "PRPL Maintainers"
authors = [{ name = "Alice", email = "alice@example.com" }]
description = "Demo package for publish verification."

[memory]
preferred = "tree"
supported = ["tree", "slab"]
spill_policy = "allow"
isolation = "shared"

[release]
default_branch = "main"
release_branches = ["main"]
"#;
    fs::write(pkg_dir.join("pkg.toml"), manifest).expect("write pkg.toml");
    fs::write(
        pkg_dir.join("lib.prpl"),
        "export type Score = int\nexport fn double(x: int): int { return x * 2 }\n",
    )
    .expect("write lib.prpl");
    fs::write(
        pkg_dir.join("lib_test.prpl"),
        "test \"basic\" { assert(1 + 1 == 2) }\n",
    )
    .expect("write lib_test.prpl");
    manifest
}

#[test]
fn cli_sig_and_publish_enforce_branch_and_semver() {
    let tmp = tempdir().expect("tmp");
    let pkg_dir = tmp.path().join("demo_pkg");
    let reg_dir = tmp.path().join("local_registry");
    let manifest = create_demo_package(&pkg_dir);

    // 1. `prpl sig` outputs compact <2,000-token API + memory badge
    let sig = Command::new(prpl_bin())
        .args(["sig", pkg_dir.to_str().expect("str")])
        .output()
        .expect("run sig");
    assert!(
        sig.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&sig.stderr)
    );
    let sig_out = String::from_utf8_lossy(&sig.stdout);
    assert!(sig_out.contains("# package demo_pkg@1.0.0"));
    assert!(sig_out.contains("[memory: preferred=tree supported=[tree,slab]"));
    assert!(sig_out.contains("export fn double("));
    assert!(sig_out.split_whitespace().count() < 2000);

    // 2. Disallowed branch is blocked with E050
    let bad_branch = Command::new(prpl_bin())
        .args([
            "publish",
            "--registry",
            reg_dir.to_str().expect("str"),
            "--branch",
            "feat/wip",
            pkg_dir.to_str().expect("str"),
        ])
        .output()
        .expect("run bad branch publish");
    assert!(!bad_branch.status.success());
    let err = format!(
        "{}{}",
        String::from_utf8_lossy(&bad_branch.stdout),
        String::from_utf8_lossy(&bad_branch.stderr)
    );
    assert!(err.contains("E050"), "expected E050, got: {err}");

    // 3. Publish v1.0.0 on main succeeds and emits surface.json, sbom.cdx.json, signature.json
    let pub1 = Command::new(prpl_bin())
        .args([
            "publish",
            "--registry",
            reg_dir.to_str().expect("str"),
            "--branch",
            "main",
            pkg_dir.to_str().expect("str"),
        ])
        .output()
        .expect("run publish v1");
    assert!(
        pub1.status.success(),
        "publish v1 failed: {} {}",
        String::from_utf8_lossy(&pub1.stdout),
        String::from_utf8_lossy(&pub1.stderr)
    );
    let rel1 = reg_dir.join("demo_pkg").join("1.0.0");
    assert!(rel1.join("surface.json").exists());
    assert!(rel1.join("sbom.cdx.json").exists());
    assert!(rel1.join("signature.json").exists());

    // 4. Breaking API change (removed export fn) under minor bump 1.1.0 is rejected (E051)
    fs::write(pkg_dir.join("pkg.toml"), manifest.replace("1.0.0", "1.1.0")).expect("bump to 1.1.0");
    fs::write(pkg_dir.join("lib.prpl"), "export type Score = int\n").expect("break API");

    let pub_break = Command::new(prpl_bin())
        .args([
            "publish",
            "--registry",
            reg_dir.to_str().expect("str"),
            "--branch",
            "main",
            pkg_dir.to_str().expect("str"),
        ])
        .output()
        .expect("run breaking publish");
    assert!(!pub_break.status.success());
    let err_break = String::from_utf8_lossy(&pub_break.stderr);
    assert!(
        err_break.contains("E051"),
        "expected E051, got: {err_break}"
    );
}

#[test]
fn cli_lsp_stdio_roundtrip() {
    let mut child = Command::new(prpl_bin())
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn prpl lsp");

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let shutdown = r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#;
    let exit = r#"{"jsonrpc":"2.0","method":"exit"}"#;

    let mut stdin = child.stdin.take().expect("stdin");
    for msg in [init, shutdown, exit] {
        write!(stdin, "Content-Length: {}\r\n\r\n{}", msg.len(), msg).expect("write msg");
    }
    drop(stdin);

    let out = child.wait_with_output().expect("wait lsp");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"prpl-lsp\""));
    assert!(stdout.contains("\"id\":2"));
}
