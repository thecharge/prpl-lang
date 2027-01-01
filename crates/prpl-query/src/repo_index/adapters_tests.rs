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

#[test]
fn adapter_large_ndjson_over_128kb_does_not_deadlock() {
    let ws = TempWorkspace::new("adapters_large_ndjson");
    ws.write_file("src/large.go", &read_fixture("sample_main.go"));
    ws.write_file(
        "adapters/large_ndjson_adapter.py",
        &read_fixture("large_ndjson_adapter.py"),
    );
    ws.write_file(
        "adapters/large_ndjson.toml",
        &read_fixture("large_ndjson.toml"),
    );

    let db = ws.path().join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db).expect("open store");
    let opts = IndexOptions {
        allow_adapters: true,
        ..IndexOptions::default()
    };
    let summary = index_repo_with_options(&mut store, ws.path(), &opts)
        .expect("large >128KB NDJSON adapter must complete without deadlocking");
    assert_eq!(summary.adapter_edges, 1800);
}

#[test]
fn walker_indexes_go_pkg_dir_and_skips_wasm_pack_pkg() {
    let ws = TempWorkspace::new("walker_go_pkg");
    ws.write_file("pkg/match/matcher.go", &read_fixture("sample_main.go"));
    ws.write_file("web/pkg/glue.js", "export const x = 1;\n");
    ws.write_file("pkg/wasm_out/pkg/package.json", "{}\n");
    ws.write_file("pkg/wasm_out/pkg/app_bg.wasm", "wasm");
    ws.write_file("pkg/wasm_out/pkg/app.go", &read_fixture("sample_main.go"));
    ws.write_file("adapters/go_adapter.py", &read_fixture("go_adapter.py"));
    ws.write_file("adapters/go.toml", &read_fixture("go_extend.toml"));

    let db = ws.path().join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db).expect("open store");
    let opts = IndexOptions {
        allow_adapters: true,
        ..IndexOptions::default()
    };
    let summary = index_repo_with_options(&mut store, ws.path(), &opts).expect("index go pkg");
    assert_eq!(summary.adapter_edges, 2);

    let files = crate::query_cli::execute_query(
        &store,
        "SELECT path FROM v_files ORDER BY path",
        &crate::query_cli::QueryOptions::default(),
    )
    .expect("query v_files");
    let paths: Vec<String> = files
        .rows
        .iter()
        .filter_map(|r| r[0].as_str().map(str::to_owned))
        .collect();
    assert!(
        paths.contains(&"pkg/match/matcher.go".to_owned()),
        "Go pkg/ directory must be indexed; got {paths:?}"
    );
    assert!(
        !paths.iter().any(|p| p.starts_with("web/pkg/")),
        "web/pkg must remain skipped; got {paths:?}"
    );
    assert!(
        !paths.iter().any(|p| p.starts_with("pkg/wasm_out/pkg/")),
        "wasm-pack pkg/ output must remain skipped; got {paths:?}"
    );
}

#[test]
fn sbom_vex_adapter_indexes_sbom_vex_and_flags_missing_justification() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ws = TempWorkspace::new("adapters_sbom_vex");
    ws.write_file(
        "adapters/sbom_vex.toml",
        &std::fs::read_to_string(repo_root.join("adapters/sbom_vex.toml")).unwrap(),
    );
    ws.write_file(
        "adapters/sbom_vex_adapter.py",
        &std::fs::read_to_string(repo_root.join("adapters/sbom_vex_adapter.py")).unwrap(),
    );
    for fixture in [
        "clean_cyclonedx.json",
        "clean_openvex.json",
        "invalid_openvex_missing_justification.json",
    ] {
        let src = std::fs::read_to_string(repo_root.join("assets/sbom_vex").join(fixture)).unwrap();
        ws.write_file(&format!("security/{fixture}"), &src);
    }
    ws.write_file("security/other.json", r#"{"hello":"world"}"#);

    let db = ws.path().join("graph.sqlite");
    let mut store = SqliteHyperGraph::open(&db).expect("open store");
    let opts = IndexOptions {
        allow_adapters: true,
        ..IndexOptions::default()
    };
    let summary = index_repo_with_options(&mut store, ws.path(), &opts).expect("index sbom/vex");
    // 2 idx:sbom_pkg + 2 clean idx:vex_status + 1 invalid idx:vex_status + 1 idx:vex_violation = 6
    assert_eq!(summary.adapter_edges, 6);

    let violations = store
        .execute_readonly_hql(
            "SELECT CAST(n1.key AS TEXT) AS file, CAST(n2.key AS TEXT) AS rule, CAST(n3.key AS TEXT) AS vuln \
             FROM incidence i0 \
             JOIN nodes n0 ON n0.id = i0.node_id AND i0.position = 0 AND n0.key = CAST('idx:vex_violation' AS BLOB) \
             JOIN incidence i1 ON i1.edge_id = i0.edge_id AND i1.position = 1 \
             JOIN nodes n1 ON n1.id = i1.node_id \
             JOIN incidence i2 ON i2.edge_id = i0.edge_id AND i2.position = 2 \
             JOIN nodes n2 ON n2.id = i2.node_id \
             JOIN incidence i3 ON i3.edge_id = i0.edge_id AND i3.position = 3 \
             JOIN nodes n3 ON n3.id = i3.node_id",
            100,
            100_000,
        )
        .expect("query idx:vex_violation");
    assert_eq!(violations.len(), 1);
    assert_eq!(
        violations[0]["rule"].as_str(),
        Some("rule:VEX-MISSING-JUSTIFICATION")
    );
    assert_eq!(violations[0]["vuln"].as_str(), Some("vuln:CVE-2026-99999"));
}
