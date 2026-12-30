//! Integration tests for `prpl test --cached` hypergraph test receipt caching.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;

const CACHED_BANNER: &str = "PASS (cached in hypergraph, 0 ms)";
const CACHE_REL_DB: &str = ".prpl/hypergraph.sqlite";

fn prpl_bin() -> PathBuf {
    std::env::var_os(prpl_constants::env::BIN)
        .map_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_prpl")), PathBuf::from)
}

fn passing_prpl_test() -> String {
    [
        "@unit",
        "test `adds_two_numbers` {",
        "    assert(2 + 2 == 4)",
        "}",
        "",
    ]
    .join("\n")
}

fn failing_prpl_test() -> String {
    [
        "@unit",
        "test `adds_two_numbers` {",
        "    assert(false)",
        "}",
        "",
    ]
    .join("\n")
}

fn run_prpl(args: &[&str], path: &Path, extra_env: &[(&str, &str)]) -> (Output, u128) {
    let mut cmd = Command::new(prpl_bin());
    cmd.args(args)
        .arg(path)
        .env_remove(prpl_constants::env::NO_CACHE);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    let started = Instant::now();
    let out = cmd.output().expect("invoke prpl binary");
    (out, started.elapsed().as_millis())
}

#[test]
fn cold_vm_run_populates_hypergraph_and_warm_rerun_hits_cache() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let test_file = dir.path().join("math_test.prpl");
    fs::write(&test_file, passing_prpl_test()).expect("write passing test");

    let (cold, cold_ms) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    let cold_stdout = String::from_utf8_lossy(&cold.stdout);
    let cold_stderr = String::from_utf8_lossy(&cold.stderr);
    assert!(
        cold.status.success(),
        "cold vm run failed: stdout={cold_stdout} stderr={cold_stderr}"
    );
    assert!(
        !cold_stdout.contains(CACHED_BANNER),
        "cold run must execute tests, got: {cold_stdout}"
    );

    let db_path = dir.path().join(CACHE_REL_DB);
    assert!(
        db_path.is_file(),
        "expected hypergraph cache db at {}",
        db_path.display()
    );

    let (warm, warm_ms) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    let warm_stdout = String::from_utf8_lossy(&warm.stdout);
    assert!(warm.status.success(), "warm vm run failed");
    assert!(
        warm_stdout.contains(CACHED_BANNER),
        "expected cached banner on warm run, got: {warm_stdout}"
    );

    let (warm_json, _) = run_prpl(&["test", "--cached", "--vm", "--json"], &test_file, &[]);
    assert!(warm_json.status.success(), "warm json run failed");
    let parsed: serde_json::Value =
        serde_json::from_slice(&warm_json.stdout).expect("parse cached json output");
    assert_eq!(parsed["cached"], serde_json::Value::Bool(true));
    assert_eq!(parsed["passed"], serde_json::Value::Bool(true));
    assert_eq!(parsed["elapsed_ms"], serde_json::json!(0));

    eprintln!("[vm cache timing] cold={cold_ms}ms warm={warm_ms}ms");
}

#[test]
fn editing_source_to_failing_assert_invalidates_cache_and_never_caches_failure() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let test_file = dir.path().join("invalidate_test.prpl");
    fs::write(&test_file, passing_prpl_test()).expect("write passing test");

    let (cold, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(cold.status.success(), "initial passing run must succeed");

    let (warm, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(warm.status.success());
    assert!(String::from_utf8_lossy(&warm.stdout).contains(CACHED_BANNER));

    fs::write(&test_file, failing_prpl_test()).expect("write failing test");

    let (fail_first, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(
        !fail_first.status.success(),
        "edited failing test must return non-zero exit code"
    );
    assert!(
        !String::from_utf8_lossy(&fail_first.stdout).contains(CACHED_BANNER),
        "failing test must not report cache hit"
    );

    let (fail_second, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(
        !fail_second.status.success(),
        "failed run must never be cached"
    );
    assert!(
        !String::from_utf8_lossy(&fail_second.stdout).contains(CACHED_BANNER),
        "re-running failed test must not hit cache"
    );
}

#[test]
fn vm_and_native_c11_backends_use_distinct_cache_keys() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let test_file = dir.path().join("backend_isolation_test.prpl");
    fs::write(&test_file, passing_prpl_test()).expect("write passing test");

    let (vm_cold, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(vm_cold.status.success(), "vm cold run must succeed");

    let (vm_warm, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(vm_warm.status.success());
    assert!(String::from_utf8_lossy(&vm_warm.stdout).contains(CACHED_BANNER));

    let (native_cold, native_cold_ms) = run_prpl(&["test", "--cached"], &test_file, &[]);
    let native_cold_out = String::from_utf8_lossy(&native_cold.stdout);
    let native_cold_err = String::from_utf8_lossy(&native_cold.stderr);
    assert!(
        native_cold.status.success(),
        "native c11 cold run failed: stdout={native_cold_out} stderr={native_cold_err}"
    );
    assert!(
        !native_cold_out.contains(CACHED_BANNER),
        "native c11 must NOT reuse vm cache key, got: {native_cold_out}"
    );

    let (native_warm, native_warm_ms) = run_prpl(&["test", "--cached"], &test_file, &[]);
    let native_warm_out = String::from_utf8_lossy(&native_warm.stdout);
    assert!(native_warm.status.success(), "native c11 warm run failed");
    assert!(
        native_warm_out.contains(CACHED_BANNER),
        "native c11 warm re-run must hit its own cache key, got: {native_warm_out}"
    );

    eprintln!("[c11 cache timing] cold={native_cold_ms}ms warm={native_warm_ms}ms");
}

#[test]
fn prpl_no_cache_env_and_flag_bypass_cache_fail_closed() {
    let dir = tempfile::tempdir().expect("create tempdir");
    let test_file = dir.path().join("bypass_test.prpl");
    fs::write(&test_file, passing_prpl_test()).expect("write passing test");

    let (cold, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(cold.status.success(), "cold run must succeed");

    let (warm, _) = run_prpl(&["test", "--cached", "--vm"], &test_file, &[]);
    assert!(warm.status.success());
    assert!(String::from_utf8_lossy(&warm.stdout).contains(CACHED_BANNER));

    let (env_bypass, _) = run_prpl(
        &["test", "--cached", "--vm"],
        &test_file,
        &[(prpl_constants::env::NO_CACHE, "1")],
    );
    let env_out = String::from_utf8_lossy(&env_bypass.stdout);
    assert!(env_bypass.status.success(), "env bypass run must succeed");
    assert!(
        !env_out.contains(CACHED_BANNER),
        "PRPL_NO_CACHE=1 must bypass cache fail-closed, got: {env_out}"
    );

    let (flag_bypass, _) = run_prpl(&["test", "--cached", "--no-cache", "--vm"], &test_file, &[]);
    let flag_out = String::from_utf8_lossy(&flag_bypass.stdout);
    assert!(flag_bypass.status.success(), "flag bypass run must succeed");
    assert!(
        !flag_out.contains(CACHED_BANNER),
        "--no-cache must bypass cache fail-closed, got: {flag_out}"
    );
}
