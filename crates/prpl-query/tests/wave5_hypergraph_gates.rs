#![forbid(unsafe_code)]
//! Integration tests for Wave 5 hypergraph gates (#2, #4, #5, #8).

use prpl_query::repo_index::{
    CANONICAL_BACKENDS, gate_backend_parity_matrix, gate_embedded_parity_and_safety,
    gate_perf_telemetry_budget, gate_security_boundary_dominance, index_repo,
    record_embedded_chip_run, record_parity_run, record_perf_run,
};
use prpl_query::{SqliteHyperGraph, uuid_v7};
use std::fs;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("prpl-wave5-{tag}-{}", uuid_v7()));
        fs::create_dir_all(&p).expect("create temp dir");
        Self(p)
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

fn write_rel(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write fixture");
}

fn index_temp_repo(root: &Path) -> SqliteHyperGraph {
    let db_path = root.join("hypergraph.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).expect("open sqlite hypergraph");
    index_repo(&mut store, root).expect("index temp repo");
    store
}

#[test]
fn gate_security_boundary_catches_validator_bypass_and_missing_cloexec() {
    let dir = TempDir::new("sec-bad");
    write_rel(
        dir.path(),
        "crates/demo/src/handler.rs",
        r"
pub fn http_handle_upload(req: &str) {
    bypass_helper(req);
}
fn bypass_helper(req: &str) {
    exec_untrusted(req);
}
fn exec_untrusted(_cmd: &str) {}
",
    );
    write_rel(
        dir.path(),
        "runtime/c11/bad_sock.c",
        r#"
int open_raw(void) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    send(fd, "hi", 2, 0);
    return fd;
}
"#,
    );
    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_security_boundary_dominance(&store, &mut violations).expect("gate #2");

    assert!(
        violations
            .iter()
            .any(|v| v.rule == "security_boundary_dominance"),
        "expected validator bypass violation: {violations:?}"
    );
    assert!(
        violations.iter().any(|v| v.rule == "socket_cloexec"),
        "expected missing SOCK_CLOEXEC violation: {violations:?}"
    );
    assert!(
        violations.iter().any(|v| v.rule == "socket_nosignal"),
        "expected missing MSG_NOSIGNAL violation: {violations:?}"
    );
}

#[test]
fn gate_security_boundary_accepts_validated_paths_and_hardened_sockets() {
    let dir = TempDir::new("sec-good");
    write_rel(
        dir.path(),
        "crates/demo/src/safe_handler.rs",
        r"
pub fn http_handle_query(req: &str) {
    validate_request(req);
    exec_untrusted(req);
}
fn validate_request(_req: &str) {}
fn exec_untrusted(_cmd: &str) {}
",
    );
    write_rel(
        dir.path(),
        "runtime/c11/good_sock.c",
        r#"
int open_safe(void) {
    int fd = socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    send(fd, "hi", 2, MSG_NOSIGNAL);
    return fd;
}
"#,
    );
    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_security_boundary_dominance(&store, &mut violations).expect("gate #2");
    assert!(
        violations.is_empty(),
        "expected 0 violations on validated/hardened code: {violations:?}"
    );
}

#[test]
fn gate_backend_parity_fails_closed_on_divergent_sha_and_missing_backend() {
    let dir = TempDir::new("parity-bad");
    write_rel(
        dir.path(),
        "tooling/standards/parity_matrix.toml",
        r#"
[parity]
required_backends = ["vm-tree", "vm-slab", "c11-o0", "c11-o3", "llvm", "cranelift", "wasm", "embedded-rv32"]
require_recorded_runs = false

[[features]]
id = "core.arithmetic"
backends = ["vm-tree", "vm-slab", "c11-o0", "c11-o3", "llvm", "cranelift", "wasm", "embedded-rv32"]
"#,
    );
    let store = index_temp_repo(dir.path());

    // Record 7 matching backends and 1 divergent backend, plus test missing backend on another feature.
    for &backend in &CANONICAL_BACKENDS[..7] {
        record_parity_run(&store, "core.arithmetic", backend, "sha_aaa111", 100)
            .expect("record parity");
    }
    record_parity_run(
        &store,
        "core.arithmetic",
        "embedded-rv32",
        "sha_bbb222",
        100,
    )
    .expect("record divergent parity");

    record_parity_run(&store, "core.records", "vm-tree", "sha_ccc333", 100)
        .expect("record partial parity");

    let mut violations = Vec::new();
    gate_backend_parity_matrix(&store, dir.path(), &mut violations).expect("gate #4");
    assert!(
        violations
            .iter()
            .any(|v| v.rule == "backend_parity_divergence" && v.subject == "core.arithmetic"),
        "expected divergence violation: {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.rule == "backend_parity_missing_coverage"
                && v.subject.starts_with("core.records::")),
        "expected missing backend violation: {violations:?}"
    );
}

