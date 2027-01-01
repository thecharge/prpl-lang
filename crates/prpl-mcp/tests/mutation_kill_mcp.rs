//! Targeted mutation-killing tests for `prpl-mcp` (`jail`, `lib`, `protocol`, `resources`, `tools`).

use prpl_mcp::jail::{canonicalize_root, resolve_jailed_path};
use prpl_mcp::protocol::{ERR_INTERNAL, ERR_INVALID_PARAMS, cap_response_size, ok_response};
use prpl_mcp::{McpConfig, McpServer, run_stdio_loop};
use prpl_query::{SqliteHyperGraph, default_repo_hypergraph_path};
use prpl_test_support::TempWorkspace;
use serde_json::{Value, json};
use std::io::{self, BufRead, Cursor, Read, Write};

const FIXTURE_VALID: &str = include_str!("../../../assets/prpl/mut_group_c/valid_fn.prpl");
const FIXTURE_PARSE_ERR: &str = include_str!("../../../assets/prpl/mut_group_c/parse_error.prpl");
const FIXTURE_TYPE_ERR: &str = include_str!("../../../assets/prpl/mut_group_c/type_error.prpl");
const FIXTURE_MIXED_TEST: &str = include_str!("../../../assets/prpl/mut_group_c/mixed_test.prpl");

fn rpc(server: &mut McpServer, req: &Value) -> Value {
    let line = serde_json::to_string(req).expect("serialize req");
    server.handle_line(&line).expect("expected response")
}

struct FailingReader;

impl Read for FailingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("read boom"))
    }
}

impl BufRead for FailingReader {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        Err(io::Error::other("fill_buf boom"))
    }

    fn consume(&mut self, _amt: usize) {}
}

struct CountingWriter {
    fail_on_write_call: Option<usize>,
    fail_on_flush: bool,
    write_calls: usize,
    flush_calls: usize,
    buf: Vec<u8>,
}

impl CountingWriter {
    fn new(fail_on_write_call: Option<usize>, fail_on_flush: bool) -> Self {
        Self {
            fail_on_write_call,
            fail_on_flush,
            write_calls: 0,
            flush_calls: 0,
            buf: Vec::new(),
        }
    }
}

impl Write for CountingWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.write_calls += 1;
        if self.fail_on_write_call == Some(self.write_calls) {
            return Err(io::Error::other("write boom"));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_calls += 1;
        if self.fail_on_flush {
            return Err(io::Error::other("flush boom"));
        }
        Ok(())
    }
}

#[test]
fn jail_canonicalize_and_resolve_edge_cases() {
    let ws = TempWorkspace::new("mcp-jail-mut");
    let file_path = ws.write_file("sub/inside.prpl", FIXTURE_VALID);
    ws.write_file("root_file.prpl", FIXTURE_VALID);

    assert!(canonicalize_root(&ws.path().join("no_such_dir")).is_err());
    let file_err = canonicalize_root(&file_path).expect_err("file is not a dir");
    assert_eq!(file_err.kind(), io::ErrorKind::NotADirectory);

    let root = canonicalize_root(ws.path()).expect("canonical root");
    let empty_err = resolve_jailed_path(&root, "").expect_err("empty rejected");
    assert_eq!(empty_err.code, ERR_INVALID_PARAMS);

    let nul_err = resolve_jailed_path(&root, "root\0file.prpl").expect_err("nul rejected");
    assert_eq!(nul_err.code, ERR_INVALID_PARAMS);

    // Traversal with `..` must fail even when the normalized target stays inside root.
    let parent_err =
        resolve_jailed_path(&root, "sub/../root_file.prpl").expect_err("parent dir rejected");
    assert_eq!(parent_err.code, ERR_INVALID_PARAMS);

    let missing_err = resolve_jailed_path(&root, "missing.prpl").expect_err("missing rejected");
    assert_eq!(missing_err.code, ERR_INVALID_PARAMS);

    // Absolute path outside root must fail with ERR_INVALID_PARAMS.
    let outside = TempWorkspace::new("mcp-jail-outside");
    let out_file = outside.write_file("escape.prpl", FIXTURE_VALID);
    let escape_err = resolve_jailed_path(&root, out_file.to_str().expect("utf8"))
        .expect_err("outside absolute path rejected");
    assert_eq!(escape_err.code, ERR_INVALID_PARAMS);

    // Absolute path inside root succeeds.
    let ok_abs = resolve_jailed_path(&root, file_path.to_str().expect("utf8"))
        .expect("inside absolute path allowed");
    assert_eq!(ok_abs, file_path.canonicalize().expect("canon"));
}

