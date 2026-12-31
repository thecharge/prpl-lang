//! Assert profile decisions and their per-command `SQLite` outcomes in isolated packages.
use prpl_test_support::{ManifestBuilder, TempWorkspace};
use std::process::Command;

fn run(work: &TempWorkspace, args: &[&str], bypass: bool, code: i32) -> std::process::Output {
    let output = Command::new(env!("CARGO_BIN_EXE_prpl"))
        .current_dir(work.path())
        .env(prpl_constants::CACHE_DIR_ENV, work.path().join("cache"))
        .env(
            prpl_constants::env::NO_CACHE,
            if bypass { "1" } else { "0" },
        )
        .args(args)
        .arg("main.prpl")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
    output
}

fn assert_pass(work: &TempWorkspace, db: &str, pass: &str, status: &str, samples: u32) {
    let query = r#"
from pathlib import Path
import sqlite3, sys
db, name, status, count = sys.argv[1:]
assert Path(db).is_file(), db
with sqlite3.connect(Path(db).resolve().as_uri() + '?mode=ro', uri=True) as conn:
    if name == 'emit_c11' or (name, status) == ('check', 'ok'):
        assert conn.execute("SELECT COUNT(*) FROM nodes WHERE key=?", (b'idx:decl_raw',)).fetchone() == (1,)
    rows = conn.execute("""
        SELECT s.key, e.samples, e.total_ns
        FROM edges e
        JOIN incidence i ON e.id=i.edge_id AND i.position=1
        JOIN nodes p ON p.id=i.node_id
        JOIN incidence j ON e.id=j.edge_id AND j.position=4
        JOIN nodes s ON s.id=j.node_id
        WHERE p.key=?
    """, (b'pass:' + name.encode(),)).fetchall()
assert len(rows) == 1, (name, rows)
state, samples, elapsed = rows[0]
assert (state, samples) == (b'status:' + status.encode(), int(count)), (name, rows)
assert elapsed > 0, (name, rows)
if name in ('emit_c11', 'parse_check_lower', 'compile_backend'):
    assert elapsed % 1000 == 0, (name, rows)
"#;
    let output = Command::new("python3")
        .current_dir(work.path())
        .args(["-B", "-c", query, db, pass, status])
        .arg(samples.to_string())
        .output()
        .unwrap();
    assert!(output.status.success(), "{pass}: {output:?}");
}

#[test]
fn check_profiling_is_opt_in_and_explicit_paths_survive_cache_bypass() {
    let work = TempWorkspace::new("check-profile");
    work.write_prpl("main.prpl", "fn main() { print(42) }\n");
    let default = "cache/hypergraph.sqlite";
    run(&work, &["check"], false, 0);
    assert!(!work.path().join(default).exists());
    run(&work, &["check", "--profile-graph"], true, 0);
    assert!(!work.path().join(default).exists());
    run(&work, &["check", "--profile-graph"], false, 0);
    assert_pass(&work, default, "check", "ok", 1);
    work.write_prpl("main.prpl", "fn broken(");
    run(&work, &["check", "--profile-graph=failed.sqlite"], true, 3);
    assert_pass(&work, "failed.sqlite", "check", "error", 1);
    assert_pass(&work, default, "check", "ok", 1);
}

#[test]
fn build_profiles_report_emission_and_backend_failures() {
    let work = TempWorkspace::new("build-profile");
    work.write_prpl("main.prpl", "fn main() { print(42) }\n");
    run(
        &work,
        &[
            "build",
            "--emit-c",
            "--profile-graph=c.sqlite",
            "-o",
            "out.c",
        ],
        true,
        0,
    );
    assert!(work.path().join("out.c").metadata().unwrap().len() > 0);
    assert_pass(&work, "c.sqlite", "emit_c11", "OK", 1);

    // All three drivers must preserve a regular file blocking the output directory.
    work.write_file("blocked", "sentinel");
    for (flags, code) in [
        (&["--emit-c"][..], "emit"),
        (&["--target", "linux"], "cross"),
    ] {
        let db = format!("{code}.sqlite");
        let flag = format!("--profile-graph={db}");
        let mut args = vec!["build", &flag, "-o", "blocked/out"];
        args.extend_from_slice(flags);
        run(&work, &args, true, 3);
        assert_pass(&work, &db, "parse_check_lower", "OK", 1);
    }
    work.write_prpl(
        "main.prpl",
        include_str!("../../../examples/27_gpu_multi_kernel.prpl"),
    );
    for (db, output, code, state) in [
        ("ok.sqlite", "shader.wgsl", 0, "OK"),
        ("fail.sqlite", "blocked/shader.wgsl", 3, "ERROR"),
    ] {
        let flag = format!("--profile-graph={db}");
        run(
            &work,
            &[
                "build",
                "--level",
                "3",
                "--backend",
                "gpu",
                "--gpu-format",
                "wgsl",
                &flag,
                "-o",
                output,
            ],
            true,
            code,
        );
        assert_pass(&work, db, "compile_backend", state, 1);
    }
    assert_eq!(
        std::fs::read(work.path().join("blocked")).unwrap(),
        b"sentinel"
    );
}

#[test]
fn suite_profiles_distinguish_failures_from_policy_diagnostics() {
    let work = TempWorkspace::new("test-profile");
    let good = "test `one` { assert(true) }\ntest `two` { assert(1 == 1) }\n";
    work.write_prpl("main.prpl", good);
    run(
        &work,
        &["test", "--vm", "--profile-graph=vm.sqlite"],
        true,
        0,
    );
    assert_pass(&work, "vm.sqlite", "test_vm", "ok", 2);
    // Zero-test invocations fail closed (Task 1.38) while still recording the suite invocation.
    run(
        &work,
        &[
            "test",
            "--tier",
            "integration",
            "--profile-graph=tier.sqlite",
        ],
        true,
        1,
    );
    assert_pass(&work, "tier.sqlite", "test_native", "ok", 1);
    work.write_prpl("main.prpl", &good.replace("assert(true)", "assert(false)"));
    run(
        &work,
        &["test", "--vm", "--profile-graph=fail.sqlite"],
        true,
        1,
    );
    assert_pass(&work, "fail.sqlite", "test_vm", "error", 2);
    work.write_manifest(
        &ManifestBuilder::new("example", "0.1.0")
            .level(2)
            .raw_section("[compliance]\nmin_coverage = 100"),
    );
    work.write_prpl(
        "main.prpl",
        &format!("fn missed(): int {{ return 42 }}\n{good}"),
    );
    let result = run(
        &work,
        &["test", "--vm", "--profile-graph=coverage.sqlite"],
        true,
        3,
    );
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("E040"),
        "{result:?}"
    );
    assert!(
        String::from_utf8_lossy(&result.stdout).contains("2 passed, 0 failed"),
        "{result:?}"
    );
    assert_pass(&work, "coverage.sqlite", "test_vm", "error", 2);
}