#[test]
fn gate_backend_parity_passes_when_all_eight_backends_agree() {
    let dir = TempDir::new("parity-good");
    write_rel(
        dir.path(),
        "tooling/standards/parity_matrix.toml",
        r#"
[parity]
required_backends = ["vm-tree", "vm-slab", "c11-o0", "c11-o3", "llvm", "cranelift", "wasm", "embedded-rv32"]
require_recorded_runs = true

[[features]]
id = "core.arithmetic"
backends = ["vm-tree", "vm-slab", "c11-o0", "c11-o3", "llvm", "cranelift", "wasm", "embedded-rv32"]
"#,
    );
    let store = index_temp_repo(dir.path());
    for &backend in CANONICAL_BACKENDS {
        record_parity_run(&store, "core.arithmetic", backend, "sha_identical", 50)
            .expect("record parity");
    }
    let mut violations = Vec::new();
    gate_backend_parity_matrix(&store, dir.path(), &mut violations).expect("gate #4");
    assert!(
        violations.is_empty(),
        "unexpected violations: {violations:?}"
    );
}

#[test]
fn gate_embedded_parity_catches_injected_hazards_and_stale_receipt() {
    let dir = TempDir::new("embed-bad");
    write_rel(
        dir.path(),
        "crates/prpl-backend-c11/c_src/embedded_bad.c",
        r"
#ifdef PRPL_EMBEDDED_NO_STD
#define setjmp(jb) 0
void bad_alloc(void) {
    void *p = prpl_arena_alloc(64);
    *(char *)p = 1;
}
void bad_scope(void) {
    prpl_scope_begin(&s);
    return;
}
#ifdef PRPL_EMBEDDED_NO_FLOAT
double bad_math(double x) {
    return sin(x);
}
#endif
struct __attribute__((packed)) BadPacked { int8_t raw[16]; };
#endif
",
    );
    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_embedded_parity_and_safety(&store, Some("closure_expected_123"), &mut violations)
        .expect("gate #5");

    assert!(
        violations
            .iter()
            .any(|v| v.detail.contains("unchecked_alloc_after_stub_setjmp")),
        "expected unchecked_alloc_after_stub_setjmp: {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.detail.contains("missing_scope_end_rewind")),
        "expected missing_scope_end_rewind: {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.detail.contains("excluded_math_call")),
        "expected excluded_math_call: {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.detail.contains("packed_i8_array")),
        "expected packed_i8_array: {violations:?}"
    );
    assert!(
        violations.iter().any(|v| v.rule == "embedded_chip_receipt"),
        "expected missing embedded_chip_receipt: {violations:?}"
    );

    // Recording a fresh matching ASan+UBSan + nm -u clean receipt clears the receipt violation.
    record_embedded_chip_run(&store, "closure_expected_123", "asan_ubsan", "clean", 1000)
        .expect("record embedded chip run");
    let mut after = Vec::new();
    gate_embedded_parity_and_safety(&store, Some("closure_expected_123"), &mut after)
        .expect("gate #5 after receipt");
    assert!(
        !after.iter().any(|v| v.rule == "embedded_chip_receipt"),
        "fresh receipt should clear embedded_chip_receipt: {after:?}"
    );
}

