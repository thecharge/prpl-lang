#![forbid(unsafe_code)]
//! Integration tests for hypergraph regression prevention gates (#1, #6, #7).

use prpl_query::repo_index::{
    gate_c11_lock_blocking_io, gate_ci_workflow_contracts, gate_ir_wildcard_exhaustiveness,
    gate_test_spawn_raii, index_repo,
};
use prpl_query::{SqliteHyperGraph, uuid_v7};
use std::fs;
use std::path::{Path, PathBuf};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("prpl-reg-gates-{}", uuid_v7()));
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
fn gate_ir_wildcard_rejects_silent_empty_false_and_ok_unit() {
    let dir = TempDir::new();
    write_rel(
        dir.path(),
        "crates/demo/src/bad_ir.rs",
        r"
pub fn emit_stmt(s: PirStmt) {
    match s {
        PirStmt::Let => {}
        _ => {}
    }
}
pub fn check_expr(e: PirExpr) -> bool {
    match e {
        PirExpr::Lit => true,
        _ => false,
    }
}
pub fn lower_ssa(op: SsaOp) -> Result<(), &'static str> {
    match op {
        SsaOp::Nop => Ok(()),
        _ => Ok(()),
    }
}
pub fn walk_type(t: TypeExpr) {
    match t {
        TypeExpr::Int => {}
        _ => (),
    }
}
pub fn check_stmt(s: Stmt) -> bool {
    match s {
        Stmt::Return => true,
        _ => { false }
    }
}
pub fn lower_expr(e: Expr) -> Result<(), &'static str> {
    match e {
        Expr::Var => Ok(()),
        _ => { Ok(()) }
    }
}
",
    );
    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_ir_wildcard_exhaustiveness(&store, &mut violations).expect("gate #1");
    assert_eq!(violations.len(), 6, "expected 6 violations: {violations:?}");
    assert!(
        violations
            .iter()
            .all(|v| v.rule == "ir_wildcard_exhaustiveness")
    );
}

#[test]
fn gate_ir_wildcard_accepts_exhaustive_and_explicit_error_arms() {
    let dir = TempDir::new();
    write_rel(
        dir.path(),
        "crates/demo/src/good_ir.rs",
        r#"
pub fn exhaustive(s: PirStmt) -> i32 {
    match s {
        PirStmt::Let => 1,
        PirStmt::Ret => 2,
    }
}
pub fn fail_closed(e: PirExpr) -> Result<(), &'static str> {
    match e {
        PirExpr::Lit => Ok(()),
        _ => Err("unsupported pir expr"),
    }
}
pub fn non_ir_enum(x: Option<i32>) {
    match x {
        Some(_) => {}
        _ => {}
    }
}
"#,
    );
    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_ir_wildcard_exhaustiveness(&store, &mut violations).expect("gate #1");
    assert!(
        violations.is_empty(),
        "unexpected violations: {violations:?}"
    );
}

#[test]
fn gate_ci_workflow_accepts_live_cross_release_workflow() {
    let dir = TempDir::new();
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let wf = fs::read_to_string(workspace_root.join(".github/workflows/cross-release.yml"))
        .expect("read live cross-release.yml");
    let policy = fs::read_to_string(workspace_root.join("tooling/standards/ci_policy.toml"))
        .expect("read live ci_policy.toml");
    write_rel(dir.path(), ".github/workflows/cross-release.yml", &wf);
    write_rel(dir.path(), "tooling/standards/ci_policy.toml", &policy);

    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_ci_workflow_contracts(&store, &mut violations).expect("gate #6");
    assert!(
        violations.is_empty(),
        "live cross-release.yml must have 0 violations: {violations:?}"
    );
}

