#![forbid(unsafe_code)]
#![cfg(not(target_arch = "wasm32"))]
//! `SQLite` invalidation, forced-cold execution (`PRPL_NO_CACHE=1`), and fault-injection tests
//! (Release Backlog Item 06).

use prpl_constants::env::NO_CACHE;
use prpl_query::crate_test_cache::{
    CrateTestCacheConfig, CrateTestExecutor, run_cached_crate_tests_with,
};
use prpl_query::evidence::{
    EvidenceLevel, EvidenceReceipt, ReceiptError, compute_receipt_key, verify_receipt_json,
};
use prpl_query::mutate_engine::changed_crates_since;
use prpl_query::release_plan::compute_release_plan;
use prpl_query::repo_index::index_repo;
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_test_support::{TempWorkspace, minimal_workspace_manifest};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const CHILD_COLD_ENV: &str = "QUERY_RELEASE_COLD_CHILD";
const COMPILER_DIGEST: &str = "comp-release-cold-test-v1";
const VERIFIER_DIGEST: &str = "ver-release-cold-test-v1";
const ENV_DIGEST: &str = "env-release-cold-test-v1";

struct CountingExecutor {
    calls: AtomicUsize,
}

impl CountingExecutor {
    const fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
        }
    }

    fn count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

impl CrateTestExecutor for CountingExecutor {
    fn run_crate_tests(
        &self,
        _root: &Path,
        _crate_name: &str,
        _cfg: &CrateTestCacheConfig,
    ) -> io::Result<bool> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(true)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn write_crate(root: &Path, name: &str, deps: &[&str], body: &str) {
    let dir = root.join("crates").join(name);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let mut pkg = toml::Table::new();
    pkg.insert("name".into(), toml::Value::String(name.to_owned()));
    pkg.insert("version".into(), toml::Value::String("1.2.3".to_owned()));
    pkg.insert("edition".into(), toml::Value::String("2024".to_owned()));
    let mut dep_tbl = toml::Table::new();
    for dep in deps {
        let mut entry = toml::Table::new();
        entry.insert("path".into(), toml::Value::String(format!("../{dep}")));
        dep_tbl.insert((*dep).to_owned(), toml::Value::Table(entry));
    }
    let mut doc = toml::Table::new();
    doc.insert("package".into(), toml::Value::Table(pkg));
    doc.insert("dependencies".into(), toml::Value::Table(dep_tbl));
    let manifest = toml::to_string(&doc).unwrap();
    std::fs::write(dir.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(dir.join("src/lib.rs"), body).unwrap();
}

fn scaffold_three_crate_workspace(label: &str) -> (TempWorkspace, SqliteHyperGraph) {
    let ws = TempWorkspace::new(label);
    let root = ws.path();
    let ws_toml = format!(
        "{}\n[workspace.package]\nversion = \"1.2.3\"\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&["crates/crate-a", "crates/crate-dep", "crates/crate-b"])
    );
    std::fs::write(root.join("Cargo.toml"), ws_toml).unwrap();
    std::fs::write(root.join("VERSION"), "1.2.3\n").unwrap();
    write_crate(root, "crate-a", &[], "pub fn alpha() -> i64 { 1 }\n");
    write_crate(
        root,
        "crate-dep",
        &["crate-a"],
        "pub fn dep_val() -> i64 { crate_a::alpha() + 1 }\n",
    );
    write_crate(root, "crate-b", &[], "pub fn beta() -> i64 { 2 }\n");
    std::fs::write(
        root.join("Taskfile.yml"),
        "version: '3'\ntasks:\n  gate-rust:\n    sources:\n      - crates/crate-a/src/lib.rs\n    cmds:\n      - echo rust\n  gate-docs-site:\n    sources:\n      - crates/crate-b/src/lib.rs\n    cmds:\n      - echo docs\n",
    )
    .unwrap();

    let mut store = SqliteHyperGraph::open(&root.join("hypergraph.sqlite")).unwrap();
    let _ = index_repo(&mut store, root).unwrap();
    (ws, store)
}

fn write_valid_task_receipt(root: &Path, store: &SqliteHyperGraph, task: &str, source_rel: &str) {
    let raw_closure =
        SqliteHyperGraph::paths_closure_digest(root, &[source_rel.to_owned()]).unwrap();
    let digest = sha256_hex(
        serde_json::to_string(&[
            VERIFIER_DIGEST,
            raw_closure.as_str(),
            "",
            ENV_DIGEST,
            COMPILER_DIGEST,
        ])
        .unwrap()
        .as_bytes(),
    );
    let canonical = EvidenceReceipt {
        kind: task.to_owned(),
        evidence: EvidenceLevel::Tested,
        input_digest: digest.clone(),
        verifier_digest: VERIFIER_DIGEST.to_owned(),
        policy_digest: "hypergraph".to_owned(),
        compiler_digest: COMPILER_DIGEST.to_owned(),
        target_triple: String::new(),
        toolchain_digest: COMPILER_DIGEST.to_owned(),
        env_digest: ENV_DIGEST.to_owned(),
    };
    let receipt_digest = compute_receipt_key(&canonical);
    let payload = serde_json::json!({
        "task": task,
        "method": "hypergraph",
        "evidence": "tested",
        "closure_digest": digest,
        "verifier_digest": VERIFIER_DIGEST,
        "env_digest": ENV_DIGEST,
        "toolchain_digest": COMPILER_DIGEST,
        "receipt_digest": receipt_digest,
    });
    let receipts_dir = root.join(".task").join("receipts");
    std::fs::create_dir_all(&receipts_dir).unwrap();
    let receipt_file = receipts_dir.join(format!("{}.json", sha256_hex(task.as_bytes())));
    std::fs::write(receipt_file, serde_json::to_string(&payload).unwrap()).unwrap();
    store
        .record_gate_run(task, &digest, COMPILER_DIGEST, "ok", 1, 100)
        .unwrap();
}

fn gate_status<'a>(
    plan: &'a prpl_query::release_plan::HypergraphReleasePlan,
    task: &str,
) -> &'a str {
    plan.gate_plans
        .iter()
        .find(|g| g.task == task)
        .map_or("missing", |g| g.status.as_str())
}