#[test]
fn lib_config_blank_line_and_stdio_io_errors() {
    let ws = TempWorkspace::new("mcp-lib-mut");
    assert!(McpConfig::new(&ws.path().join("missing"), 5000).is_err());

    let cfg = McpConfig::new(ws.path(), 5000).expect("cfg");
    let mut server = McpServer::new(cfg);
    assert!(server.handle_line("   \t\r\n").is_none());

    let ping = format!(
        "{}\n",
        serde_json::to_string(&json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}))
            .expect("serialize ping")
    );

    let mut ok_writer = CountingWriter::new(None, false);
    run_stdio_loop(&mut server, Cursor::new(ping.as_bytes()), &mut ok_writer).expect("loop ok");
    assert_eq!(ok_writer.flush_calls, 1);

    let mut ok_writer2 = CountingWriter::new(None, false);
    assert!(run_stdio_loop(&mut server, FailingReader, &mut ok_writer2).is_err());

    let mut fail_w1 = CountingWriter::new(Some(1), false);
    assert!(run_stdio_loop(&mut server, Cursor::new(ping.as_bytes()), &mut fail_w1).is_err());

    let mut fail_w2 = CountingWriter::new(Some(2), false);
    assert!(run_stdio_loop(&mut server, Cursor::new(ping.as_bytes()), &mut fail_w2).is_err());

    let mut fail_flush = CountingWriter::new(None, true);
    assert!(run_stdio_loop(&mut server, Cursor::new(ping.as_bytes()), &mut fail_flush).is_err());
}

#[test]
fn protocol_cap_response_size_exact_boundary() {
    let resp = ok_response(&json!(7), &json!({"ok": true}));
    let exact_len = serde_json::to_string(&resp).expect("ser").len();
    let capped = cap_response_size(resp.clone(), exact_len);
    assert_eq!(capped, resp);
    assert!(capped["result"].get("truncated").is_none());
}

