#![forbid(unsafe_code)]
//! Targeted mutation-killing tests for `release_plan.rs` and `packed_csr.rs`.

use prpl_constants::graph::{
    EDGE_IDX_C11_SINK, EDGE_IDX_DEP, EDGE_IDX_FILE, EDGE_IDX_FN, EDGE_IDX_MUT_SITE,
    EDGE_IDX_SECURITY, EDGE_RUN_FUZZ_TRACE, EDGE_RUN_GATE, EDGE_RUN_MUTANT,
};
use prpl_query::evidence::EvidenceLevel;
use prpl_query::packed_csr::{PackedCsrGraph, classify_edge_kind, edge_kind, verify_csr_parity};
use prpl_query::release_plan::compute_release_plan;
use prpl_query::sqlite_store::SqliteHyperGraph;
use prpl_test_support::minimal_workspace_manifest;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const ALL_RELEASE_GATES: &[&str] = &[
    "package",
    "gate-standards",
    "gate-security",
    "gate-formal",
    "gate-docs-site",
    "gate-wasm-browser",
    "gate-agent-skills",
    "gate-rust",
    "gate-runtime-c11",
    "gate-conformance-examples",
    "gate-embedded-gpu-cluster",
    "gate-coverage",
    "gate-mutations",
    "gate-perf",
];

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_q_{tag}_{}", prpl_query::uuid_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .expect("git command");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write_taskfile_with_all_gates(root: &Path) {
    use std::fmt::Write as _;
    let mut text = String::from("version: '3'\ntasks:\n");
    for gate in ALL_RELEASE_GATES {
        let _ = writeln!(
            text,
            "  {gate}:  \n    sources:\n      - VERSION\n\n    cmds:\n      - echo {gate}"
        );
    }
    std::fs::write(root.join("Taskfile.yml"), text).unwrap();
}

fn init_release_plan_git_repo(root: &Path, store: &SqliteHyperGraph) {
    std::fs::write(root.join("VERSION"), "1.2.3\n").unwrap();
    write_taskfile_with_all_gates(root);
    git(root, &["init", "-q"]);
    git(root, &["add", "VERSION", "Taskfile.yml"]);
    git(root, &["commit", "-q", "-m", "init"]);

    std::fs::create_dir_all(root.join("site")).unwrap();
    std::fs::write(root.join("site/index.html"), "<h1>hi</h1>").unwrap();
    git(root, &["add", "site/index.html"]);
    git(root, &["commit", "-q", "-m", "site"]);

    std::fs::create_dir_all(root.join("docs/research/hypergraph-vectors")).unwrap();
    std::fs::write(
        root.join("docs/research/hypergraph-vectors/paper.md"),
        "paper",
    )
    .unwrap();
    git(root, &["add", "docs/research/hypergraph-vectors/paper.md"]);

    let raw_closure =
        SqliteHyperGraph::paths_closure_digest(root, &["VERSION".to_owned()]).unwrap();
    let digest = sha256_hex(
        serde_json::to_string(&[
            "ver_digest_1",
            raw_closure.as_str(),
            "",
            "env_digest_1",
            "comp1",
        ])
        .unwrap()
        .as_bytes(),
    );
    let inv = vec![format!("VERSION:{}", sha256_hex(b"1.2.3\n"))];
    for gate in ALL_RELEASE_GATES {
        write_prpl_task_receipt(
            root,
            gate,
            &digest,
            "ver_digest_1",
            "env_digest_1",
            "comp1",
            &inv,
        );
        store
            .record_gate_run(gate, &digest, "comp1", "ok", 1, 500)
            .unwrap();
    }
    std::fs::create_dir_all(root.join("dist/v1.2.3")).unwrap();
    std::fs::write(root.join("dist/v1.2.3/SHA256SUMS.txt"), "deadbeef").unwrap();
}

fn assert_ready_release_plan(ready: &prpl_query::release_plan::HypergraphReleasePlan) {
    assert_eq!(
        (ready.version.as_str(), ready.tag.as_str()),
        ("1.2.3", "v1.2.3")
    );
    assert!(ready.changed_files.iter().any(|f| f == "site/index.html"));
    assert!(
        ready
            .changed_files
            .iter()
            .any(|f| f.contains("docs/research/hypergraph-vectors/"))
    );
    assert!(ready.requires_site_rebuild && ready.requires_zenodo_publish);
    assert!(ready.dirty_tasks.is_empty() && ready.cached_tasks.len() == ALL_RELEASE_GATES.len());
    assert!(!ready.requires_package_rebuild && ready.ready_to_release);
    assert_eq!(ready.authorization, "authorized");
    assert_eq!(ready.evidence, EvidenceLevel::Tested);
}

