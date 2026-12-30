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
    "gate-rust",
    "gate-runtime-c11",
    "gate-conformance-examples",
    "gate-embedded-gpu-cluster",
    "gate-coverage",
    "gate-mutations",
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

    let digest = SqliteHyperGraph::paths_closure_digest(root, &["VERSION".to_owned()]).unwrap();
    for gate in ALL_RELEASE_GATES {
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
    assert_eq!(ready.evidence, EvidenceLevel::Proved);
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
    assert_eq!(initial.evidence, EvidenceLevel::Tested);

    init_release_plan_git_repo(root, &store);
    let ready = compute_release_plan(&mut store, root, "HEAD~1", "comp1").unwrap();
    assert_ready_release_plan(&ready);

    std::fs::remove_file(root.join("dist/v1.2.3/SHA256SUMS.txt")).unwrap();
    let missing_dist = compute_release_plan(&mut store, root, "HEAD~1", "comp1").unwrap();
    assert!(missing_dist.requires_package_rebuild && !missing_dist.ready_to_release);
    assert_eq!(missing_dist.evidence, EvidenceLevel::Tested);

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"9.9.9\"\n",
    )
    .unwrap();
    let failed = compute_release_plan(&mut store, root, "HEAD~1", "comp1").unwrap();
    assert!(!failed.gates_passed && failed.gate_violations > 0 && !failed.ready_to_release);
    assert_eq!(failed.evidence, EvidenceLevel::Failed);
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
