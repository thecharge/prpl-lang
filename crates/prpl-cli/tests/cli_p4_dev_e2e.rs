//! E2E tests for Phase P4 CLI developer ecosystem commands (`Task 9.3`).

use prpl_test_support::ChildGuard;
use std::fs;
use std::io::Write;
use std::process::Command;
use tempfile::tempdir;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

#[test]
fn repl_evaluates_multiline_input_with_the_candidate_binary() {
    let mut cmd = Command::new(prpl_bin());
    cmd.arg("repl");
    let mut child = ChildGuard::spawn_with_stdin(&mut cmd).expect("spawn prpl repl");
    {
        let mut stdin = child.take_stdin().unwrap();
        writeln!(stdin, "let k = 7").unwrap();
        writeln!(stdin, "fn triple(v: int): int {{").unwrap();
        writeln!(stdin, "    return v * 3").unwrap();
        writeln!(stdin, "}}").unwrap();
        writeln!(stdin, "triple(k)").unwrap();
        writeln!(stdin, ":quit").unwrap();
    }
    let out = child.wait_with_output().expect("wait repl");
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "21");
}

#[test]
fn embedded_build_reports_the_missing_memory_capability_before_emitting_code() {
    let workspace = prpl_test_support::TempWorkspace::new("embedded_capability");
    let package = prpl_test_support::ManifestBuilder::new("demo_pkg", "1.0.0");
    workspace.write_manifest(&package.clone().supported_memory(&["tree"]));
    let source = workspace.write_file("main.prpl", "print(42)\n");
    let mut build = Command::new(prpl_bin());
    build
        .arg("build")
        .arg(source)
        .args(["--profile", "embedded", "--emit-c"]);
    let output = build.output().unwrap();
    assert_eq!(output.status.code(), Some(3));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("E049") && error.contains("package 'demo_pkg' does not support fixed_slab"),
        "{error}"
    );
    assert!(
        error.contains("Add \"fixed_slab\" to memory.supported in pkg.toml."),
        "{error}"
    );
    assert!(output.stdout.is_empty());
    workspace.write_manifest(&package.supported_memory(&["tree", "fixed_slab"]));
    let recovery = build.output().unwrap();
    assert!(
        recovery.status.success(),
        "{}",
        String::from_utf8_lossy(&recovery.stderr)
    );
    assert!(String::from_utf8_lossy(&recovery.stdout).contains("int32_t prpl_embedded_run(void)"));
}

#[test]
fn missing_source_reports_the_path_and_recovery_in_json() {
    let workspace = tempdir().unwrap();
    let source = workspace.path().join("missing.prpl");
    let output = Command::new(prpl_bin())
        .args(["check", "--json"])
        .arg(&source)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let diagnostics: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let issue = &diagnostics[0];
    assert_eq!(issue["code"], "E001");
    assert_eq!(issue["line"], 1);
    assert_eq!(issue["file"], source.to_str().unwrap());
    assert_eq!(
        issue["message"],
        format!("cannot read {}", source.display())
    );
    assert_eq!(issue["fix"], "Check that the file path exists.");
}

#[cfg(unix)]
#[test]
fn init_keeps_quotes_in_directory_names_as_manifest_data() {
    let workspace = tempdir().unwrap();
    let name = "quoted\"app";
    let app = workspace.path().join(name);
    let output = Command::new(prpl_bin())
        .arg("init")
        .arg(&app)
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = fs::read_to_string(app.join("pkg.toml")).unwrap();
    let manifest = prpl_pkg::parse_manifest(&text, "pkg.toml").unwrap();
    assert_eq!(manifest.package.unwrap().name, name);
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

#[path = "support/publish_fixture.rs"]
mod publish_fixture;
use publish_fixture::create_demo_package;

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
fn exported_contracts_do_not_disappear_before_the_solver() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("main.prpl");
    for (contract, code, expected) in [
        ("", 3, "E014"),
        ("true, true, true", 3, "E014"),
        ("x == 0, result == 1", 1, "FAILED @verify f #1"),
        ("x < 0 && x > 0, result == x", 1, "UNKNOWN @verify f #1"),
        ("x == 0, result == 0", 0, "PROVED @verify f #1"),
    ] {
        fs::write(
            &file,
            format!("@verify({contract})\nexport fn f(x: int): int {{ return x }}\n"),
        )
        .unwrap();
        let out = Command::new(prpl_bin())
            .arg("prove")
            .arg(&file)
            .output()
            .unwrap();
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.status.code(), Some(code), "{log}");
        assert!(log.contains(expected), "{log}");
    }
}