#[test]
fn release_plan_tracks_version_git_changes_caching_and_evidence_transitions() {
    let tmp = TempDir::new("relplan");
    let root = tmp.path();
    let db_path = root.join("graph.sqlite");
    std::fs::create_dir_all(root.join("crates")).unwrap();
    let ws_toml = format!(
        "{}\n[workspace.package]\nversion = \"1.2.3\"\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&[])
    );
    std::fs::write(root.join("Cargo.toml"), ws_toml).unwrap();
    std::fs::create_dir_all(root.join("security")).unwrap();
    std::fs::write(
        root.join("security/stride.toml"),
        "[controls]\nS001 = \"ok\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("formal")).unwrap();
    std::fs::write(root.join("formal/spec.smt2"), "(check-sat)\n").unwrap();

    let mut store = SqliteHyperGraph::open(&db_path).unwrap();
    let initial = compute_release_plan(&mut store, root, "HEAD", "comp1").unwrap();
    assert_eq!(
        (initial.version.as_str(), initial.tag.as_str()),
        ("0.0.0", "v0.0.0")
    );
    assert_eq!(initial.dirty_tasks.len(), ALL_RELEASE_GATES.len());
    assert!(
        initial.cached_tasks.is_empty()
            && initial.requires_package_rebuild
            && !initial.ready_to_release
    );
    assert_eq!(initial.authorization, "pending");
    assert_eq!(initial.evidence, EvidenceLevel::Unknown);

    init_release_plan_git_repo(root, &store);
    let ready = compute_release_plan(&mut store, root, "HEAD~1", "comp1").unwrap();
    assert_ready_release_plan(&ready);

    std::fs::remove_file(root.join("dist/v1.2.3/SHA256SUMS.txt")).unwrap();
    let missing_dist = compute_release_plan(&mut store, root, "HEAD~1", "comp1").unwrap();
    assert!(missing_dist.requires_package_rebuild && !missing_dist.ready_to_release);
    assert_eq!(missing_dist.authorization, "pending");
    assert_eq!(missing_dist.evidence, EvidenceLevel::Tested);

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"9.9.9\"\n",
    )
    .unwrap();
    let failed = compute_release_plan(&mut store, root, "HEAD~1", "comp1").unwrap();
    assert!(!failed.gates_passed && failed.gate_violations > 0 && !failed.ready_to_release);
    assert_eq!(failed.authorization, "blocked");
    assert_eq!(failed.evidence, EvidenceLevel::Failed);
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn write_prpl_task_receipt(
    root: &Path,
    task: &str,
    closure_digest: &str,
    verifier_digest: &str,
    env_digest: &str,
    toolchain_digest: &str,
    inventory: &[String],
) -> PathBuf {
    let mut receipt_obj = serde_json::json!({
        "task": task,
        "method": "hypergraph",
        "evidence": "tested",
        "closure_digest": closure_digest,
        "verifier_digest": verifier_digest,
        "env_digest": env_digest,
        "toolchain_digest": toolchain_digest,
        "cache_reason": "recorded",
        "closure_inventory": inventory,
    });
    let receipt_digest =
        prpl_query::evidence::compute_receipt_key_from_json(&receipt_obj.to_string()).unwrap();
    receipt_obj["receipt_digest"] = serde_json::Value::String(receipt_digest);
    let dir = root.join(".task/receipts");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{}.json", sha256_hex(task.as_bytes())));
    std::fs::write(&path, serde_json::to_string(&receipt_obj).unwrap()).unwrap();
    path
}

fn seed_receipt_fixture(
    root: &Path,
    compiler_digest: &str,
) -> (SqliteHyperGraph, String, String, PathBuf, Vec<String>) {
    std::fs::write(root.join("VERSION"), "1.0.0\n").unwrap();
    let ws_toml = format!(
        "{}\n[workspace.package]\nversion = \"1.0.0\"\n[workspace.lints.rust]\nunsafe_code = \"forbid\"\n",
        minimal_workspace_manifest(&[])
    );
    std::fs::write(root.join("Cargo.toml"), ws_toml).unwrap();
    std::fs::write(root.join("input.txt"), "unchanged\n").unwrap();
    std::fs::create_dir_all(root.join("out")).unwrap();
    std::fs::write(root.join("out/cov.json"), "{\"ok\":true}\n").unwrap();
    std::fs::write(
        root.join("Taskfile.yml"),
        "version: '3'\nmethod: hypergraph\ntasks:\n  gate-formal:\n    sources:\n      - input.txt\n    cmds:\n      - echo verified\n  gate-coverage:\n    sources:\n      - input.txt\n    generates:\n      - out/cov.json\n    cmds:\n      - echo cov\n",
    )
    .unwrap();

    let raw_closure = SqliteHyperGraph::paths_closure_digest(root, &["input.txt".into()]).unwrap();
    let base_sum = sha256_hex(
        serde_json::to_string(&[
            "ver_digest_1",
            raw_closure.as_str(),
            "",
            "env_digest_1",
            compiler_digest,
        ])
        .unwrap()
        .as_bytes(),
    );
    let inv = vec![format!("input.txt:{}", sha256_hex(b"unchanged\n"))];
    let formal_receipt = write_prpl_task_receipt(
        root,
        "gate-formal",
        &base_sum,
        "ver_digest_1",
        "env_digest_1",
        compiler_digest,
        &inv,
    );
    let gen_hash = format!("out/cov.json:{}", sha256_hex(b"{\"ok\":true}\n"));
    let products = sha256_hex(serde_json::to_string(&[gen_hash]).unwrap().as_bytes());
    let cov_final_sum = sha256_hex(format!("{base_sum}:{products}").as_bytes());
    write_prpl_task_receipt(
        root,
        "gate-coverage",
        &cov_final_sum,
        "ver_digest_1",
        "env_digest_1",
        compiler_digest,
        &inv,
    );

    let store = SqliteHyperGraph::open(&root.join("graph.sqlite")).unwrap();
    store
        .record_gate_run("gate-formal", &base_sum, compiler_digest, "ok", 1, 100)
        .unwrap();
    store
        .record_gate_run(
            "gate-coverage",
            &cov_final_sum,
            compiler_digest,
            "ok",
            1,
            100,
        )
        .unwrap();
    (store, base_sum, cov_final_sum, formal_receipt, inv)
}

#[test]
fn release_plan_agrees_with_prpl_task_canonical_receipt_and_rejects_drift_or_tamper() {
    let tmp = TempDir::new("relplan_receipt");
    let root = tmp.path();
    let compiler_digest = "comp_sha256_abc";
    let (mut store, base_sum, cov_final_sum, formal_receipt, inv) =
        seed_receipt_fixture(root, compiler_digest);

    let plan = compute_release_plan(&mut store, root, "HEAD", compiler_digest).unwrap();
    let formal = plan
        .gate_plans
        .iter()
        .find(|g| g.task == "gate-formal")
        .unwrap();
    let cov = plan
        .gate_plans
        .iter()
        .find(|g| g.task == "gate-coverage")
        .unwrap();
    assert_eq!(
        (formal.status.as_str(), formal.closure_digest.as_str()),
        ("cached", base_sum.as_str())
    );
    assert_eq!(
        (cov.status.as_str(), cov.closure_digest.as_str()),
        ("cached", cov_final_sum.as_str())
    );
    assert!(
        plan.gate_plans
            .iter()
            .any(|g| g.task == "gate-agent-skills")
    );
    assert!(plan.gate_plans.iter().any(|g| g.task == "gate-perf"));

    std::fs::remove_file(root.join("out/cov.json")).unwrap();
    let missing_gen = compute_release_plan(&mut store, root, "HEAD", compiler_digest).unwrap();
    assert_eq!(
        missing_gen
            .gate_plans
            .iter()
            .find(|g| g.task == "gate-coverage")
            .unwrap()
            .status,
        "dirty"
    );

    let tampered = std::fs::read_to_string(&formal_receipt)
        .unwrap()
        .replace("\"tested\"", "\"proved\"");
    std::fs::write(&formal_receipt, tampered).unwrap();
    let after_tamper = compute_release_plan(&mut store, root, "HEAD", compiler_digest).unwrap();
    assert_eq!(
        after_tamper
            .gate_plans
            .iter()
            .find(|g| g.task == "gate-formal")
            .unwrap()
            .status,
        "dirty"
    );

    write_prpl_task_receipt(
        root,
        "gate-formal",
        &base_sum,
        "ver_digest_1",
        "env_digest_1",
        compiler_digest,
        &inv,
    );
    std::fs::write(root.join("input.txt"), "modified\n").unwrap();
    let after_edit = compute_release_plan(&mut store, root, "HEAD", compiler_digest).unwrap();
    assert_eq!(
        after_edit
            .gate_plans
            .iter()
            .find(|g| g.task == "gate-formal")
            .unwrap()
            .status,
        "dirty"
    );
}

struct ReceiptSpec<'a> {
    file_task: &'a str,
    body_task: &'a str,
    method: &'a str,
    evidence: &'a str,
    closure_digest: &'a str,
    toolchain_digest: &'a str,
}

