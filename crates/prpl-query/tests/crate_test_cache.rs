//! Unit and integration tests for hypergraph-cached per-crate unit-test execution.

use prpl_query::SqliteHyperGraph;
use prpl_query::crate_test_cache::{
    CrateTestCacheConfig, CrateTestExecutor, DEFAULT_TEST_BUILD_JOBS,
    DEFAULT_UNIT_TEST_GATE_PREFIX, run_cached_crate_tests_with,
};
use std::collections::BTreeSet;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

struct MockExecutor {
    calls: AtomicUsize,
    failing: BTreeSet<String>,
}

impl MockExecutor {
    fn passing() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            failing: BTreeSet::new(),
        }
    }

    fn failing_on(names: &[&str]) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            failing: names.iter().map(|s| (*s).to_string()).collect(),
        }
    }
}

impl CrateTestExecutor for MockExecutor {
    fn run_crate_tests(
        &self,
        _root: &Path,
        crate_name: &str,
        _cfg: &CrateTestCacheConfig,
    ) -> io::Result<bool> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(!self.failing.contains(crate_name))
    }
}

fn seed_crate(store: &SqliteHyperGraph, crate_name: &str, file_path: &str, sha: &str) {
    let unit = format!("crate:{crate_name}");
    let fkey = format!("file:{file_path}");
    let skey = format!("file_sha:{sha}");
    store
        .record_edge(
            &[
                "idx:file",
                &fkey,
                "lang:rust",
                &unit,
                &skey,
                "loc_bucket:ok",
            ],
            10,
            0,
        )
        .unwrap();
}

fn temp_db_path(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "prpl_crate_test_cache_{}_{}_{}",
        label,
        std::process::id(),
        prpl_stdlib::iso::uuid_v7()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("hg.sqlite")
}

#[test]
fn config_defaults_and_toml_override() {
    let def = CrateTestCacheConfig::default();
    assert_eq!(def.gate_prefix, DEFAULT_UNIT_TEST_GATE_PREFIX);
    assert_eq!(def.build_jobs, DEFAULT_TEST_BUILD_JOBS);
    assert!(def.fail_fast);
    assert!(!def.prefer_nextest);
    assert_eq!(def.gate_key("prpl-opt"), "unit_test:prpl-opt");

    let custom = CrateTestCacheConfig::from_toml_str(
        "gate_prefix = \"ut\"\nbuild_jobs = 2\nfail_fast = false\nprefer_nextest = true\n",
    )
    .unwrap();
    assert_eq!(custom.gate_key("prpl-vm"), "ut:prpl-vm");
    assert_eq!(custom.build_jobs, 2);
    assert!(!custom.fail_fast);
    assert!(custom.prefer_nextest);
    assert!(CrateTestCacheConfig::from_toml_str("build_jobs = \"bad\"").is_err());
}