#[test]
fn gate_perf_telemetry_rejects_rss_regression_and_prpl_inline_bloat() {
    let dir = TempDir::new("perf-bad");
    write_rel(
        dir.path(),
        "benchmarks/perf_baselines.toml",
        r#"
[budget]
max_regression_pct = 10.0
max_inline_fn_lines = 5
max_non_static_const_table_elems = 8

[[baselines]]
benchmark = "http_ping"
metric = "rss_kb"
baseline_value = 1000
"#,
    );
    write_rel(
        dir.path(),
        "crates/prpl-backend-c11/c_src/bloated_inline.c",
        r"
PRPL_INLINE int64_t bloated_fn(int64_t x) {
    int64_t a = x + 1;
    int64_t b = a + 2;
    int64_t c = b + 3;
    int64_t d = c + 4;
    int64_t e = d + 5;
    return e;
}
int table_spill(int i) {
    const int tbl[10] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10};
    return tbl[i];
}
",
    );

    let store = index_temp_repo(dir.path());
    // Synthetic +12% RSS regression (1120 vs baseline 1000).
    record_perf_run(&store, "http_ping", "rss_kb", 1120).expect("record perf run");

    let mut violations = Vec::new();
    gate_perf_telemetry_budget(&store, dir.path(), &mut violations).expect("gate #8");

    assert!(
        violations
            .iter()
            .any(|v| v.rule == "perf_telemetry_budget" && v.subject == "http_ping::rss_kb"),
        "expected +12% RSS regression violation: {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.rule == "codegen_guard" && v.detail.contains("always_inline_bloat")),
        "expected PRPL_INLINE bloat violation: {violations:?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.rule == "codegen_guard" && v.detail.contains("rodata_const_table")),
        "expected non-static const table violation: {violations:?}"
    );
}

#[test]
fn gate_perf_telemetry_accepts_within_budget_and_clean_codegen() {
    let dir = TempDir::new("perf-good");
    write_rel(
        dir.path(),
        "benchmarks/perf_baselines.toml",
        r#"
[budget]
max_regression_pct = 10.0
max_inline_fn_lines = 10
max_non_static_const_table_elems = 8

[[baselines]]
benchmark = "http_ping"
metric = "rss_kb"
baseline_value = 1000
"#,
    );
    write_rel(
        dir.path(),
        "crates/prpl-backend-c11/c_src/clean_inline.c",
        r"
PRPL_INLINE int64_t tiny_fn(int64_t x) {
    return x + 1;
}
int table_rodata(int i) {
    static const int tbl[10] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10};
    return tbl[i];
}
",
    );

    let store = index_temp_repo(dir.path());
    // +5% RSS is within 10% budget.
    record_perf_run(&store, "http_ping", "rss_kb", 1050).expect("record perf run");

    let mut violations = Vec::new();
    gate_perf_telemetry_budget(&store, dir.path(), &mut violations).expect("gate #8");
    assert!(
        violations.is_empty(),
        "unexpected violations: {violations:?}"
    );
}

#[test]
fn wave5_gates_have_zero_false_positives_on_live_c11_and_policies() {
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = TempDir::new("live-clean");
    let db_path = dir.path().join("live_check.sqlite");
    let mut store = SqliteHyperGraph::open(&db_path).expect("open sqlite");
    let opts = prpl_query::repo_index::IndexOptions {
        include_dirs: vec![
            "crates/prpl-backend-c11/c_src".to_string(),
            "runtime/c11".to_string(),
        ],
        ..prpl_query::repo_index::IndexOptions::default()
    };
    prpl_query::repo_index::index_repo_with_options(&mut store, &workspace_root, &opts)
        .expect("index live c11 dirs");

    let mut violations = Vec::new();
    gate_security_boundary_dominance(&store, &mut violations).expect("gate #2 live");
    gate_backend_parity_matrix(&store, &workspace_root, &mut violations).expect("gate #4 live");
    // Fresh temporary DB has 0 executed `run:parity` observations, so fail-closed
    // `require_recorded_runs = true` rightly emits `backend_parity_missing_coverage`.
    violations.retain(|v| v.rule != "backend_parity_missing_coverage");
    gate_embedded_parity_and_safety(&store, None, &mut violations).expect("gate #5 live");
    gate_perf_telemetry_budget(&store, &workspace_root, &mut violations).expect("gate #8 live");
    assert!(
        violations.is_empty(),
        "live repo must have 0 Wave 5 gate false positives: {violations:?}"
    );
}