#[test]
fn resources_error_paths_and_kb_filtering() {
    let ws = TempWorkspace::new("mcp-res-mut");
    let cfg = McpConfig::new(ws.path(), 5000).expect("cfg");
    let mut server = McpServer::new(cfg);

    let missing_uri = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "resources/read", "params": {}}),
    );
    assert_eq!(missing_uri["error"]["code"], ERR_INVALID_PARAMS);

    let missing_manifest = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "resources/read", "params": {"uri": "prpl://workspace/manifest"}}),
    );
    assert_eq!(missing_manifest["error"]["code"], ERR_INVALID_PARAMS);

    let bad_diag = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": "prpl://diag/Z999"}}),
    );
    assert_eq!(bad_diag["error"]["code"], ERR_INVALID_PARAMS);

    let empty_kb = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "resources/read", "params": {"uri": "prpl://kb/   "}}),
    );
    assert_eq!(empty_kb["error"]["code"], ERR_INVALID_PARAMS);

    let no_match_kb = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 5, "method": "resources/read", "params": {"uri": "prpl://kb/zzz_nonexistent_topic_xyz"}}),
    );
    assert_eq!(no_match_kb["error"]["code"], ERR_INVALID_PARAMS);

    // Broad query must be capped to 10 entries.
    let broad_kb = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 6, "method": "resources/read", "params": {"uri": "prpl://kb/a"}}),
    );
    let broad_text = broad_kb["result"]["contents"][0]["text"]
        .as_str()
        .expect("kb text");
    let broad_arr: Vec<Value> = serde_json::from_str(broad_text).expect("kb json");
    assert_eq!(broad_arr.len(), 10);

    // Title-only needle ("first") kills title.to_ascii_lowercase -> to_ascii_uppercase and filter removal.
    let title_kb = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 7, "method": "resources/read", "params": {"uri": "prpl://kb/FIRST"}}),
    );
    let title_text = title_kb["result"]["contents"][0]["text"]
        .as_str()
        .expect("title text");
    let title_arr: Vec<Value> = serde_json::from_str(title_text).expect("title json");
    assert!(!title_arr.is_empty());
    assert!(title_arr.len() < 10);
    assert!(title_arr.iter().all(|e| {
        e["title"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains("first")
            || e["summary"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase()
                .contains("first")
    }));
}

#[test]
fn tools_error_paths_and_check_test_counts() {
    let ws = TempWorkspace::new("mcp-tools-mut");
    ws.write_file("valid.prpl", FIXTURE_VALID);
    ws.write_file("parse_err.prpl", FIXTURE_PARSE_ERR);
    ws.write_file("type_err.prpl", FIXTURE_TYPE_ERR);
    ws.write_file("mixed_test.prpl", FIXTURE_MIXED_TEST);
    let cfg = McpConfig::new(ws.path(), 15_000).expect("cfg");
    let mut server = McpServer::new(cfg);

    let no_name = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {}}),
    );
    assert_eq!(no_name["error"]["code"], ERR_INVALID_PARAMS);

    for tool in [
        "prpl_check",
        "prpl_test_cached",
        "prpl_prove",
        "prpl_sec",
        "prpl_lsp_query",
    ] {
        let missing_arg = rpc(
            &mut server,
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": {}}}),
        );
        assert_eq!(missing_arg["error"]["code"], ERR_INVALID_PARAMS);

        let missing_file = rpc(
            &mut server,
            &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": tool, "arguments": {"path": "nope.prpl"}}}),
        );
        assert_eq!(missing_file["error"]["code"], ERR_INVALID_PARAMS);
    }

    let chk_type = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "prpl_check", "arguments": {"path": "type_err.prpl"}}}),
    );
    assert_eq!(chk_type["result"]["structuredContent"]["ok"], false);
    assert!(
        !chk_type["result"]["structuredContent"]["diagnostics"]
            .as_array()
            .expect("diags")
            .is_empty()
    );

    let chk_parse = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "prpl_check", "arguments": {"path": "parse_err.prpl"}}}),
    );
    assert_eq!(chk_parse["result"]["structuredContent"]["ok"], false);

    // 1 pass + 1 fail kills filter removal and saturating_sub -> saturating_add.
    let mixed = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "prpl_test_cached", "arguments": {"path": "mixed_test.prpl"}}}),
    );
    let sc = &mixed["result"]["structuredContent"];
    assert_eq!(sc["ok"], false);
    assert_eq!(sc["passed"], 1);
    assert_eq!(sc["failed"], 1);
}

#[test]
fn tools_prove_and_sec_error_paths() {
    let ws = TempWorkspace::new("mcp-prove-sec-mut");
    ws.write_file("valid.prpl", FIXTURE_VALID);
    ws.write_file("parse_err.prpl", FIXTURE_PARSE_ERR);
    ws.write_file("type_err.prpl", FIXTURE_TYPE_ERR);
    let cfg = McpConfig::new(ws.path(), 15_000).expect("cfg");
    let mut server = McpServer::new(cfg);

    let prove_parse = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "prpl_prove", "arguments": {"path": "parse_err.prpl"}}}),
    );
    assert_eq!(prove_parse["result"]["structuredContent"]["ok"], false);
    assert!(
        prove_parse["result"]["structuredContent"]
            .get("diagnostics")
            .is_some()
    );

    let prove_type = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "prpl_prove", "arguments": {"path": "type_err.prpl"}}}),
    );
    assert_eq!(prove_type["result"]["structuredContent"]["ok"], false);
    assert!(
        prove_type["result"]["structuredContent"]
            .get("diagnostics")
            .is_some()
    );

    let sec_parse = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": "prpl_sec", "arguments": {"path": "parse_err.prpl"}}}),
    );
    assert_eq!(sec_parse["result"]["structuredContent"]["ok"], false);

    let sec_ok = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "prpl_sec", "arguments": {"path": "valid.prpl"}}}),
    );
    assert_eq!(sec_ok["result"]["structuredContent"]["ok"], true);
}

