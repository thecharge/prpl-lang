use super::{gate_backend_parity_matrix, index_parity_matrix, record_parity_run};
use crate::graph::HyperGraph;
use crate::sqlite_store::SqliteHyperGraph;
use std::fs;
use std::path::{Path, PathBuf};

const TWO_FEATURE_MATRIX_STRICT: &str = r#"
[parity]
required_backends = ["vm-tree", "vm-slab", "c11-o0"]
require_recorded_runs = true

[[features]]
id = "core.arithmetic"
backends = ["vm-tree", "vm-slab", "c11-o0"]

[[features]]
id = "core.control_flow"
backends = ["vm-tree", "vm-slab", "c11-o0"]
"#;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("prpl_parity_{tag}_{}", crate::uuid_v7()));
        fs::create_dir_all(&dir).expect("mkdir temp");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn setup_store(root: &Path, matrix_toml: &str) -> SqliteHyperGraph {
    let toml_path = root.join("tooling/standards/parity_matrix.toml");
    fs::create_dir_all(toml_path.parent().expect("parent")).expect("mkdir");
    fs::write(&toml_path, matrix_toml).expect("write matrix");

    let mut store = SqliteHyperGraph::open(&root.join("graph.sqlite")).expect("open store");
    let mut batch = HyperGraph::new();
    index_parity_matrix(&mut store, root, &mut batch).expect("index matrix");
    store.flush_graph(&batch).expect("flush batch");
    store
}

#[test]
fn zero_recorded_runs_fails_when_require_recorded_runs_is_true() {
    let dir = TempDir::new("zero-runs");
    let store = setup_store(dir.path(), TWO_FEATURE_MATRIX_STRICT);
    let mut violations = Vec::new();
    gate_backend_parity_matrix(&store, dir.path(), &mut violations).expect("gate");

    assert_eq!(violations.len(), 2, "got {violations:?}");
    assert!(
        violations
            .iter()
            .any(|v| v.rule == "backend_parity_missing_coverage" && v.subject == "core.arithmetic"),
        "expected core.arithmetic missing coverage: {violations:?}"
    );
    assert!(
        violations.iter().any(
            |v| v.rule == "backend_parity_missing_coverage" && v.subject == "core.control_flow"
        ),
        "expected core.control_flow missing coverage: {violations:?}"
    );
}

#[test]
fn absent_required_feature_fails_even_when_other_features_have_runs() {
    let dir = TempDir::new("absent-feature");
    let store = setup_store(dir.path(), TWO_FEATURE_MATRIX_STRICT);

    for backend in ["vm-tree", "vm-slab", "c11-o0"] {
        record_parity_run(&store, "core.arithmetic", backend, "sha_ok", 10).expect("record");
    }

    let mut violations = Vec::new();
    gate_backend_parity_matrix(&store, dir.path(), &mut violations).expect("gate");
    assert_eq!(violations.len(), 1, "got {violations:?}");
    assert_eq!(violations[0].rule, "backend_parity_missing_coverage");
    assert_eq!(violations[0].subject, "core.control_flow");
}

#[test]
fn missing_single_backend_fails_closed() {
    let dir = TempDir::new("missing-backend");
    let store = setup_store(dir.path(), TWO_FEATURE_MATRIX_STRICT);

    for backend in ["vm-tree", "vm-slab", "c11-o0"] {
        record_parity_run(&store, "core.arithmetic", backend, "sha_ok", 10).expect("record");
    }
    for backend in ["vm-tree", "vm-slab"] {
        record_parity_run(&store, "core.control_flow", backend, "sha_ok", 10).expect("record");
    }

    let mut violations = Vec::new();
    gate_backend_parity_matrix(&store, dir.path(), &mut violations).expect("gate");
    assert_eq!(violations.len(), 1, "got {violations:?}");
    assert_eq!(violations[0].rule, "backend_parity_missing_coverage");
    assert_eq!(violations[0].subject, "core.control_flow::c11-o0");
}

#[test]
fn conflicting_backend_outputs_fails_closed() {
    let dir = TempDir::new("conflicting-outputs");
    let store = setup_store(dir.path(), TWO_FEATURE_MATRIX_STRICT);

    for backend in ["vm-tree", "vm-slab", "c11-o0"] {
        record_parity_run(&store, "core.arithmetic", backend, "sha_ok", 10).expect("record");
    }
    record_parity_run(&store, "core.control_flow", "vm-tree", "sha_a", 10).expect("record");
    record_parity_run(&store, "core.control_flow", "vm-slab", "sha_a", 10).expect("record");
    record_parity_run(&store, "core.control_flow", "c11-o0", "sha_b", 10).expect("record");

    let mut violations = Vec::new();
    gate_backend_parity_matrix(&store, dir.path(), &mut violations).expect("gate");
    assert_eq!(violations.len(), 1, "got {violations:?}");
    assert_eq!(violations[0].rule, "backend_parity_divergence");
    assert_eq!(violations[0].subject, "core.control_flow");
}

#[test]
fn complete_matching_observations_pass() {
    let dir = TempDir::new("complete-pass");
    let store = setup_store(dir.path(), TWO_FEATURE_MATRIX_STRICT);

    for feature in ["core.arithmetic", "core.control_flow"] {
        for backend in ["vm-tree", "vm-slab", "c11-o0"] {
            record_parity_run(&store, feature, backend, "sha_identical", 10).expect("record");
        }
    }

    let mut violations = Vec::new();
    gate_backend_parity_matrix(&store, dir.path(), &mut violations).expect("gate");
    assert!(
        violations.is_empty(),
        "unexpected violations: {violations:?}"
    );
}