#[test]
fn idempotent_cache_hit_and_invalidation_on_compiler_or_source_change() {
    let db_path = temp_db_path("idempotent");
    let root = db_path.parent().unwrap();
    let store = SqliteHyperGraph::open(&db_path).unwrap();
    seed_crate(&store, "alpha", "crates/alpha/src/lib.rs", "sha_v1");
    seed_crate(&store, "beta", "crates/beta/src/lib.rs", "sha_b1");
    let crates = vec!["alpha".to_string(), "beta".to_string()];
    let cfg = CrateTestCacheConfig::default();
    let exec = MockExecutor::passing();

    let first = run_cached_crate_tests_with(&store, root, &crates, "comp_v1", &cfg, &exec).unwrap();
    assert!(first.passed);
    assert_eq!(first.executed, 2);
    assert_eq!(first.cached_hits, 0);
    assert_eq!(exec.calls.load(Ordering::SeqCst), 2);

    // Second run with identical closure + compiler hits cache in 0 ms (0 executions).
    let second =
        run_cached_crate_tests_with(&store, root, &crates, "comp_v1", &cfg, &exec).unwrap();
    assert!(second.passed);
    assert_eq!(second.executed, 0);
    assert_eq!(second.cached_hits, 2);
    assert_eq!(exec.calls.load(Ordering::SeqCst), 2);

    // Compiler digest change invalidates both crates fail-closed.
    let third = run_cached_crate_tests_with(&store, root, &crates, "comp_v2", &cfg, &exec).unwrap();
    assert!(third.passed);
    assert_eq!(third.executed, 2);
    assert_eq!(third.cached_hits, 0);
    assert_eq!(exec.calls.load(Ordering::SeqCst), 4);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn failed_crate_is_never_cached_and_respects_fail_fast() {
    let db_path = temp_db_path("failfast");
    let root = db_path.parent().unwrap();
    let store = SqliteHyperGraph::open(&db_path).unwrap();
    seed_crate(&store, "alpha", "crates/alpha/src/lib.rs", "sha_a");
    seed_crate(&store, "beta", "crates/beta/src/lib.rs", "sha_b");
    let crates = vec!["alpha".to_string(), "beta".to_string()];
    let cfg = CrateTestCacheConfig::default();
    let exec = MockExecutor::failing_on(&["alpha"]);

    let r1 = run_cached_crate_tests_with(&store, root, &crates, "comp_v1", &cfg, &exec).unwrap();
    assert!(!r1.passed);
    assert_eq!(r1.crates.len(), 1);
    assert!(!r1.crates[0].cached);

    // Re-running must NOT cache the failed crate.
    let r2 = run_cached_crate_tests_with(&store, root, &crates, "comp_v1", &cfg, &exec).unwrap();
    assert!(!r2.passed);
    assert_eq!(exec.calls.load(Ordering::SeqCst), 2);

    // fail_fast = false runs all crates even after the first fails.
    let no_ff = CrateTestCacheConfig {
        fail_fast: false,
        ..CrateTestCacheConfig::default()
    };
    let r3 = run_cached_crate_tests_with(&store, root, &crates, "comp_v1", &no_ff, &exec).unwrap();
    assert!(!r3.passed);
    assert_eq!(r3.crates.len(), 2);
    assert_eq!(r3.executed, 2);
    assert_eq!(r3.cached_hits, 0);
    let _ = std::fs::remove_dir_all(root);
}

struct ErrorExecutor;
impl CrateTestExecutor for ErrorExecutor {
    fn run_crate_tests(&self, _: &Path, _: &str, _: &CrateTestCacheConfig) -> io::Result<bool> {
        Err(io::Error::other("executor io failure"))
    }
}

#[test]
fn executor_io_error_and_cargo_executor_error_paths() {
    let db_path = temp_db_path("exec_err");
    let root = db_path.parent().unwrap();
    let store = SqliteHyperGraph::open(&db_path).unwrap();
    seed_crate(&store, "alpha", "crates/alpha/src/lib.rs", "sha_a");
    let crates = vec!["alpha".to_string()];
    let cfg = CrateTestCacheConfig::default();

    assert!(
        run_cached_crate_tests_with(&store, root, &crates, "c1", &cfg, &ErrorExecutor).is_err()
    );

    let missing_dir = root.join("does_not_exist_dir");
    let cargo_exec = prpl_query::crate_test_cache::CargoCrateTestExecutor;
    assert!(
        cargo_exec
            .run_crate_tests(&missing_dir, "alpha", &cfg)
            .is_err()
    );
    let nextest_cfg = CrateTestCacheConfig {
        prefer_nextest: true,
        ..CrateTestCacheConfig::default()
    };
    assert!(
        cargo_exec
            .run_crate_tests(&missing_dir, "alpha", &nextest_cfg)
            .is_err()
    );
    // Existing directory without Cargo.toml returns Ok(false) (cargo exits non-zero).
    assert!(
        !cargo_exec
            .run_crate_tests(root, "nonexistent_crate", &cfg)
            .unwrap()
    );

    // Dropping SQLite tables forces crate_closure_digest error propagation.
    store.conn().execute_batch("DROP TABLE nodes;").unwrap();
    assert!(
        run_cached_crate_tests_with(&store, root, &crates, "c1", &cfg, &MockExecutor::passing())
            .is_err()
    );
    let _ = std::fs::remove_dir_all(root);
}