fn write_custom_receipt(root: &Path, spec: &ReceiptSpec<'_>, inventory: &[String]) -> PathBuf {
    let mut receipt_obj = serde_json::json!({
        "task": spec.body_task,
        "method": spec.method,
        "evidence": spec.evidence,
        "closure_digest": spec.closure_digest,
        "verifier_digest": "ver_digest_1",
        "env_digest": "env_digest_1",
        "toolchain_digest": spec.toolchain_digest,
        "cache_reason": "recorded",
        "closure_inventory": inventory,
    });
    let receipt_digest =
        prpl_query::evidence::compute_receipt_key_from_json(&receipt_obj.to_string())
            .unwrap_or_else(|_| sha256_hex(receipt_obj.to_string().as_bytes()));
    receipt_obj["receipt_digest"] = serde_json::Value::String(receipt_digest);
    let dir = root.join(".task/receipts");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{}.json", sha256_hex(spec.file_task.as_bytes())));
    std::fs::write(&path, serde_json::to_string(&receipt_obj).unwrap()).unwrap();
    path
}

#[test]
fn release_plan_rejects_invalid_receipt_fields_missing_edge_corrupt_json_and_missing_source() {
    let tmp = TempDir::new("relplan_receipt_neg");
    let root = tmp.path();
    let compiler = "comp_sha256_abc";
    let (mut store, base_sum, _cov, formal_receipt, inv) = seed_receipt_fixture(root, compiler);
    let gate_status = |s: &mut SqliteHyperGraph| {
        compute_release_plan(s, root, "HEAD", compiler)
            .unwrap()
            .gate_plans
            .into_iter()
            .find(|g| g.task == "gate-formal")
            .unwrap()
            .status
    };

    let bad_specs = [
        ("other-task", "hypergraph", "tested", compiler),
        ("gate-formal", "checksum", "tested", compiler),
        ("gate-formal", "hypergraph", "unknown", compiler),
        ("gate-formal", "hypergraph", "tested", "other_comp"),
    ];
    for (body_task, method, evidence, toolchain_digest) in bad_specs {
        let spec = ReceiptSpec {
            file_task: "gate-formal",
            body_task,
            method,
            evidence,
            closure_digest: &base_sum,
            toolchain_digest,
        };
        write_custom_receipt(root, &spec, &inv);
        assert_eq!(gate_status(&mut store), "dirty");
    }

    std::fs::write(&formal_receipt, "{not valid json").unwrap();
    assert_eq!(gate_status(&mut store), "dirty");

    let valid = ReceiptSpec {
        file_task: "gate-formal",
        body_task: "gate-formal",
        method: "hypergraph",
        evidence: "tested",
        closure_digest: &base_sum,
        toolchain_digest: compiler,
    };
    write_custom_receipt(root, &valid, &inv);
    let mut empty_store = SqliteHyperGraph::open(&root.join("empty.sqlite")).unwrap();
    assert_eq!(gate_status(&mut empty_store), "dirty");

    std::fs::remove_file(root.join("input.txt")).unwrap();
    let missing_src = compute_release_plan(&mut store, root, "HEAD", compiler).unwrap();
    let fg = missing_src
        .gate_plans
        .iter()
        .find(|g| g.task == "gate-formal")
        .unwrap();
    assert_eq!(
        (fg.status.as_str(), fg.closure_digest.as_str()),
        ("dirty", "")
    );
}

