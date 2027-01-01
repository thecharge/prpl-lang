use super::*;
use crate::repo_index::{IndexOptions, index_repo_with_options};
use crate::sqlite_store::SqliteHyperGraph;
use prpl_constants::graph::EDGE_IDX_FN;
use prpl_test_support::TempWorkspace;

fn read_fixture(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/graph_adapters")
        .join(name);
    std::fs::read_to_string(&p)
        .unwrap_or_else(|e| panic!("failed to read fixture '{}': {e}", p.display()))
}

#[test]
fn validate_adapter_command_rejects_shells_and_traversal() {
    for bad in [
        "",
        "   ",
        "sh",
        "bash",
        "BASH",
        "zsh",
        "dash",
        "cmd",
        "cmd.exe",
        "powershell",
        "pwsh",
        "../evil",
        "/bin/sh",
        "dir/tool",
        "dir\\tool",
    ] {
        assert!(
            validate_adapter_command(bad).is_err(),
            "expected rejection for '{bad}'"
        );
    }
    for ok in ["python3", "my-go-adapter", "tree_sitter_index"] {
        assert!(
            validate_adapter_command(ok).is_ok(),
            "expected acceptance for '{ok}'"
        );
    }
}

#[test]
fn parse_adapter_ndjson_validates_and_rejects_malformed() {
    let valid = read_fixture("valid_ndjson.ndjson");
    let edges = parse_adapter_ndjson(&valid, "go-custom").expect("valid ndjson");
    assert_eq!(edges.len(), 2);
    assert_eq!(edges[0].edge, EDGE_IDX_FN);
    assert_eq!(edges[1].nodes.len(), 2);

    for bad in [
        "{not json}",
        r#"{"edge": "", "nodes": ["a"]}"#,
        r#"{"edge": "idx:fn", "nodes": []}"#,
        r#"{"edge": "idx:fn", "nodes": ["file:a", ""]}"#,
    ] {
        assert!(
            parse_adapter_ndjson(bad, "go-custom").is_err(),
            "expected error for '{bad}'"
        );
    }
}

#[test]
fn prepare_adapters_enforces_opt_in_fail_closed() {
    let ws = TempWorkspace::new("adapters_opt_in");
    ws.write_file("adapters/go.toml", &read_fixture("go_extend.toml"));

    let skipped = prepare_adapters(ws.path(), false, None).expect("skip without opt-in");
    assert!(skipped.manifests.is_empty());
    assert_eq!(skipped.skipped, 1);

    let err = prepare_adapters(ws.path(), false, Some(&ws.path().join("adapters")))
        .expect_err("explicit adapter-dir without allow_adapters must fail");
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);

    let loaded = prepare_adapters(ws.path(), true, None).expect("load with opt-in");
    assert_eq!(loaded.manifests.len(), 1);
    assert_eq!(loaded.manifests[0].id, "go-custom");
}

#[test]
fn index_repo_extend_and_override_adapters() {
    let ws = TempWorkspace::new("adapters_extend_override");
    ws.write_file("src/main.go", &read_fixture("sample_main.go"));
    ws.write_file("src/lib.rs", &read_fixture("sample_lib.rs"));
    ws.write_file("adapters/go_adapter.py", &read_fixture("go_adapter.py"));
    ws.write_file(
        "adapters/override_rs_adapter.py",
        &read_fixture("override_rs_adapter.py"),
    );
    ws.write_file("adapters/01_go.toml", &read_fixture("go_extend.toml"));
    ws.write_file(
        "adapters/02_rs_override.toml",
        &read_fixture("rs_override.toml"),
    );

    let db = ws.path().join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db).expect("open store");
    let opts = IndexOptions {
        allow_adapters: true,
        ..IndexOptions::default()
    };
    let summary = index_repo_with_options(&mut store, ws.path(), &opts).expect("index repo");
    assert_eq!(summary.adapters_skipped, 0);
    assert_eq!(summary.adapter_edges, 3);

    let fns = crate::query_cli::execute_query(
        &store,
        "SELECT name FROM v_functions ORDER BY name",
        &crate::query_cli::QueryOptions::default(),
    )
    .expect("query v_functions");
    let names: Vec<String> = fns
        .rows
        .iter()
        .filter_map(|r| r[0].as_str().map(str::to_owned))
        .collect();
    assert!(names.contains(&"src/main.go::main".to_owned()));
    assert!(names.contains(&"src/lib.rs::adapter_only".to_owned()));
    assert!(
        !names.iter().any(|n| n.contains("builtin_fn")),
        "override mode must skip built-in Rust extractor; got {names:?}"
    );
}