#[test]
fn tools_sig_and_lsp_paths() {
    let ws = TempWorkspace::new("mcp-sig-lsp-mut");
    ws.write_file("valid.prpl", FIXTURE_VALID);
    let cfg = McpConfig::new(ws.path(), 15_000).expect("cfg");
    let mut server = McpServer::new(cfg);

    let sig_missing_dir = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "prpl_sig", "arguments": {"path": "no_dir"}}}),
    );
    assert_eq!(sig_missing_dir["error"]["code"], ERR_INVALID_PARAMS);

    let sig_no_manifest = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "prpl_sig", "arguments": {}}}),
    );
    assert_eq!(sig_no_manifest["error"]["code"], ERR_INVALID_PARAMS);

    ws.write_file(prpl_constants::MANIFEST_FILE, "");
    let sig_empty_manifest = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "prpl_sig", "arguments": {}}}),
    );
    assert_eq!(sig_empty_manifest["error"]["code"], ERR_INVALID_PARAMS);

    let lsp_res = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "prpl_lsp_query", "arguments": {"path": "valid.prpl", "line": 0, "character": 10}}}),
    );
    let lsp_sc = &lsp_res["result"]["structuredContent"];
    assert!(lsp_sc.get("notifications").is_some());
    assert!(lsp_sc.get("hover").is_some());
}

#[test]
fn tools_hypergraph_indexed_and_corrupt() {
    let ws = TempWorkspace::new("mcp-graph-mut");
    let cfg = McpConfig::new(ws.path(), 15_000).expect("cfg");
    let mut server = McpServer::new(cfg);

    for tool in ["prpl_graph_triage", "prpl_graph_analyze", "prpl_graph_debt"] {
        let res = rpc(
            &mut server,
            &json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": tool, "arguments": {}}}),
        );
        assert_eq!(res["result"]["structuredContent"]["indexed"], false);
    }

    let db_path = default_repo_hypergraph_path(server.root());
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).expect("mkdir .prpl");
    }
    let db = SqliteHyperGraph::open(&db_path).expect("open valid db");
    drop(db);
    ws.write_file("Cargo.toml", "");

    let triage_ok = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "prpl_graph_triage", "arguments": {"limit": 5}}}),
    );
    assert_eq!(
        triage_ok["result"]["structuredContent"]["indexed"], true,
        "unexpected triage response: {triage_ok}"
    );

    let analyze_ok = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "prpl_graph_analyze", "arguments": {}}}),
    );
    assert!(
        analyze_ok["result"]["structuredContent"]
            .get("indexed")
            .is_none(),
        "unexpected analyze response: {analyze_ok}"
    );

    let debt_ok = rpc(
        &mut server,
        &json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "prpl_graph_debt", "arguments": {"mode": "split"}}}),
    );
    assert!(
        debt_ok["result"]["structuredContent"]
            .get("indexed")
            .is_none(),
        "unexpected debt response: {debt_ok}"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o000))
            .expect("chmod 000");
        for tool in ["prpl_graph_triage", "prpl_graph_analyze", "prpl_graph_debt"] {
            let res = rpc(
                &mut server,
                &json!({"jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": {"name": tool, "arguments": {}}}),
            );
            assert_eq!(res["error"]["code"], ERR_INTERNAL);
        }
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o600))
            .expect("chmod 600");
    }
}
