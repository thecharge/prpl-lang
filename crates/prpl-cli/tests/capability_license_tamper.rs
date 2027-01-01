//! Integration tests for Bugs #4, #5, and #6:
//! - parent-restricted capability diagnostics (`<app> does not allow <cap>, and <dep> needs it`)
//! - bare and major-qualified `[licenses.exceptions]` matching plus unmatched exception warnings
//! - `prpl.lock` tamper verification (`E033`) running before `E002` unresolved-package fallback.

use prpl_pkg::{Capabilities, LockedPackage, LockedSource, Lockfile, MemoryContract};
use prpl_test_support::ManifestBuilder;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, content).expect("write file");
}

#[test]
fn parent_restricted_capability_reports_app_and_dep_names() {
    let tmp = TempDir::new().expect("temp dir");
    let dep_dir = tmp.path().join("dep");
    let app_dir = tmp.path().join("app");

    let dep_manifest = ManifestBuilder::new("dep", "1.0.0")
        .raw_section("[capabilities]\nnet = true")
        .build_toml();
    write_file(&dep_dir.join("pkg.toml"), &dep_manifest);
    write_file(
        &dep_dir.join("lib.prpl"),
        &["use `std/http`", "export fn ping(): int { return 1 }"].join("\n"),
    );

    let app_manifest = ManifestBuilder::new("app", "1.0.0")
        .dep_path("dep", "../dep")
        .raw_section("[capabilities]\nnet = false")
        .build_toml();
    write_file(&app_dir.join("pkg.toml"), &app_manifest);
    write_file(
        &app_dir.join("main.prpl"),
        &["use `dep`", "print(dep.ping())"].join("\n"),
    );

    let out = Command::new(prpl_bin())
        .args(["check", &app_dir.join("main.prpl").display().to_string()])
        .output()
        .expect("run prpl check");
    assert!(!out.status.success(), "check must fail on restricted net");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("E015"),
        "expected E015 diagnostic, got:\n{stderr}"
    );
    assert!(
        stderr.contains("app does not allow net, and dep needs it"),
        "expected parent-restricted message, got:\n{stderr}"
    );
}

#[test]
fn license_exception_matches_bare_name_and_warns_on_unmatched() {
    let tmp = TempDir::new().expect("temp dir");
    let song_dir = tmp.path().join("song");
    let app_dir = tmp.path().join("app");

    let song_manifest = ManifestBuilder::new("song", "1.0.0")
        .build_toml()
        .replace("license = \"MIT\"", "license = \"Apache-2.0\"");
    write_file(&song_dir.join("pkg.toml"), &song_manifest);
    write_file(
        &song_dir.join("lib.prpl"),
        "export fn tempo(): int { return 120 }\n",
    );

    let app_manifest = ManifestBuilder::new("app", "1.0.0")
        .dep_path("song", "../song")
        .raw_section(
            "[licenses]\nallow = [\"MIT\"]\n\n\
             [[licenses.exceptions]]\npackage = \"song\"\nlicense = \"Apache-2.0\"\n\
             reason = \"Approved for audio playback.\"\n\n\
             [[licenses.exceptions]]\npackage = \"ghost\"\nlicense = \"BSD-3-Clause\"\n\
             reason = \"Unused stale exception entry.\"",
        )
        .build_toml();
    write_file(&app_dir.join("pkg.toml"), &app_manifest);
    write_file(
        &app_dir.join("main.prpl"),
        &["use `song`", "print(song.tempo())"].join("\n"),
    );

    let main_path = app_dir.join("main.prpl");
    let parsed = prpl_syntax::parse(
        &fs::read_to_string(&main_path).expect("read main"),
        &main_path.display().to_string(),
    );
    let diags = prpl_pkg::check_package_graph(&main_path, &parsed.program);
    assert!(
        !diags.iter().any(|d| d.code == prpl_diag::code::E052),
        "bare exception name 'song' must match song@1 without E052: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.severity == prpl_diag::Severity::Warning && d.message.contains("ghost")),
        "unmatched exception 'ghost' must emit a warning: {diags:?}"
    );
}

#[test]
fn tampered_lockfile_reports_e033_before_e002_in_prpl_run() {
    let tmp = TempDir::new().expect("temp dir");
    let app_dir = tmp.path().join("app");
    let dep_dir = tmp.path().join("dep");

    write_file(
        &dep_dir.join("pkg.toml"),
        &ManifestBuilder::new("dep", "1.0.0").build_toml(),
    );
    write_file(
        &dep_dir.join("lib.prpl"),
        "export fn answer(): int { return 42 }\n",
    );

    let app_manifest = ManifestBuilder::new("app", "1.0.0")
        .dep_path("dep", "../dep")
        .build_toml();
    write_file(&app_dir.join("pkg.toml"), &app_manifest);
    write_file(
        &app_dir.join("main.prpl"),
        &["use `dep`", "use `missing_pkg`", "print(dep.answer())"].join("\n"),
    );

    let lock = Lockfile {
        lockfile_version: 1,
        prpl_toolchain: "0.8".to_owned(),
        root: Vec::new(),
        package: vec![LockedPackage {
            identity: "dep@1".to_owned(),
            version: "1.0.0".to_owned(),
            owner: None,
            license: Some("MIT".to_owned()),
            frozen: false,
            freeze_reason: None,
            source: LockedSource {
                path: Some("../dep".to_owned()),
                ..LockedSource::default()
            },
            tree_sha256: "0".repeat(64),
            artifact_sha256: "0".repeat(64),
            provenance: None,
            capabilities: Capabilities::default(),
            memory_contract: MemoryContract::default(),
            deps: Vec::new(),
        }],
    };
    write_file(
        &app_dir.join(prpl_constants::LOCK_FILE),
        &lock.to_canonical_toml().expect("serialize lockfile"),
    );

    let out = Command::new(prpl_bin())
        .args([
            "run",
            "--vm",
            &app_dir.join("main.prpl").display().to_string(),
        ])
        .output()
        .expect("run prpl run --vm");
    assert!(!out.status.success(), "tampered lockfile must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("E033"),
        "expected E033 before E002, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("E002"),
        "E033 must short-circuit before E002 unresolved fallback, got:\n{stderr}"
    );
}