#[test]
fn warm_unchanged_reuse_returns_cached_for_crates_and_release_plan() {
    let (ws, mut store) = scaffold_three_crate_workspace("warm_reuse");
    let root = ws.path();
    let crates = vec![
        "crate-a".to_owned(),
        "crate-dep".to_owned(),
        "crate-b".to_owned(),
    ];
    let cfg = CrateTestCacheConfig::default();
    let exec = CountingExecutor::new();

    let first =
        run_cached_crate_tests_with(&store, root, &crates, COMPILER_DIGEST, &cfg, &exec).unwrap();
    assert!(first.passed && first.executed == 3 && first.cached_hits == 0);

    let second =
        run_cached_crate_tests_with(&store, root, &crates, COMPILER_DIGEST, &cfg, &exec).unwrap();
    assert!(second.passed && second.executed == 0 && second.cached_hits == 3);
    assert_eq!(exec.count(), 3);

    write_valid_task_receipt(root, &store, "gate-rust", "crates/crate-a/src/lib.rs");
    write_valid_task_receipt(root, &store, "gate-docs-site", "crates/crate-b/src/lib.rs");
    let plan = compute_release_plan(&mut store, root, "HEAD", COMPILER_DIGEST).unwrap();
    assert_eq!(gate_status(&plan, "gate-rust"), "cached");
    assert_eq!(gate_status(&plan, "gate-docs-site"), "cached");
}

#[test]
fn deliberate_input_change_invalidates_crate_and_dependents_while_unrelated_stays_cached() {
    let (ws, mut store) = scaffold_three_crate_workspace("deliberate_invalidation");
    let root = ws.path();
    let crates = vec![
        "crate-a".to_owned(),
        "crate-dep".to_owned(),
        "crate-b".to_owned(),
    ];
    let cfg = CrateTestCacheConfig::default();
    let exec = CountingExecutor::new();

    let _ =
        run_cached_crate_tests_with(&store, root, &crates, COMPILER_DIGEST, &cfg, &exec).unwrap();
    write_valid_task_receipt(root, &store, "gate-rust", "crates/crate-a/src/lib.rs");
    write_valid_task_receipt(root, &store, "gate-docs-site", "crates/crate-b/src/lib.rs");

    let before_a = store.crate_closure_digest("crate-a").unwrap();
    let before_dep = store.crate_closure_digest("crate-dep").unwrap();
    let before_b = store.crate_closure_digest("crate-b").unwrap();

    // Modify one source file in crate-a and re-index.
    std::fs::write(
        root.join("crates/crate-a/src/lib.rs"),
        "pub fn alpha() -> i64 { 42 }\n",
    )
    .unwrap();
    let _ = index_repo(&mut store, root).unwrap();

    assert_ne!(store.crate_closure_digest("crate-a").unwrap(), before_a);
    assert_ne!(store.crate_closure_digest("crate-dep").unwrap(), before_dep);
    assert_eq!(store.crate_closure_digest("crate-b").unwrap(), before_b);

    let after =
        run_cached_crate_tests_with(&store, root, &crates, COMPILER_DIGEST, &cfg, &exec).unwrap();
    assert!(after.passed);
    assert_eq!(after.executed, 2);
    assert_eq!(after.cached_hits, 1);
    assert!(!after.crates[0].cached, "crate-a must be invalidated");
    assert!(!after.crates[1].cached, "crate-dep must be invalidated");
    assert!(after.crates[2].cached, "unrelated crate-b must stay cached");

    let plan = compute_release_plan(&mut store, root, "HEAD", COMPILER_DIGEST).unwrap();
    assert_eq!(gate_status(&plan, "gate-rust"), "dirty");
    assert_eq!(gate_status(&plan, "gate-docs-site"), "cached");
}

