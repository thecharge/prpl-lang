use super::*;
use crate::graph::HyperGraph;
use crate::sqlite_store::SqliteHyperGraph;
use prpl_constants::graph::{EDGE_IDX_CALL, EDGE_IDX_FILE, EDGE_IDX_FN};
use prpl_test_support::TempWorkspace;
use serde_json::json;

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/graph_adapters")
        .join(name)
}

fn read_fixture(name: &str) -> String {
    let p = fixture_path(name);
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("failed to read fixture '{}': {e}", p.display()))
}

fn populated_store(ws: &TempWorkspace) -> SqliteHyperGraph {
    let db = ws.path().join("query_cli_test.sqlite");
    let mut store = SqliteHyperGraph::open(&db).expect("open store");
    let mut graph = HyperGraph::new();
    graph.add_edge(
        &[
            EDGE_IDX_FILE,
            "file:src/main.rs",
            "lang:rust",
            "dir:src",
            "file_sha:abc",
            "loc_bucket:ok",
        ],
        20,
        0,
    );
    graph.add_edge(
        &[EDGE_IDX_FN, "file:src/main.rs", "fn:src/main.rs::main"],
        3,
        12,
    );
    graph.add_edge(
        &[
            EDGE_IDX_CALL,
            "fn:src/main.rs::main",
            "fn:src/main.rs::helper",
        ],
        1,
        0,
    );
    store.flush_graph(&graph).expect("flush graph");
    store
}

#[test]
fn query_builtin_views_and_format_table() {
    let ws = TempWorkspace::new("query_cli_builtin");
    let store = populated_store(&ws);
    let out = execute_query(
        &store,
        "SELECT file, name, cyclomatic FROM v_functions ORDER BY name",
        &QueryOptions::default(),
    )
    .expect("query v_functions");
    assert_eq!(out.columns, vec!["file", "name", "cyclomatic"]);
    assert_eq!(out.row_count, 1);
    assert_eq!(out.rows[0][0], json!("src/main.rs"));
    assert_eq!(out.rows[0][1], json!("src/main.rs::main"));
    assert_eq!(out.rows[0][2], json!(3));

    let table = format_table(&out);
    assert!(table.contains("file"));
    assert!(table.contains("src/main.rs::main"));
    assert!(table.contains("(1 rows,"));
}

#[test]
fn query_allows_with_explain_and_values() {
    let store = SqliteHyperGraph::open_in_memory().expect("in-memory store");
    let w = execute_query(
        &store,
        "WITH nums(x) AS (VALUES (1), (2)) SELECT x FROM nums ORDER BY x",
        &QueryOptions::default(),
    )
    .expect("WITH query");
    assert_eq!(w.row_count, 2);

    let v =
        execute_query(&store, "VALUES (42, 'ok')", &QueryOptions::default()).expect("VALUES query");
    assert_eq!(v.row_count, 1);
    assert_eq!(v.rows[0][0], json!(42));

    let e = execute_query(
        &store,
        "EXPLAIN QUERY PLAN SELECT id FROM nodes LIMIT 1",
        &QueryOptions::default(),
    )
    .expect("EXPLAIN query");
    assert!(e.row_count >= 1);
}

#[test]
fn external_temp_view_creates_and_overrides_builtin_view() {
    let ws = TempWorkspace::new("query_cli_views");
    let store = populated_store(&ws);
    let views_dir = ws.path().join("views");
    std::fs::create_dir_all(&views_dir).expect("mkdir views");
    ws.write_file(
        "views/01_custom.sql",
        &read_fixture("view_custom_and_override.sql"),
    );
    let opts = QueryOptions {
        views_dir: Some(views_dir),
        limit: Some(10),
        ..QueryOptions::default()
    };
    let custom = execute_query(&store, "SELECT name FROM v_custom_fns", &opts)
        .expect("query custom temp view");
    assert_eq!(custom.row_count, 1);
    assert_eq!(custom.rows[0][0], json!("src/main.rs::main"));

    let overridden = execute_query(
        &store,
        "SELECT file, name, cyclomatic FROM v_functions",
        &opts,
    )
    .expect("query overridden temp view");
    assert_eq!(overridden.row_count, 1);
    assert_eq!(overridden.rows[0][0], json!("overridden"));
    assert_eq!(overridden.rows[0][1], json!("custom_fn"));
    assert_eq!(overridden.rows[0][2], json!(99));
}

#[test]
fn rejects_write_ddl_and_pragma_statements_fail_closed() {
    let ws = TempWorkspace::new("query_cli_reject_writes");
    let store = populated_store(&ws);
    let bad_queries = [
        "DELETE FROM nodes",
        "DROP TABLE nodes",
        "UPDATE edges SET samples = 0",
        "INSERT INTO nodes(id, key) VALUES ('x', X'00')",
        "ALTER TABLE nodes ADD COLUMN extra TEXT",
        "PRAGMA query_only = OFF",
        "VACUUM",
        "REINDEX",
        "ATTACH DATABASE ':memory:' AS extra",
        "SELECT 1; DROP TABLE nodes",
        "EXPLAIN DELETE FROM nodes",
    ];
    for sql in bad_queries {
        let err = execute_query(&store, sql, &QueryOptions::default())
            .expect_err(&format!("expected failure for: {sql}"));
        assert!(!err.is_empty());
    }
    let check = execute_query(
        &store,
        "SELECT COUNT(*) FROM nodes",
        &QueryOptions::default(),
    )
    .expect("nodes intact");
    assert!(check.rows[0][0].as_i64().unwrap_or(0) > 0);
}

#[test]
fn rejects_non_temp_ddl_and_dml_in_view_files() {
    let ws = TempWorkspace::new("query_cli_bad_view");
    let store = populated_store(&ws);
    let views_dir = ws.path().join("bad_views");
    std::fs::create_dir_all(&views_dir).expect("mkdir bad_views");

    for fixture in [
        "bad_view_non_temp.sql",
        "bad_view_drop.sql",
        "bad_view_temp_table.sql",
        "bad_view_dml_body.sql",
    ] {
        let sub = views_dir.join(fixture.trim_end_matches(".sql"));
        std::fs::create_dir_all(&sub).expect("mkdir sub");
        std::fs::write(sub.join(fixture), read_fixture(fixture)).expect("write view");
        let opts = QueryOptions {
            views_dir: Some(sub),
            ..QueryOptions::default()
        };
        let err = execute_query(&store, "SELECT 1", &opts)
            .expect_err(&format!("expected view rejection for {fixture}"));
        assert!(!err.is_empty());
    }
}