#[test]
fn custom_retry_changes_the_result_in_vm_and_c11() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("main.prpl");
    let source = "@decorator\nfn retry(f: fn(): int): fn(): int { return () => f() + 1 }\n@retry\nfn five(): int { return 5 }\nprint(five())\n";
    fs::write(&file, source).unwrap();
    for args in [&["--vm"][..], &["--backend", "c11"]] {
        let out = Command::new(prpl_bin())
            .args(["run", "--level", "2"])
            .args(args)
            .arg(&file)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "6");
    }
}

#[test]
fn check_and_build_reject_missing_or_changed_local_sources() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("pkg.toml"),
        prpl_test_support::minimal_manifest("local", "1.0.0"),
    )
    .unwrap();
    fs::write(root.join("main.prpl"), "print(7)\n").unwrap();
    let lib = root.join("lib");
    fs::create_dir(&lib).unwrap();
    let original = "export let count = 7\n";
    fs::write(lib.join("values.prpl"), original).unwrap();
    let digest = prpl_pkg::fetch::hash_tree_sha256(&lib).unwrap();
    let lock = format!(
        r#"[[package]]
identity = "lib"
source = {{ path = "lib" }}
tree_sha256 = "{digest}"
"#
    );
    fs::write(root.join(prpl_constants::LOCK_FILE), &lock).unwrap();
    let verify = |valid: bool| {
        for args in [
            &["check", "main.prpl"][..],
            &["build", "main.prpl", "--emit-c", "-o", "out.c"],
        ] {
            let out = Command::new(prpl_bin())
                .current_dir(root)
                .args(args)
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), valid, "{args:?} {log}");
            if !valid {
                assert!(log.contains("E033"), "{args:?} {log}");
                assert!(!root.join("out.c").exists());
            }
        }
        assert_eq!(
            fs::read_to_string(root.join(prpl_constants::LOCK_FILE)).unwrap(),
            lock
        );
    };
    fs::rename(&lib, root.join("absent")).unwrap();
    verify(false);
    fs::rename(root.join("absent"), &lib).unwrap();
    fs::write(lib.join("values.prpl"), "export let count = 8\n").unwrap();
    verify(false);
    fs::write(lib.join("values.prpl"), original).unwrap();
    verify(true);
}

#[test]
fn cli_lsp_stdio_roundtrip() {
    let dir = tempdir().unwrap();
    check_hover(dir.path());
    fs::create_dir(dir.path().join("docs")).unwrap();
    fs::write(dir.path().join("docs/kb.json"), "{bad json").unwrap();
    check_hover(dir.path());
}

fn check_hover(cwd: &std::path::Path) {
    let mut cmd = Command::new(prpl_bin());
    cmd.arg("lsp").current_dir(cwd);
    let mut child = ChildGuard::spawn_with_stdin(&mut cmd).expect("spawn prpl lsp");

    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let initialized = r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#;
    let open = r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"untitled:docs","languageId":"prpl","version":1,"text":"// Eytzinger"}}}"#;
    let hover = r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/hover","params":{"textDocument":{"uri":"untitled:docs"},"position":{"line":0,"character":4}}}"#;
    let shutdown = r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#;
    let exit = r#"{"jsonrpc":"2.0","method":"exit"}"#;

    let mut stdin = child.take_stdin().expect("stdin");
    for msg in [init, initialized, open, hover, shutdown, exit] {
        write!(stdin, "Content-Length: {}\r\n\r\n{}", msg.len(), msg).expect("write msg");
    }
    drop(stdin);

    let out = child.wait_with_output().expect("wait lsp");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("\"prpl-lsp\""));
    assert!(
        stdout.contains("Native Parallel Radix Sort and Eytzinger Search"),
        "{stdout}"
    );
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

#[test]
fn init_round_trips_a_quoted_directory_name() {
    let temp = tempdir().unwrap();
    for name in [
        "author's_app",
        #[cfg(unix)]
        "a\"quoted\"app",
    ] {
        let app = temp.path().join(name);
        let output = Command::new(prpl_bin())
            .arg("init")
            .arg(&app)
            .output()
            .unwrap();
        assert!(output.status.success());
        let manifest = prpl_pkg::manifest::load_manifest(&app).unwrap();
        assert_eq!(manifest.package.unwrap().name, name);
    }
}

