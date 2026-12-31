//! Integration tests for Gate #3: canonical `EvidenceReceipt` authority,
//! removal of `raw_cached` fallback in `release_plan`, and `rustc_version_digest()` keying.

use prpl_query::crate_test_cache::{
    CrateTestCacheConfig, CrateTestExecutor, run_cached_crate_tests_with,
};
use prpl_query::evidence::{
    EvidenceLevel, EvidenceReceipt, compute_receipt_key, compute_receipt_key_from_input,
    compute_receipt_key_from_json, merkle_root, verify_receipt_input, verify_receipt_json,
};
use prpl_query::mutate_engine::{
    CoverageSelection, MutantExecOutcome, SchemataMutant, run_schemata_campaign,
};
use prpl_query::packed_csr::PackedCsrGraph;
use prpl_query::release_plan::compute_release_plan;
use prpl_query::{SqliteHyperGraph, rustc_version_digest, uuid_v7};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn evidence_lattice_strict_dominance_fail_closed() {
    use EvidenceLevel::{Bounded, Failed, Proved, Tested, Unknown};
    let cases = [
        (Proved, Proved, true),
        (Bounded, Proved, false),
        (Tested, Proved, false),
        (Unknown, Proved, false),
        (Failed, Proved, false),
        (Proved, Bounded, true),
        (Bounded, Bounded, true),
        (Tested, Bounded, false),
        (Unknown, Bounded, false),
        (Failed, Bounded, false),
        (Proved, Tested, true),
        (Bounded, Tested, true),
        (Tested, Tested, true),
        (Unknown, Tested, false),
        (Failed, Tested, false),
        (Proved, Unknown, true),
        (Unknown, Unknown, true),
        (Failed, Unknown, false),
        (Proved, Failed, false),
        (Failed, Failed, false),
    ];
    for (actual, required, expected) in cases {
        assert_eq!(actual.satisfies(required), expected);
    }
}

#[test]
fn merkle_root_is_deterministic_and_order_independent() {
    let a = vec![
        "edge:idx:dep|file:a|file:b".to_string(),
        "edge:idx:fn|file:a|fn:main".to_string(),
        "vec:fn:main:[1,2,3]".to_string(),
    ];
    let mut b = a.clone();
    b.reverse();
    let root_a = merkle_root(&a);
    assert_eq!(root_a.len(), 64);
    assert_eq!(root_a, merkle_root(&b));
    let mut c = a.clone();
    c.push("edge:idx:dep|file:b|file:c".to_string());
    assert_ne!(root_a, merkle_root(&c));
    assert_ne!(merkle_root(&[]), root_a);
}

