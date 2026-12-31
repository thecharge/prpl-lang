//! Integration tests for `prpl-mcp` NDJSON JSON-RPC 2.0 server, tools, resources,
//! canonicalized root jail (`-32602`), and 256 KiB response size cap.

use prpl_mcp::{McpConfig, McpServer, protocol, run_stdio_loop};
use prpl_test_support::{ManifestBuilder, TempWorkspace};
use serde_json::{Value, json};
use std::io::Cursor;

fn build_workspace() -> TempWorkspace {
    let ws = TempWorkspace::new("prpl-mcp-test");
    let manifest = ManifestBuilder::new("demo", "0.1.0").level(2).build_toml();
    ws.write_file("pkg.toml", &manifest);
    ws.write_file(
        "main.prpl",
        "export fn add(a: int, b: int): int { return a + b }\n",
    );
    ws.write_file("math_test.prpl", "test `adds` { assert(1 + 2 == 3) }\n");
    ws.write_file(
        "proof.prpl",
        "prove `nonneg` {\n    let x: int = any()\n    assert(x == x, `reflexive`)\n}\n",
    );
    ws
}

fn call(server: &mut McpServer, req: Value) -> Value {
    let line = serde_json::to_string(&req).unwrap();
    drop(req);
    server
        .handle_line(&line)
        .expect("expected JSON-RPC response")
}

#[test]
fn ndjson_stdio_round_trip_initialize_tools_and_resources() {
    let ws = build_workspace();
    let cfg = McpConfig::new(ws.path(), 10_000).unwrap();
    let mut server = McpServer::new(cfg);

    let input = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"}),
        json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}),
    ]
    .iter()
    .map(|v| serde_json::to_string(v).unwrap())
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";

    let mut out = Vec::new();
    run_stdio_loop(&mut server, Cursor::new(input.as_bytes()), &mut out).unwrap();
    let lines: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    // Notification produces no response; 4 requests -> 4 responses.
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], "prpl-mcp");
    let tool_names: Vec<&str> = lines[1]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "prpl_check",
        "prpl_test_cached",
        "prpl_prove",
        "prpl_sec",
        "prpl_sig",
        "prpl_graph_triage",
        "prpl_graph_analyze",
        "prpl_graph_debt",
        "prpl_lsp_query",
    ] {
        assert!(tool_names.contains(&expected), "missing tool {expected}");
    }
    assert_eq!(lines[2]["result"]["resources"].as_array().unwrap().len(), 3);
    assert_eq!(lines[3]["id"], 4);
}

#[test]
fn tools_check_test_cached_prove_sec_sig_graph_and_lsp() {
    let ws = build_workspace();
    let cfg = McpConfig::new(ws.path(), 15_000).unwrap();
    let mut server = McpServer::new(cfg);

    let check = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "prpl_check", "arguments": {"path": "main.prpl"}}}),
    );
    assert_eq!(check["result"]["structuredContent"]["ok"], true);

    let test1 = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 11, "method": "tools/call", "params": {"name": "prpl_test_cached", "arguments": {"path": "math_test.prpl"}}}),
    );
    assert_eq!(test1["result"]["structuredContent"]["ok"], true);
    assert_eq!(
        test1["result"]["structuredContent"]["cache_status"],
        "RedChanged"
    );

    let test2 = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 12, "method": "tools/call", "params": {"name": "prpl_test_cached", "arguments": {"path": "math_test.prpl"}}}),
    );
    assert_eq!(
        test2["result"]["structuredContent"]["cache_status"],
        "GreenHit"
    );

    let prove = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 13, "method": "tools/call", "params": {"name": "prpl_prove", "arguments": {"path": "proof.prpl"}}}),
    );
    assert_eq!(prove["result"]["structuredContent"]["ok"], true);

    let sec = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 14, "method": "tools/call", "params": {"name": "prpl_sec", "arguments": {"path": "main.prpl"}}}),
    );
    assert_eq!(sec["result"]["structuredContent"]["ok"], true);

    let sig = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 15, "method": "tools/call", "params": {"name": "prpl_sig", "arguments": {"path": "."}}}),
    );
    assert!(
        sig["result"]["structuredContent"]["signature"]
            .as_str()
            .unwrap()
            .contains("export fn add")
    );

    for (idx, name) in [
        (16, "prpl_graph_triage"),
        (17, "prpl_graph_analyze"),
        (18, "prpl_graph_debt"),
    ] {
        let resp = call(
            &mut server,
            json!({"jsonrpc": "2.0", "id": idx, "method": "tools/call", "params": {"name": name, "arguments": {}}}),
        );
        assert_eq!(resp["result"]["isError"], false, "{name}: {resp}");
    }

    let lsp = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 19, "method": "tools/call", "params": {"name": "prpl_lsp_query", "arguments": {"path": "main.prpl", "line": 0, "character": 10}}}),
    );
    assert!(lsp["result"]["structuredContent"]["uri"].as_str().is_some());
}

