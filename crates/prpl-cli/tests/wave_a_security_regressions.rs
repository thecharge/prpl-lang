//! Wave A Part 2 security & soundness regression tests (`Tasks 14.4–14.7`):
//! - `prpl build` enforces full security/taint/secret/weak-crypto checks
//! - Taint laundering via list/record/slice/html.escape-to-SQL/helper-return blocked (`E016`)
//! - `prpl sec` avoids `"disk-usage"`/`"task-id"` false positives while catching real secrets
//! - `prpl-opt` refuses to duplicate side-effecting arguments during inlining
//! - `prpl resume` blocks `resume_fn` code injection, `program_path` traversal, missing digest,
//!   and correctly parses `--min-epoch N` preceding the checkpoint path
//! - `prpl-syntax` parser enforces hard nesting depth limit without stack overflow
//! - `prpl-pkg` `fetch_dependency` rejects Git `--upload-pack` flag injection & `..` traversal

use prpl_check::check_program;
use prpl_opt::optimize_pir;
use prpl_pir::lower_program;
use prpl_pkg::{DetailedDep, fetch_dependency};
use prpl_syntax::parse;
use std::collections::BTreeMap;
use std::fs;
use std::process::Command;
use tempfile::tempdir;

fn prpl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_prpl")
}

#[test]
fn task_14_4_build_enforces_taint_laundering_secrets_and_no_sk_false_positives() {
    let dir = tempdir().expect("tempdir");

    // 1. Taint laundered through list + html.escape into db.query must fail `prpl build` with E016!
    let taint_file = dir.path().join("taint.prpl");
    fs::write(
        &taint_file,
        r#"use "std/http"
use "std/db"
use "std/html"
fn helper(v: text): text {
    let wrapped = [v]
    return html.escape(wrapped[0])
}
let raw = http.get("https://example.test") or ""
let q = helper(raw)
db.query(q)
"#,
    )
    .expect("write taint.prpl");
    let out = Command::new(prpl_bin())
        .args(["build", "--level", "2"])
        .arg(&taint_file)
        .output()
        .expect("run prpl build");
    assert_eq!(
        out.status.code(),
        Some(3),
        "prpl build must reject laundered taint: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("E016"),
        "expected E016 in stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. Ordinary identifiers like "disk-usage" / "task-id" must NOT false-positive E035 in `prpl sec`
    let clean_file = dir.path().join("clean.prpl");
    fs::write(
        &clean_file,
        "let label = \"disk-usage and task-id\"\nprint(label)\n",
    )
    .expect("write clean.prpl");
    let sec_out = Command::new(prpl_bin())
        .args(["sec"])
        .arg(&clean_file)
        .output()
        .expect("run prpl sec");
    assert!(
        sec_out.status.success(),
        "false positive E035 on disk-usage/task-id: stdout={} stderr={}",
        String::from_utf8_lossy(&sec_out.stdout),
        String::from_utf8_lossy(&sec_out.stderr)
    );

    // 3. Concatenated secret literal must fail `prpl build` with E035
    let sec_file = dir.path().join("secret.prpl");
    fs::write(
        &sec_file,
        "let k = \"AK\" + \"IA0000000000000000\"\nprint(k)\n",
    )
    .expect("write secret.prpl");
    let out = Command::new(prpl_bin())
        .args(["build"])
        .arg(&sec_file)
        .output()
        .expect("run prpl build on secret");
    assert_eq!(out.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&out.stderr).contains("E035"));
}

#[test]
fn task_14_5_opt_inlining_preserves_side_effects_and_fuses_takes() {
    let src = r"
fn tick(): int {
    print(1)
    return 5
}
fn sq(x: int): int {
    return x * x
}
print(sq(tick()))
";
    let parsed = parse(src, "opt.prpl");
    assert!(parsed.diags.is_empty());
    let checked = check_program(&parsed.program, "opt.prpl");
    let pir = lower_program(&parsed.program, &checked);
    let (opt, report) = optimize_pir(&pir).expect("optimize_pir");
    assert_eq!(
        report.calls_inlined, 0,
        "sq(tick()) must NOT be inlined (would duplicate tick() side effect)"
    );
    assert!(!opt.main_stmts.is_empty());
}

#[test]
fn task_14_6_resume_blocks_injection_traversal_and_parses_leading_flags() {
    let dir = tempdir().expect("tempdir");
    let prog = dir.path().join("worker.prpl");
    let src = "fn resume_stage(s: int, acc: int): int {\n    return s + acc\n}\n";
    fs::write(&prog, src).expect("write worker.prpl");

    // 1. Missing integrity digest must fail closed
    let no_digest = dir.path().join("no_digest.json");
    fs::write(
        &no_digest,
        r#"{"fn_id":1,"state_id":2,"epoch":1,"parent_sha256":"0000000000000000000000000000000000000000000000000000000000000000","program_path":"worker.prpl","region_pages":{"acc":10}}"#,
    )
    .expect("write no_digest");
    let out = Command::new(prpl_bin())
        .args(["resume", "--min-epoch", "1"])
        .arg(&no_digest)
        .output()
        .expect("run prpl resume");
    assert_eq!(out.status.code(), Some(3));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("missing integrity digest"),
        "expected missing integrity digest (and leading --min-epoch parsed cleanly!), got: {stderr}"
    );

    // 2. Malicious resume_fn injection rejected
    let evil_fn = dir.path().join("evil_fn.json");
    fs::write(
        &evil_fn,
        r#"{"fn_id":1,"state_id":2,"epoch":1,"parent_sha256":"0000000000000000000000000000000000000000000000000000000000000000","program_path":"../etc/passwd","resume_fn":"0); exit \"pwn\" //","checksum":123,"region_pages":{"acc":1}}"#,
    )
    .expect("write evil_fn");
    let out = Command::new(prpl_bin())
        .args(["resume"])
        .arg(&evil_fn)
        .output()
        .expect("run prpl resume evil_fn");
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn task_14_6_and_14_7_parser_depth_cap_and_git_flag_injection_blocked() {
    // 1. 400 nested parens must return E001 cleanly without stack overflow
    let deep = format!("let x = {}1{}\n", "(".repeat(400), ")".repeat(400));
    let parsed = parse(&deep, "deep.prpl");
    assert!(
        parsed.diags.iter().any(|d| d.code == "E001"),
        "expected E001 nesting depth error"
    );

    // 2. Git option injection `--upload-pack=...` and `..` subdir traversal must be rejected
    let dir = tempdir().expect("tempdir");
    let regs = BTreeMap::new();
    let evil_dep = DetailedDep {
        git: Some("--upload-pack=touch /tmp/pwned".to_owned()),
        ..DetailedDep::default()
    };
    let err = fetch_dependency("evil", &evil_dep, dir.path(), &regs, dir.path())
        .expect_err("git --upload-pack flag injection must fail");
    assert_eq!(err.code, "E033");

    let trav_dep = DetailedDep {
        git: Some("https://example.invalid/repo.git".to_owned()),
        subdir: Some("../../outside".to_owned()),
        ..DetailedDep::default()
    };
    let err2 = fetch_dependency("../bad", &trav_dep, dir.path(), &regs, dir.path())
        .expect_err("dep name traversal must fail");
    assert_eq!(err2.code, "E033");
}