#[test]
fn canonical_receipt_key_and_verify_json_fail_closed() {
    let base = EvidenceReceipt {
        kind: "gate-rust".to_string(),
        evidence: EvidenceLevel::Tested,
        input_digest: "a".repeat(64),
        verifier_digest: "b".repeat(64),
        policy_digest: "hypergraph".to_string(),
        compiler_digest: "c".repeat(64),
        target_triple: "x86_64-unknown-linux-gnu".to_string(),
        toolchain_digest: "c".repeat(64),
        env_digest: "d".repeat(64),
    };
    let key = compute_receipt_key(&base);
    assert_eq!(key.len(), 64);

    let payload = json!({
        "task": base.kind,
        "method": base.policy_digest,
        "evidence": "tested",
        "closure_digest": base.input_digest,
        "verifier_digest": base.verifier_digest,
        "compiler_sha256": base.compiler_digest,
        "target": base.target_triple,
        "toolchain_digest": base.toolchain_digest,
        "env_digest": base.env_digest,
        "receipt_digest": key,
    });
    let raw = payload.to_string();
    assert_eq!(compute_receipt_key_from_json(&raw).unwrap(), key);
    assert_eq!(verify_receipt_json(&raw, Some(&key)).unwrap(), key);

    // Mutating any provenance field must fail verification.
    let mut tampered = payload.clone();
    tampered["env_digest"] = json!("e".repeat(64));
    assert!(verify_receipt_json(&tampered.to_string(), None).is_err());

    // Unknown or Failed evidence must fail closed even with a matching digest.
    let mut unknown_rec = base.clone();
    unknown_rec.evidence = EvidenceLevel::Unknown;
    let unknown_key = compute_receipt_key(&unknown_rec);
    let unknown_json = json!({
        "kind": unknown_rec.kind,
        "evidence": "unknown",
        "input_digest": unknown_rec.input_digest,
        "verifier_digest": unknown_rec.verifier_digest,
        "policy_digest": unknown_rec.policy_digest,
        "compiler_digest": unknown_rec.compiler_digest,
        "target_triple": unknown_rec.target_triple,
        "toolchain_digest": unknown_rec.toolchain_digest,
        "env_digest": unknown_rec.env_digest,
        "receipt_digest": unknown_key,
    })
    .to_string();
    assert!(verify_receipt_json(&unknown_json, Some(&unknown_key)).is_err());

    // File-path input works identically to inline JSON.
    let dir = std::env::temp_dir().join(format!("prpl_rcpt_file_{}", uuid_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("r.json");
    std::fs::write(&f, &raw).unwrap();
    let path_str = f.to_string_lossy().to_string();
    assert_eq!(compute_receipt_key_from_input(&path_str).unwrap(), key);
    assert_eq!(verify_receipt_input(&path_str, Some(&key)).unwrap(), key);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn release_plan_rejects_raw_cached_without_canonical_receipt_and_accepts_valid_receipt() {
    let dir = std::env::temp_dir().join(format!("prpl_rp_auth_{}", uuid_v7()));
    std::fs::create_dir_all(dir.join(".task/receipts")).unwrap();
    std::fs::create_dir_all(dir.join("crates")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        prpl_test_support::minimal_workspace_manifest(&[]),
    )
    .unwrap();
    std::fs::write(dir.join("VERSION"), "1.0.0-alpha.8.9\n").unwrap();
    std::fs::write(dir.join("input.txt"), "hello\n").unwrap();
    std::fs::write(
        dir.join("Taskfile.yml"),
        "version: '3'\ntasks:\n  gate-formal:\n    sources: [input.txt]\n    cmds: [echo ok]\n",
    )
    .unwrap();

    let compiler = "1".repeat(64);
    let raw_closure =
        SqliteHyperGraph::paths_closure_digest(&dir, &["input.txt".to_string()]).unwrap();
    let mut store = SqliteHyperGraph::open(&dir.join("graph.sqlite")).unwrap();

    // Seed raw_closure in SQLite WITHOUT a canonical .task/receipts file.
    // Because raw_cached fallback is removed, gate-formal MUST remain dirty.
    store
        .record_gate_run("gate-formal", &raw_closure, &compiler, "ok", 1, 10)
        .unwrap();
    let plan1 = compute_release_plan(&mut store, &dir, "HEAD", &compiler).unwrap();
    assert!(
        plan1.dirty_tasks.iter().any(|t| t == "gate-formal"),
        "raw SQLite gate edge without canonical receipt must NOT cache-hit"
    );

    // Now write a valid canonical EvidenceReceipt and matching SQLite edge.
    let verifier = "2".repeat(64);
    let env_digest = "3".repeat(64);
    let closure_payload =
        serde_json::to_string(&[&verifier, &raw_closure, "", &env_digest, &compiler]).unwrap();
    let canonical_closure = sha256_hex(closure_payload.as_bytes());
    let base_receipt = json!({
        "task": "gate-formal",
        "method": "hypergraph",
        "evidence": "proved",
        "closure_digest": canonical_closure,
        "verifier_digest": verifier,
        "env_digest": env_digest,
        "toolchain_digest": compiler,
        "cache_reason": "recorded",
        "closure_inventory": [],
    });
    let receipt_digest = compute_receipt_key_from_json(&base_receipt.to_string()).unwrap();
    let mut full_receipt = base_receipt;
    full_receipt["receipt_digest"] = json!(receipt_digest);

    let receipt_file = dir
        .join(".task/receipts")
        .join(format!("{}.json", sha256_hex(b"gate-formal")));
    std::fs::write(&receipt_file, full_receipt.to_string()).unwrap();
    store
        .record_gate_run("gate-formal", &canonical_closure, &compiler, "ok", 1, 10)
        .unwrap();

    let plan2 = compute_release_plan(&mut store, &dir, "HEAD", &compiler).unwrap();
    assert!(
        plan2.cached_tasks.iter().any(|t| t == "gate-formal"),
        "valid canonical EvidenceReceipt + SQLite edge must cache-hit"
    );

    // Tampering with the receipt must immediately invalidate the cache.
    full_receipt["env_digest"] = json!("9".repeat(64));
    std::fs::write(&receipt_file, full_receipt.to_string()).unwrap();
    let plan3 = compute_release_plan(&mut store, &dir, "HEAD", &compiler).unwrap();
    assert!(
        plan3.dirty_tasks.iter().any(|t| t == "gate-formal"),
        "tampered receipt must fail closed and mark gate dirty"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

struct CountingExecutor {
    calls: AtomicUsize,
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

#[test]
fn rustc_version_digest_keys_crate_tests_and_schemata_mutations() {
    let rustc_a = rustc_version_digest();
    assert_eq!(rustc_a.len(), 64);
    assert!(rustc_a.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(rustc_a, rustc_version_digest());

    let tmp_dir = std::env::temp_dir().join(format!("prpl_rustc_key_{}", uuid_v7()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let store = SqliteHyperGraph::open(&tmp_dir.join("graph.sqlite")).unwrap();
    store
        .record_edge(
            &[
                "idx:file",
                "file:crates/prpl-query/src/evidence.rs",
                "lang:rust",
                "crate:prpl-query",
                "file_sha:abc123",
                "loc_bucket:ok",
            ],
            10,
            0,
        )
        .unwrap();
    let cfg = CrateTestCacheConfig::default();
    let exec = CountingExecutor {
        calls: AtomicUsize::new(0),
    };
    let crates = vec!["prpl-query".to_string()];

    // First run executes; second run with same rustc_version_digest() hits cache.
    let r1 =
        run_cached_crate_tests_with(&store, Path::new("."), &crates, rustc_a, &cfg, &exec).unwrap();
    assert_eq!((r1.executed, r1.cached_hits), (1, 0));
    let r2 =
        run_cached_crate_tests_with(&store, Path::new("."), &crates, rustc_a, &cfg, &exec).unwrap();
    assert_eq!((r2.executed, r2.cached_hits), (0, 1));

    // Different rustc digest invalidates cache.
    let rustc_b = "f".repeat(64);
    let r3 = run_cached_crate_tests_with(&store, Path::new("."), &crates, &rustc_b, &cfg, &exec)
        .unwrap();
    assert_eq!((r3.executed, r3.cached_hits), (1, 0));
    assert_eq!(exec.calls.load(Ordering::SeqCst), 2);

    // Schemata campaign keyed by rustc_version_digest() caches hits and invalidates on change.
    let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    let mutants = vec![SchemataMutant {
        mutant_id: "mut:1".to_string(),
        unit: "prpl-query".to_string(),
        fn_key: "fn:src/evidence.rs::canonical_digest".to_string(),
        fn_ir_digest: "a".repeat(64),
        file: "src/evidence.rs".to_string(),
        line: 70,
        edited: true,
    }];
    let m1 = run_schemata_campaign(
        &store,
        &csr,
        &mutants,
        rustc_a,
        true,
        || Ok(()),
        |_, _: &CoverageSelection| MutantExecOutcome::Killed("test_canon".to_string()),
    )
    .unwrap();
    assert_eq!((m1.builds, m1.executed, m1.cached_hits), (1, 1, 0));

    let csr2 = PackedCsrGraph::from_sqlite(&store).unwrap();
    let m2 = run_schemata_campaign(
        &store,
        &csr2,
        &mutants,
        rustc_a,
        true,
        || unreachable!("should not recompile when cached"),
        |_, _| unreachable!("should not re-execute when cached"),
    )
    .unwrap();
    assert_eq!((m2.builds, m2.executed, m2.cached_hits), (0, 0, 1));
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