#[test]
fn gate_ci_workflow_rejects_all_six_negative_controls() {
    let cases: [(&str, &str, &str); 6] = [
        (
            "ci_trigger_lock",
            ".github/workflows/cross-release.yml",
            "name: Release\non:\n  push:\n    branches: [main]\n  workflow_dispatch:\njobs:\n  b:\n    runs-on: ubuntu-latest\n    steps:\n      - run: echo ok\n",
        ),
        (
            "ci_context_scope",
            ".github/workflows/ci.yml",
            "name: CI\non:\n  workflow_dispatch:\njobs:\n  b:\n    runs-on: ${{ runner.os }}\n    steps:\n      - if: ${{ secrets.TOKEN != '' }}\n        run: echo ok\n",
        ),
        (
            "ci_retired_runner",
            ".github/workflows/ci.yml",
            "name: CI\non:\n  workflow_dispatch:\njobs:\n  b:\n    runs-on: macos-14\n    steps:\n      - run: echo ok\n",
        ),
        (
            "ci_action_sha_pin",
            ".github/workflows/ci.yml",
            "name: CI\non:\n  workflow_dispatch:\njobs:\n  b:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n",
        ),
        (
            "ci_inputs_in_run",
            ".github/workflows/ci.yml",
            "name: CI\non:\n  workflow_dispatch:\njobs:\n  b:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |\n          echo \"${{ inputs.target }}\"\n",
        ),
        (
            "ci_no_clobber",
            ".github/workflows/ci.yml",
            "name: CI\non:\n  workflow_dispatch:\njobs:\n  b:\n    runs-on: ubuntu-latest\n    steps:\n      - run: gh release upload v1.0 dist.tar.gz --clobber\n",
        ),
    ];

    for (expected_rule, rel, yaml) in cases {
        let dir = TempDir::new();
        write_rel(dir.path(), rel, yaml);
        let store = index_temp_repo(dir.path());
        let mut violations = Vec::new();
        gate_ci_workflow_contracts(&store, &mut violations).expect("gate #6");
        assert!(
            violations.iter().any(|v| v.rule == expected_rule),
            "expected rule `{expected_rule}` for {rel}, got {violations:?}"
        );
    }
}

#[test]
fn gate_test_spawn_rejects_bare_spawn_and_accepts_child_guard() {
    let dir = TempDir::new();
    write_rel(
        dir.path(),
        "tests/unguarded_spawn.rs",
        r#"
use std::process::Command;
fn start_server() {
    let _child = Command::new("sleep").arg("1").spawn().unwrap();
}
"#,
    );
    write_rel(
        dir.path(),
        "tests/guarded_spawn.rs",
        r#"
use std::process::Command;
fn start_server() {
    let _guard = ChildGuard::new(Command::new("sleep").arg("1").spawn().unwrap());
    std::thread::scope(|s| {
        s.spawn(|| 42);
    });
}
"#,
    );

    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_test_spawn_raii(&store, &mut violations).expect("gate #7a");
    assert_eq!(violations.len(), 1, "expected 1 violation: {violations:?}");
    assert_eq!(violations[0].rule, "test_spawn_raii");
    assert_eq!(violations[0].subject, "tests/unguarded_spawn.rs");
}

#[test]
fn gate_c11_lock_rejects_mutex_held_recv_and_accepts_unlocked_io() {
    let dir = TempDir::new();
    write_rel(
        dir.path(),
        "crates/prpl-backend-c11/c_src/bad_lock_io.c",
        r"
void bad_reader(int fd, char *buf) {
    pthread_mutex_lock(&g_mu);
    recv(fd, buf, 64, 0);
    pthread_mutex_unlock(&g_mu);
}
",
    );
    write_rel(
        dir.path(),
        "crates/prpl-backend-c11/c_src/good_lock_io.c",
        r"
void good_reader(int fd, char *buf) {
    pthread_mutex_lock(&g_mu);
    int copy_fd = fd;
    pthread_mutex_unlock(&g_mu);
    recv(copy_fd, buf, 64, 0);
}
",
    );

    let store = index_temp_repo(dir.path());
    let mut violations = Vec::new();
    gate_c11_lock_blocking_io(&store, &mut violations).expect("gate #7b");
    assert_eq!(violations.len(), 1, "expected 1 violation: {violations:?}");
    assert_eq!(violations[0].rule, "c11_lock_blocking_io");
    assert_eq!(
        violations[0].subject,
        "crates/prpl-backend-c11/c_src/bad_lock_io.c"
    );
    assert!(violations[0].detail.contains("recv"));
}
