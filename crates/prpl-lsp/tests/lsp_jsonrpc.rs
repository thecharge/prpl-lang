//! JSON-RPC LSP integration test suite for `prpl-lsp` (`Task 9.1`, `B-TOOL-1`).

use prpl_lsp::{LspServer, read_lsp_frame, write_lsp_frame};
use serde_json::json;
use std::io::Cursor;

#[test]
fn lsp_full_lifecycle_diagnostics_quickfix_and_shutdown() {
    let kb = r#"[{"id":"basics","title":"print","summary":"Prints formatted text to standard output."}]"#;
    let mut srv = LspServer::with_kb_json(Some(kb));

    let init = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}
    }));
    assert_eq!(init[0]["result"]["serverInfo"]["name"], "prpl-lsp");
    assert_eq!(init[0]["result"]["capabilities"]["renameProvider"], true);

    let bad_uri = "file:///bad.prpl";
    let open_bad = srv.handle_message(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": bad_uri, "text": "let count = 0\ncount += 1\n" } }
    }));
    assert_eq!(open_bad[0]["method"], "textDocument/publishDiagnostics");
    assert_eq!(open_bad[0]["params"]["diagnostics"][0]["code"], "E003");

    let actions = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 2, "method": "textDocument/codeAction",
        "params": { "textDocument": { "uri": bad_uri } }
    }));
    assert!(!actions[0]["result"].as_array().unwrap().is_empty());

    let a_uri = "file:///a.prpl";
    let b_uri = "file:///b.prpl";
    let _ = srv.handle_message(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": a_uri, "text": "fn helper(x:int):int{\nreturn x+1\n}\n" } }
    }));
    let _ = srv.handle_message(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": b_uri, "text": "print(helper(5))\n" } }
    }));
    assert_workspace_lsp_features(&mut srv, a_uri, b_uri);

    let mut wire = Vec::new();
    write_lsp_frame(
        &mut wire,
        &json!({"jsonrpc": "2.0", "id": 9, "method": "shutdown"}),
    )
    .unwrap();
    let decoded = read_lsp_frame(&mut Cursor::new(wire)).unwrap().unwrap();
    let _ = srv.handle_message(&decoded);
    assert!(srv.is_shutdown());
}

fn assert_workspace_lsp_features(srv: &mut LspServer, a_uri: &str, b_uri: &str) {
    let comp = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "textDocument/completion",
        "params": { "textDocument": { "uri": b_uri }, "position": { "line": 0, "character": 6 } }
    }));
    let labels: Vec<&str> = comp[0]["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(
        labels.contains(&"helper") && labels.contains(&"print") && labels.contains(&"std/bits")
    );

    let hover = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 4, "method": "textDocument/hover",
        "params": { "textDocument": { "uri": b_uri }, "position": { "line": 0, "character": 2 } }
    }));
    assert!(
        hover[0]["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("print")
    );

    let def = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 5, "method": "textDocument/definition",
        "params": { "textDocument": { "uri": b_uri }, "position": { "line": 0, "character": 8 } }
    }));
    assert_eq!(def[0]["result"]["uri"], a_uri);

    let syms = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 6, "method": "textDocument/documentSymbol",
        "params": { "textDocument": { "uri": a_uri } }
    }));
    assert_eq!(syms[0]["result"][0]["name"], "helper");

    let ren = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 7, "method": "textDocument/rename",
        "params": { "textDocument": { "uri": b_uri }, "position": { "line": 0, "character": 8 }, "newName": "inc_one" }
    }));
    let changes = ren[0]["result"]["changes"].as_object().unwrap();
    assert!(changes.contains_key(a_uri) && changes.contains_key(b_uri));

    let fmt = srv.handle_message(&json!({
        "jsonrpc": "2.0", "id": 8, "method": "textDocument/formatting",
        "params": { "textDocument": { "uri": a_uri } }
    }));
    assert!(
        fmt[0]["result"][0]["newText"]
            .as_str()
            .unwrap()
            .contains("fn helper(x: int): int {")
    );
}

#[test]
fn task_17_3_cross_crate_stdlib_catalog_and_embedded_kb_consistency() {
    // 1. Default LspServer embeds docs/kb.json regardless of CWD
    let mut srv = LspServer::default();
    let uri = "file:///catalog.prpl";
    srv.handle_message(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": uri, "languageId": "prpl", "version": 1,
                "text": "mem.\nboard.\nqueue.\njson.\nstats.\n@\nlet xs = [1, 2]\nxs.\n"
            }
        }
    }));

    let labels = |srv: &mut LspServer, line: u32, ch: u32| -> Vec<String> {
        let resp = srv.handle_message(&json!({
            "jsonrpc": "2.0", "id": 100 + line, "method": "textDocument/completion",
            "params": { "textDocument": { "uri": uri }, "position": { "line": line, "character": ch } }
        }));
        resp[0]["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v["label"].as_str().map(ToOwned::to_owned))
            .collect()
    };

    // Reconciled canonical members (zero stale mem.ring / board.new / json.stringify / stats.stdev)
    let mem_items = labels(&mut srv, 0, 4);
    assert!(mem_items.contains(&"limit".to_owned()) && mem_items.contains(&"rss_bytes".to_owned()));
    assert!(!mem_items.contains(&"ring".to_owned()));

    let board_items = labels(&mut srv, 1, 6);
    assert!(board_items.contains(&"open".to_owned()) && board_items.contains(&"put".to_owned()));
    assert!(!board_items.contains(&"new".to_owned()) && !board_items.contains(&"set".to_owned()));

    let queue_items = labels(&mut srv, 2, 6);
    assert!(queue_items.contains(&"ring".to_owned()) && queue_items.contains(&"push".to_owned()));

    let json_items = labels(&mut srv, 3, 5);
    assert!(json_items.contains(&"parse".to_owned()) && json_items.contains(&"format".to_owned()));
    assert!(!json_items.contains(&"stringify".to_owned()));

    let stats_items = labels(&mut srv, 4, 6);
    assert!(stats_items.contains(&"stddev".to_owned()));
    assert!(!stats_items.contains(&"stdev".to_owned()));

    // Canonical decorators match prpl-stdlib::CANONICAL_DECORATORS
    let dec_items = labels(&mut srv, 5, 1);
    for d in prpl_stdlib::CANONICAL_DECORATORS {
        assert!(
            dec_items.contains(&d.name.to_owned()),
            "missing decorator @{}",
            d.name
        );
    }

    // Pruned method synonyms must NOT appear in list completions
    let list_items = labels(&mut srv, 7, 3);
    assert!(list_items.contains(&"some".to_owned()) && list_items.contains(&"reduce".to_owned()));
    for pruned in ["any", "includes", "flat", "fold"] {
        assert!(
            !list_items.contains(&pruned.to_owned()),
            "pruned synonym `{pruned}` leaked into completions"
        );
    }
}