#[test]
fn release_plan_gate_inventory_covers_root_taskfile_verify_gates_and_release_status() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let taskfile = std::fs::read_to_string(repo_root.join("Taskfile.yml")).unwrap();
    assert!(
        taskfile.contains("\n  release-status:\n"),
        "Taskfile.yml must define release-status task"
    );
    let mut expected = std::collections::BTreeSet::new();
    expected.insert("package".to_string());
    for line in taskfile.lines() {
        let trimmed = line.trim();
        if let Some(name) = line
            .strip_prefix("  ")
            .filter(|s| !s.starts_with(' '))
            .and_then(|s| s.trim_end().strip_suffix(':'))
            && name.starts_with("gate-")
        {
            expected.insert(name.to_string());
        }
        let _ = trimmed;
    }
    let planned: std::collections::BTreeSet<String> =
        ALL_RELEASE_GATES.iter().map(|s| (*s).to_string()).collect();
    assert_eq!(planned, expected);
}

#[test]
fn classify_edge_kind_maps_every_known_kind_and_rejects_suffix_obs() {
    let cases = [
        (EDGE_IDX_FILE, edge_kind::IDX_FILE),
        (EDGE_IDX_DEP, edge_kind::IDX_DEP),
        (EDGE_IDX_FN, edge_kind::IDX_FN),
        (EDGE_IDX_C11_SINK, edge_kind::IDX_C11_SINK),
        (EDGE_IDX_SECURITY, edge_kind::IDX_SECURITY),
        ("idx:loop_leak", edge_kind::IDX_LOOP_LEAK),
        ("idx:call", edge_kind::IDX_CALL),
        ("idx:covers", edge_kind::IDX_COVERS),
        (EDGE_IDX_MUT_SITE, edge_kind::IDX_MUT_SITE),
        (EDGE_RUN_FUZZ_TRACE, edge_kind::RUN_FUZZ_TRACE),
        (EDGE_RUN_GATE, edge_kind::RUN_GATE),
        (EDGE_RUN_MUTANT, edge_kind::RUN_MUTANT),
        ("obs:latency", edge_kind::OBS),
        ("foo_obs:", edge_kind::UNKNOWN),
        ("something_else", edge_kind::UNKNOWN),
    ];
    for (key, expected) in cases {
        assert_eq!(classify_edge_kind(key), expected, "key={key}");
    }
}

