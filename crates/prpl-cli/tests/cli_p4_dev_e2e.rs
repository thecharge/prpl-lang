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

#[test]
fn task_17_4_learn_snippets_parse_help_grouped_completions_and_man() {
    // 1. Every `prpl learn <topic>` snippet must parse with zero errors (no illegal semicolons!)
    for topic in ["basics", "errors", "parallel", "memory", "proofs"] {
        let out = Command::new(prpl_bin())
            .args(["learn", topic])
            .output()
            .expect("prpl learn");
        assert!(out.status.success(), "learn {topic} failed");
        let text = String::from_utf8_lossy(&out.stdout);
        let code: String = text
            .lines()
            .skip(1)
            .map(|l| l.strip_prefix("  ").unwrap_or(l))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let parsed = prpl_syntax::parse(&code, &format!("learn_{topic}.prpl"));
        assert!(
            parsed.diags.is_empty(),
            "learn `{topic}` snippet failed to parse:\n{code}\ndiags={:?}",
            parsed.diags
        );
    }

    // 2. Grouped `--help`, complete `completions`, and complete `help --man` share one command table
    let help = Command::new(prpl_bin()).arg("--help").output().unwrap();
    let help_s = String::from_utf8_lossy(&help.stdout);
    assert!(
        help_s.contains("Develop:")
            && help_s.contains("Verify:")
            && help_s.contains("Package & Tooling:")
    );

    let comp = Command::new(prpl_bin())
        .args(["completions", "bash"])
        .output()
        .unwrap();
    let comp_s = String::from_utf8_lossy(&comp.stdout);
    let man = Command::new(prpl_bin())
        .args(["help", "--man"])
        .output()
        .unwrap();
    let man_s = String::from_utf8_lossy(&man.stdout);
    for cmd in [
        "init",
        "run",
        "build",
        "check",
        "fix",
        "fmt",
        "ast",
        "sec",
        "shake",
        "test",
        "prove",
        "mutate",
        "doc",
        "lock",
        "version",
        "profile",
        "sig",
        "learn",
        "publish",
        "lsp",
        "repl",
        "resume",
        "completions",
        "help",
    ] {
        assert!(help_s.contains(cmd), "--help missing `{cmd}`");
        assert!(comp_s.contains(cmd), "completions missing `{cmd}`");
        assert!(man_s.contains(cmd), "man page missing `{cmd}`");
    }
}

