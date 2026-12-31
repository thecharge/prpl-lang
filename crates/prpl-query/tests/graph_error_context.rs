//! Regression tests for `prpl graph` contextual I/O errors and fail-closed empty stores.

use prpl_query::SqliteHyperGraph;
use prpl_query::packed_csr::verify_csr_parity;
use prpl_query::repo_index::{IndexOptions, index_repo_with_options, run_quality_gates};
use std::path::{Path, PathBuf};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_graph_{tag}_{}", prpl_query::uuid_v7()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn index_missing_root_and_include_paths_report_exact_path() {
    let tmp = TempDirGuard::new("idx");
    let db = tmp.path().join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db).expect("open store");

    let missing_root = tmp.path().join("does-not-exist-root");
    let err = index_repo_with_options(&mut store, &missing_root, &IndexOptions::default())
        .expect_err("missing root must fail");
    let msg = err.to_string();
    assert!(
        msg.contains(&missing_root.display().to_string()),
        "error must include missing root path, got: {msg}"
    );

    let missing_inc = "no-such-subdir";
    let opts = IndexOptions {
        include_dirs: vec![missing_inc.to_string()],
        exclude_dirs: Vec::new(),
    };
    let err = index_repo_with_options(&mut store, tmp.path(), &opts)
        .expect_err("missing include dir must fail");
    let msg = err.to_string();
    assert!(
        msg.contains(missing_inc),
        "error must include missing include path, got: {msg}"
    );
}

#[test]
fn gates_missing_cargo_toml_reports_exact_path() {
    let tmp = TempDirGuard::new("gates_missing");
    let db = tmp.path().join("graph.sqlite");
    let store = SqliteHyperGraph::open(&db).expect("open store");

    let err = run_quality_gates(&store, tmp.path(), "test-digest")
        .expect_err("missing Cargo.toml must fail with path context");
    let expected = tmp.path().join("Cargo.toml");
    let msg = err.to_string();
    assert!(
        msg.contains(&expected.display().to_string()),
        "error must include missing Cargo.toml path, got: {msg}"
    );
}

#[test]
fn empty_store_fails_closed_for_gates_and_verify_csr() {
    let tmp = TempDirGuard::new("empty");
    let cargo = toml::toml! {
        [workspace.lints.rust]
        unsafe_code = "forbid"
    };
    std::fs::write(
        tmp.path().join("Cargo.toml"),
        toml::to_string(&cargo).expect("serialize Cargo.toml"),
    )
    .expect("write Cargo.toml");
    let db = tmp.path().join("empty.sqlite");
    let store = SqliteHyperGraph::open(&db).expect("open store");

    let csr = verify_csr_parity(&store).expect("verify_csr_parity returns report");
    assert!(
        !csr.passed,
        "empty store must fail closed in verify_csr_parity"
    );
    assert_eq!(csr.status, "unpopulated_store");
    assert_eq!(csr.nodes, 0);

    let report = run_quality_gates(&store, tmp.path(), "test-digest")
        .expect("run_quality_gates returns report");
    assert!(
        !report.passed,
        "empty store must fail closed in run_quality_gates"
    );
    assert_eq!(report.status, "unpopulated_store");
    assert!(
        report
            .violations
            .iter()
            .any(|v| v.rule == "unpopulated_store"),
        "expected unpopulated_store violation, got: {:?}",
        report.violations
    );
}