fn build_sample_csr() -> (TempDir, SqliteHyperGraph, PackedCsrGraph) {
    let tmp = TempDir::new("csr");
    let store = SqliteHyperGraph::open(&tmp.path().join("g.sqlite")).unwrap();
    store
        .record_edge(&[EDGE_IDX_DEP, "file:a.rs", "file:b.rs"], 3, 120)
        .unwrap();
    store
        .record_edge(&[EDGE_IDX_FN, "file:a.rs", "fn:foo"], 1, 50)
        .unwrap();
    let csr = PackedCsrGraph::from_sqlite(&store).unwrap();
    (tmp, store, csr)
}

#[test]
fn packed_csr_memory_accounting_and_checksum_sensitivity_are_exact() {
    let (_tmp, store, csr) = build_sample_csr();
    let parity = verify_csr_parity(&store).unwrap();
    assert!(parity.passed);

    let expected_payload = csr.node_edge_offsets.len() * std::mem::size_of::<u32>()
        + csr.node_edge_entries.len() * std::mem::size_of::<(u32, u16)>()
        + csr.edge_node_offsets.len() * std::mem::size_of::<u32>()
        + csr.edge_node_entries.len() * std::mem::size_of::<(u32, u16)>()
        + csr.edge_kinds.len() * std::mem::size_of::<u8>()
        + csr.samples.len() * std::mem::size_of::<u64>()
        + csr.total_ns.len() * std::mem::size_of::<u64>();
    assert_eq!(csr.payload_bytes(), expected_payload);

    let vec_str = |v: &[String]| -> usize {
        std::mem::size_of_val(v) + v.iter().map(String::len).sum::<usize>()
    };
    let map_sz = |m: &HashMap<String, u32>| -> usize {
        m.capacity() * (std::mem::size_of::<String>() + std::mem::size_of::<u32>() + 8)
            + m.keys().map(String::len).sum::<usize>()
    };
    let expected_total = expected_payload
        + vec_str(&csr.node_ids)
        + vec_str(&csr.node_keys)
        + vec_str(&csr.edge_ids)
        + map_sz(&csr.node_to_ord)
        + map_sz(&csr.key_to_node_ord)
        + map_sz(&csr.edge_to_ord);
    assert_eq!(csr.total_memory_bytes(), expected_total);

    // Every hashed component must affect topology_checksum.
    let base_sum = csr.topology_checksum();
    let mut m1 = csr.clone();
    m1.db_revision.push('x');
    assert_ne!(m1.topology_checksum(), base_sum);

    let mut m2 = csr.clone();
    m2.node_edge_offsets[0] ^= 1;
    assert_ne!(m2.topology_checksum(), base_sum);

    let mut m3 = csr.clone();
    m3.node_edge_entries[0].0 ^= 1;
    assert_ne!(m3.topology_checksum(), base_sum);

    let mut m4 = csr.clone();
    m4.node_edge_entries[0].1 ^= 1;
    assert_ne!(m4.topology_checksum(), base_sum);

    let mut m5 = csr.clone();
    m5.edge_node_offsets[0] ^= 1;
    assert_ne!(m5.topology_checksum(), base_sum);

    let mut m6 = csr.clone();
    m6.edge_node_entries[0].0 ^= 1;
    assert_ne!(m6.topology_checksum(), base_sum);

    let mut m7 = csr.clone();
    m7.edge_kinds[0] ^= 1;
    assert_ne!(m7.topology_checksum(), base_sum);
}