#[test]
fn task_17_4_prpl_init_and_diagnostic_prose() {
    let tmp = tempdir().unwrap();
    let app_dir = tmp.path().join("hello_app");
    let init = Command::new(prpl_bin())
        .args(["init", app_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(init.status.success(), "prpl init failed");
    assert!(app_dir.join("pkg.toml").exists());
    assert!(app_dir.join("main.prpl").exists());
    assert!(app_dir.join("main_test.prpl").exists());

    let run = Command::new(prpl_bin())
        .args(["run", "--vm", app_dir.join("main.prpl").to_str().unwrap()])
        .output()
        .unwrap();
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "Hello, PRPL!\n");

    let test = Command::new(prpl_bin())
        .args([
            "test",
            "--vm",
            app_dir.join("main_test.prpl").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        test.status.success(),
        "prpl test on init project failed: {} {}",
        String::from_utf8_lossy(&test.stdout),
        String::from_utf8_lossy(&test.stderr)
    );

    // Diagnostic prose includes expected/actual types & F003 index/length
    let oob = tmp.path().join("oob.prpl");
    fs::write(&oob, "let xs = [1, 2]\nprint(xs[5])\n").unwrap();
    let oob_out = Command::new(prpl_bin())
        .args(["run", "--vm", oob.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(oob_out.status.code(), Some(2));
    let oob_err = String::from_utf8_lossy(&oob_out.stderr);
    assert!(
        oob_err.contains("index 5 out of bounds for length 2"),
        "got: {oob_err}"
    );
}

fn publish_command(pkg: &std::path::Path, registry: &std::path::Path) -> Command {
    let mut cmd = Command::new(prpl_bin());
    cmd.arg("publish")
        .arg(pkg)
        .arg("--registry")
        .arg(registry)
        .args(["--branch", "main"])
        .env_remove("PRPL_SIGNING_KEY");
    cmd
}

#[test]
fn cli_publish_filters_files_and_installs_only_complete_versions() {
    use sha2::{Digest, Sha256};
    let tmp = tempdir().unwrap();
    let pkg = tmp.path().join("demo_pkg");
    let reg = tmp.path().join("registry");
    let manifest = create_demo_package(&pkg).replace("1.0.0", "0.1.0");
    fs::write(pkg.join("pkg.toml"), &manifest).unwrap();
    for file in [
        "hello",
        ".gitignore",
        ".env",
        "private.key",
        "notes.txt",
        "LICENSE",
    ] {
        fs::write(pkg.join(file), "fixture").unwrap();
    }
    let mut publish = publish_command(&pkg, &reg);
    publish.arg("--require-signature");
    assert!(!publish.output().unwrap().status.success());
    assert!(!reg.exists());
    publish.env("PRPL_SIGNING_KEY", "local-test-only");
    let output = publish.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let version = reg.join("demo_pkg/0.1.0");
    let archive = version.join("artifact.tar.gz");
    let original = fs::read(&archive).unwrap();
    let signature: serde_json::Value =
        serde_json::from_slice(&fs::read(version.join("signature.json")).unwrap()).unwrap();
    assert_eq!(signature["algorithm"], "hmac-sha256");
    assert_eq!(
        signature["archive_sha256"],
        format!("{:x}", Sha256::digest(&original))
    );
    let files = archive_files(&archive);
    assert_eq!(
        files,
        ["./LICENSE", "./lib.prpl", "./lib_test.prpl", "./pkg.toml"]
    );
    let src = pkg.join("lib.prpl");
    fs::write(
        &src,
        fs::read_to_string(&src).unwrap().replace("* 2", "* 3"),
    )
    .unwrap();
    assert!(!publish.output().unwrap().status.success());
    assert_eq!(fs::read(archive).unwrap(), original);
    let next = manifest.replace("0.1.0", "0.1.1").replace(
        "[memory]",
        "include = [\"lib.prpl\", \"notes.txt\", \"LICENSE\"]\nexclude = [\"LICENSE\"]\n[memory]",
    );
    fs::write(pkg.join("pkg.toml"), next).unwrap();
    assert!(publish.output().unwrap().status.success());
    let selected = archive_files(&reg.join("demo_pkg/0.1.1/artifact.tar.gz"));
    assert_eq!(selected, ["./lib.prpl", "./notes.txt", "./pkg.toml"]);
}

fn archive_files(archive: &std::path::Path) -> Vec<String> {
    let listing = Command::new("tar")
        .arg("-tzf")
        .arg(archive)
        .output()
        .unwrap();
    assert!(listing.status.success());
    let mut files: Vec<_> = String::from_utf8(listing.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    files.sort();
    files
}

#[test]
fn cli_publish_rejects_unsafe_selections_and_archiver_failure() {
    let tmp = tempdir().unwrap();
    let pkg = tmp.path().join("demo_pkg");
    let reg = tmp.path().join("registry");
    let manifest = create_demo_package(&pkg);
    fs::write(tmp.path().join("outside.txt"), "fixture").unwrap();
    fs::write(pkg.join("binary.txt"), [0, 1, 2]).unwrap();
    fs::write(pkg.join("secret.key"), "fixture").unwrap();
    fs::write(pkg.join(".hidden.md"), "fixture").unwrap();
    fs::create_dir(pkg.join("nested")).unwrap();
    fs::write(pkg.join("nested/extra.txt"), "fixture").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("../outside.txt", pkg.join("link.txt")).unwrap();
    for file in [
        "binary.txt",
        "secret.key",
        ".hidden.md",
        "nested/extra.txt",
        "../outside.txt",
        "link.txt",
    ] {
        let selection = format!("include = [\"lib.prpl\", \"{file}\"]\n[memory]");
        fs::write(
            pkg.join("pkg.toml"),
            manifest.replace("[memory]", &selection),
        )
        .unwrap();
        let out = publish_command(&pkg, &reg).output().unwrap();
        assert!(!out.status.success(), "{file}");
        assert!(!reg.join("demo_pkg/1.0.0").exists());
    }
    fs::write(pkg.join("pkg.toml"), manifest).unwrap();
    let out = publish_command(&pkg, &reg)
        .env("PATH", tmp.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!reg.join("demo_pkg/1.0.0").exists());
    assert!(
        Command::new("git")
            .args(["init", "-q"])
            .arg(&pkg)
            .status()
            .unwrap()
            .success()
    );
    fs::write(pkg.join(".gitignore"), "lib.prpl\n").unwrap();
    let ignored = publish_command(&pkg, &reg)
        .arg("--allow-dirty")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&ignored.stderr).contains("ignored package file"));
    fs::write(pkg.join(".gitignore"), "private.key\n").unwrap();
    let clean = publish_command(&pkg, &reg)
        .arg("--allow-dirty")
        .output()
        .unwrap();
    assert!(
        clean.status.success(),
        "{}",
        String::from_utf8_lossy(&clean.stderr)
    );
}