#[test]
fn init_preserves_existing_files_until_force_is_requested() {
    let temp = tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("greeting.prpl"), "existing code").unwrap();
    let mut init = Command::new(prpl_bin());
    init.arg("init").arg(root);
    assert!(!init.output().unwrap().status.success());
    assert!(!root.join("pkg.toml").exists());
    assert_eq!(
        fs::read_to_string(root.join("greeting.prpl")).unwrap(),
        "existing code"
    );
    assert!(init.arg("--force").output().unwrap().status.success());
    assert!(root.join("main_test.prpl").is_file());
}

#[cfg(unix)]
#[test]
fn init_rejects_a_link_even_with_force() {
    let temp = tempdir().unwrap();
    let app = temp.path().join("app");
    let existing = temp.path().join("retained");
    fs::create_dir(&app).unwrap();
    fs::write(&existing, "retained").unwrap();
    std::os::unix::fs::symlink(&existing, app.join("main.prpl")).unwrap();
    let mut init = Command::new(prpl_bin());
    init.args(["init", "--force"]).arg(&app);
    assert!(!init.output().unwrap().status.success());
    assert_eq!(fs::read_to_string(existing).unwrap(), "retained");
    assert!(!app.join("pkg.toml").exists());
    fs::remove_file(app.join("main.prpl")).unwrap();
    assert!(init.output().unwrap().status.success());
}

#[test]
fn starter_test_detects_a_change_in_the_application_greeting() {
    let temp = tempdir().unwrap();
    let app = temp.path();
    let init = Command::new(prpl_bin())
        .arg("init")
        .arg(app)
        .output()
        .unwrap();
    assert!(init.status.success());
    let implementation = app.join("greeting.prpl");
    let original = fs::read_to_string(&implementation).unwrap();
    for (source, success) in [
        (original.replace("Hello,", "Goodbye,"), false),
        (original, true),
    ] {
        fs::write(&implementation, source).unwrap();
        let run = Command::new(prpl_bin())
            .args(["test", "--vm"])
            .arg(app.join("main_test.prpl"))
            .output()
            .unwrap();
        assert_eq!(run.status.success(), success, "{run:?}");
    }
}

fn publish_command(pkg: &std::path::Path, registry: &std::path::Path) -> Command {
    let mut cmd = Command::new(prpl_bin());
    cmd.arg("publish")
        .arg(pkg)
        .arg("--registry")
        .arg(registry)
        .args(["--branch", "main"])
        .env_remove(prpl_constants::env::SIGNING_KEY);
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
    publish.env(prpl_constants::env::SIGNING_KEY, "local-test-only");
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

#[test]
fn package_discovery_propagates_sibling_failures_and_recovers() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    fs::write(
        root.join("pkg.toml"),
        prpl_test_support::minimal_manifest("discovery", "1.0.0"),
    )
    .unwrap();
    fs::write(root.join("main.prpl"), "test `entry` { assert(true) }").unwrap();
    fs::write(
        root.join("other_test.prpl"),
        "test `isolated` { assert(false) }",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(prpl_bin())
            .current_dir(root)
            .arg("test")
            .args(args)
            .arg("main.prpl")
            .output()
            .unwrap();
        let log = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), log)
    };
    let sibling = root.join("side.prpl");
    for expected in [false, true] {
        fs::write(&sibling, format!("test `side` {{ assert({expected}) }}")).unwrap();
        for args in [&["--vm"][..], &[]] {
            let (success, log) = run(args);
            assert_eq!(success, expected, "{log}");
            assert!(
                log.contains("PASS entry") && !log.contains("isolated"),
                "{log}"
            );
            assert!(
                log.contains(if expected { "PASS side" } else { "FAIL side" }),
                "{log}"
            );
        }
    }
    fs::write(
        &sibling,
        r"use `std/testing`
@integration
test `side` { testing.snapshot(12) }",
    )
    .unwrap();
    let (success, log) = run(&["--tier", "unit"]);
    assert!(
        success && log.contains("PASS entry") && !log.contains("PASS side"),
        "{log}"
    );
    for mode in ["--update", "--ci"] {
        let (success, log) = run(&[mode]);
        assert!(success && log.contains("PASS side"), "{log}");
    }
    fs::rename(&sibling, root.join("renamed.prpl")).unwrap();
    let (success, log) = run(&["--ci"]);
    assert!(!success && log.contains("FAIL side"), "{log}");
}