#[test]
fn resources_read_manifest_diag_and_kb() {
    let ws = build_workspace();
    let cfg = McpConfig::new(ws.path(), 10_000).unwrap();
    let mut server = McpServer::new(cfg);

    let manifest = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 20, "method": "resources/read", "params": {"uri": "prpl://workspace/manifest"}}),
    );
    assert!(
        manifest["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("name = \"demo\"")
    );

    let diag = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 21, "method": "resources/read", "params": {"uri": "prpl://diag/E001"}}),
    );
    assert!(
        diag["result"]["contents"][0]["text"]
            .as_str()
            .unwrap()
            .contains("E001")
    );

    let kb = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 22, "method": "resources/read", "params": {"uri": "prpl://kb/print"}}),
    );
    assert!(kb["result"]["contents"][0]["text"].as_str().is_some());
}

#[test]
fn root_jail_rejects_parent_traversal_and_symlink_escape_with_32602() {
    let ws = build_workspace();
    let outside = TempWorkspace::new("prpl-mcp-outside");
    outside.write_file("secret.prpl", "let secret = 42\n");

    let cfg = McpConfig::new(ws.path(), 10_000).unwrap();
    let mut server = McpServer::new(cfg);

    // Parent directory traversal -> -32602
    let trav = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 30, "method": "tools/call", "params": {"name": "prpl_check", "arguments": {"path": "../secret.prpl"}}}),
    );
    assert_eq!(trav["error"]["code"], protocol::ERR_INVALID_PARAMS);

    // Out-of-root absolute path -> -32602
    let abs = call(
        &mut server,
        json!({"jsonrpc": "2.0", "id": 31, "method": "tools/call", "params": {"name": "prpl_check", "arguments": {"path": outside.path().join("secret.prpl").to_str().unwrap()}}}),
    );
    assert_eq!(abs["error"]["code"], protocol::ERR_INVALID_PARAMS);

    // Symlink escape -> -32602
    #[cfg(unix)]
    {
        let link = ws.path().join("escape.prpl");
        std::os::unix::fs::symlink(outside.path().join("secret.prpl"), &link).unwrap();
        let esc = call(
            &mut server,
            json!({"jsonrpc": "2.0", "id": 32, "method": "tools/call", "params": {"name": "prpl_check", "arguments": {"path": "escape.prpl"}}}),
        );
        assert_eq!(esc["error"]["code"], protocol::ERR_INVALID_PARAMS);
    }
}

#[test]
fn response_size_cap_truncates_oversized_payloads() {
    let huge = "x".repeat(300_000);
    let resp = protocol::ok_response(&json!(99), &json!({"blob": huge}));
    let capped = protocol::cap_response_size(resp, prpl_mcp::MAX_RESPONSE_BYTES);
    let encoded = serde_json::to_string(&capped).unwrap();
    assert!(encoded.len() <= prpl_mcp::MAX_RESPONSE_BYTES);
    assert_eq!(capped["result"]["truncated"], true);
}