fn verify_cold_child_bypass() {
    let (ws, mut store) = scaffold_three_crate_workspace("forced_cold_child");
    let root = ws.path();
    let crates = vec![
        "crate-a".to_owned(),
        "crate-dep".to_owned(),
        "crate-b".to_owned(),
    ];
    let cfg = CrateTestCacheConfig::default();
    let exec = CountingExecutor::new();

    for name in &crates {
        let closure = store.crate_closure_digest(name).unwrap();
        let key = cfg.gate_key(name);
        store
            .record_gate_run(&key, &closure, COMPILER_DIGEST, "ok", 1, 50)
            .unwrap();
        assert!(
            store
                .check_gate_cached(&key, &closure, COMPILER_DIGEST)
                .unwrap()
                .is_none(),
            "PRPL_NO_CACHE=1 must bypass check_gate_cached"
        );
    }

    let report =
        run_cached_crate_tests_with(&store, root, &crates, COMPILER_DIGEST, &cfg, &exec).unwrap();
    assert!(report.passed);
    assert_eq!(report.cached_hits, 0);
    assert_eq!(report.executed, 3);
    assert_eq!(exec.count(), 3);

    write_valid_task_receipt(root, &store, "gate-rust", "crates/crate-a/src/lib.rs");
    write_valid_task_receipt(root, &store, "gate-docs-site", "crates/crate-b/src/lib.rs");
    let plan = compute_release_plan(&mut store, root, "HEAD", COMPILER_DIGEST).unwrap();
    assert!(plan.cached_tasks.is_empty());
    assert_eq!(gate_status(&plan, "gate-rust"), "dirty");
    assert_eq!(gate_status(&plan, "gate-docs-site"), "dirty");
}

#[test]
fn forced_cold_env_bypasses_valid_cached_receipts() {
    if std::env::var(CHILD_COLD_ENV).is_ok() {
        verify_cold_child_bypass();
        return;
    }
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "forced_cold_env_bypasses_valid_cached_receipts"])
        .envs([(CHILD_COLD_ENV, "1"), (NO_CACHE, "1")])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("test result: ok. 1 passed;"),
        "forced-cold child failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
}

#[test]
fn fault_injection_missing_base_and_corrupt_receipts_fail_closed() {
    let (ws, mut store) = scaffold_three_crate_workspace("fault_injection");
    let root = ws.path();

    // Missing Git base ref falls back fail-closed to all workspace crates.
    let changed = changed_crates_since(root, "nonexistent-base-ref-deadbeef").unwrap();
    assert_eq!(
        changed,
        vec![
            "crate-a".to_owned(),
            "crate-b".to_owned(),
            "crate-dep".to_owned()
        ]
    );

    // Corrupt, insufficient, and missing-digest receipts all fail closed.
    assert_eq!(
        verify_receipt_json("{not valid json", None),
        Err(ReceiptError::InvalidJson)
    );
    assert_eq!(
        verify_receipt_json(
            r#"{"task":"gate-rust","evidence":"unknown","closure_digest":"abc","receipt_digest":"00"}"#,
            None,
        ),
        Err(ReceiptError::InsufficientEvidence(EvidenceLevel::Unknown))
    );
    assert_eq!(
        verify_receipt_json(
            r#"{"task":"gate-rust","evidence":"tested","closure_digest":"abc"}"#,
            None,
        ),
        Err(ReceiptError::MissingDigest)
    );
    assert_eq!(
        verify_receipt_json(
            r#"{"task":"gate-rust","evidence":"tested","closure_digest":"abc","receipt_digest":"deadbeef"}"#,
            None,
        ),
        Err(ReceiptError::DigestMismatch)
    );

    // Seed a valid SQLite receipt but corrupt the .task/receipts/<sha>.json file on disk.
    write_valid_task_receipt(root, &store, "gate-rust", "crates/crate-a/src/lib.rs");
    let receipt_file = root
        .join(".task")
        .join("receipts")
        .join(format!("{}.json", sha256_hex(b"gate-rust")));
    std::fs::write(&receipt_file, r#"{"task":"gate-rust","evidence":"tested","closure_digest":"tampered","receipt_digest":"0000"}"#).unwrap();

    let plan =
        compute_release_plan(&mut store, root, "nonexistent-base-ref", COMPILER_DIGEST).unwrap();
    assert_eq!(gate_status(&plan, "gate-rust"), "dirty");
    assert!(!plan.ready_to_release);
    assert_ne!(plan.authorization, "authorized");
}
