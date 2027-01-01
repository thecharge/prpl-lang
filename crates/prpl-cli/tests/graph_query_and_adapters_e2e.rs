#![forbid(unsafe_code)]
//! End-to-end CLI tests for `prpl graph query` and external language indexer adapters (`Task 18.13`).

use prpl_test_support::TempWorkspace;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn read_fixture(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/graph_adapters")
        .join(name);
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("failed to read fixture '{}': {e}", p.display()))
}

fn prpl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_prpl"))
}

fn run_graph(dir: &Path, args: &[&str]) -> Output {
    let mut full = Vec::with_capacity(args.len() + 1);
    full.push("graph");
    full.extend_from_slice(args);
    Command::new(prpl_bin())
        .current_dir(dir)
        .args(&full)
        .output()
        .expect("spawn prpl graph")
}

fn run_graph_json(dir: &Path, args: &[&str]) -> Value {
    let out = run_graph(dir, args);
    assert!(
        out.status.success(),
        "graph {args:?} failed ({:?}): {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(&stdout)
        .unwrap_or_else(|err| panic!("invalid JSON from graph {args:?} ({err}): {stdout}"))
}

#[test]
fn graph_index_with_external_adapter_and_readonly_query_with_views() {
    let ws = TempWorkspace::new("graph_query_adapters_e2e");
    ws.write_file("src/main.go", &read_fixture("sample_main.go"));
    ws.write_file("adapters/go_adapter.py", &read_fixture("go_adapter.py"));
    ws.write_file("adapters/go.toml", &read_fixture("go_extend.toml"));
    ws.write_file("views/go_summary.sql", &read_fixture("view_go_summary.sql"));
    let db = ws.path().join("graph.sqlite");
    let db_str = db.to_string_lossy().into_owned();
    let views_str = ws.path().join("views").to_string_lossy().into_owned();

    let skipped = run_graph_json(ws.path(), &["index", "--db", &db_str, "--json"]);
    assert_eq!(skipped["adapters_skipped"].as_u64(), Some(1));
    assert_eq!(skipped["adapter_edges"].as_u64(), Some(0));

    std::fs::remove_file(&db).expect("remove db");
    let indexed = run_graph_json(
        ws.path(),
        &["index", "--db", &db_str, "--allow-adapters", "--json"],
    );
    assert_eq!(indexed["adapters_skipped"].as_u64(), Some(0));
    assert_eq!(indexed["adapter_edges"].as_u64(), Some(2));

    let queried = run_graph_json(
        ws.path(),
        &[
            "query",
            "--db",
            &db_str,
            "--views",
            &views_str,
            "--json",
            "SELECT file, name, cyclomatic FROM v_go_summary",
        ],
    );
    assert_eq!(queried["row_count"].as_u64(), Some(1));
    assert_eq!(queried["rows"][0][0].as_str(), Some("src/main.go"));
    assert_eq!(queried["rows"][0][1].as_str(), Some("src/main.go::main"));
    assert_eq!(queried["rows"][0][2].as_i64(), Some(2));

    let calls = run_graph_json(
        ws.path(),
        &[
            "query",
            "--db",
            &db_str,
            "--json",
            "SELECT caller_name, callee_name FROM v_calls",
        ],
    );
    assert_eq!(calls["row_count"].as_u64(), Some(1));
    assert_eq!(calls["rows"][0][0].as_str(), Some("fn:src/main.go::main"));
    assert_eq!(calls["rows"][0][1].as_str(), Some("fn:src/main.go::helper"));
}

#[test]
fn graph_query_rejects_drop_table_and_preserves_nodes() {
    let ws = TempWorkspace::new("graph_query_readonly_e2e");
    ws.write_file("src/lib.rs", &read_fixture("sample_lib.rs"));
    let db = ws.path().join("graph.sqlite");
    let db_str = db.to_string_lossy().into_owned();
    let _ = run_graph_json(ws.path(), &["index", "--db", &db_str, "--json"]);

    let drop_out = run_graph(ws.path(), &["query", "--db", &db_str, "DROP TABLE nodes"]);
    assert!(
        !drop_out.status.success(),
        "DROP TABLE nodes must fail closed"
    );

    let count = run_graph_json(
        ws.path(),
        &[
            "query",
            "--db",
            &db_str,
            "--json",
            "SELECT COUNT(*) AS cnt FROM nodes",
        ],
    );
    assert!(count["rows"][0][0].as_i64().unwrap_or(0) > 0);
}