#[test]
fn packed_csr_delta_overlays_and_kind_filtering() {
    let (_tmp, _store, mut csr) = build_sample_csr();
    let node_a = csr.key_to_node_ord["file:a.rs"];
    let node_b = csr.key_to_node_ord["file:b.rs"];

    let oob_node = u32::try_from(csr.node_ids.len()).unwrap();
    assert!(csr.edges_for_node(oob_node).is_empty());
    assert_eq!(csr.edge_kind_of(999), edge_kind::UNKNOWN);
    assert_ne!(csr.edge_kind_of(0), edge_kind::UNKNOWN);

    let e_add_1 = csr.apply_add_edge(
        "e_delta_1".to_owned(),
        edge_kind::IDX_DEP,
        2,
        40,
        &[(node_b, 2), (node_a, 1)],
    );
    let e_add_2 = csr.apply_add_edge(
        "e_delta_2".to_owned(),
        edge_kind::IDX_CALL,
        1,
        10,
        &[(node_a, 1), (node_b, 2)],
    );
    assert_eq!(
        (csr.edge_kind_of(e_add_1), csr.edge_kind_of(e_add_2)),
        (edge_kind::IDX_DEP, edge_kind::IDX_CALL)
    );
    assert_eq!(
        csr.effective_nodes_for_edge(e_add_1),
        &[(node_a, 1), (node_b, 2)]
    );

    let dep_edges = csr.edges_for_node_of_kind(node_a, edge_kind::IDX_DEP);
    assert_eq!(dep_edges.len(), 2);
    assert!(
        dep_edges.iter().any(|&(e, _)| e == e_add_1)
            && !dep_edges.iter().any(|&(e, _)| e == e_add_2)
    );

    assert!(csr.apply_delete_edge(e_add_1) && !csr.apply_delete_edge(e_add_1));
    assert!(csr.effective_nodes_for_edge(e_add_1).is_empty());
    let dep_after = csr.edges_for_node_of_kind(node_a, edge_kind::IDX_DEP);
    assert_eq!(dep_after.len(), 1);

    assert!(csr.apply_delete_edge(dep_after[0].0));
    assert!(
        csr.edges_for_node_of_kind(node_a, edge_kind::IDX_DEP)
            .is_empty()
    );
}

#[test]
fn packed_csr_rejects_dangling_incidence_edge_and_node_ids() {
    let (_tmp, store, csr) = build_sample_csr();
    store
        .conn()
        .execute_batch("PRAGMA foreign_keys = OFF;")
        .unwrap();
    store
        .conn()
        .execute(
            "INSERT INTO incidence (edge_id, node_id, position) VALUES ('missing_e', ?1, 0)",
            rusqlite::params![csr.node_ids[0]],
        )
        .unwrap();
    assert!(PackedCsrGraph::from_sqlite(&store).is_err());

    store
        .conn()
        .execute("DELETE FROM incidence WHERE edge_id = 'missing_e'", [])
        .unwrap();
    store
        .conn()
        .execute(
            "INSERT INTO incidence (edge_id, node_id, position) VALUES (?1, 'missing_n', 9)",
            rusqlite::params![csr.edge_ids[0]],
        )
        .unwrap();
    assert!(PackedCsrGraph::from_sqlite(&store).is_err());
}
