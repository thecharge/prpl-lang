//! JSON-RPC LSP integration test suite for `prpl-lsp` (`Task 9.1`, `B-TOOL-1`).

use prpl_lsp::{LspServer, read_lsp_frame, write_lsp_frame};
use serde_json::json;
use std::io::Cursor;

fn initialized_server(kb: Option<&str>) -> LspServer {
    let mut server = LspServer::with_kb_json(kb);
    server.handle_message(&json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}));
    server
}

#[test]
fn language_level_changes_recheck_the_open_version() {
    let mut server = initialized_server(None);
    let uri = "untitled:library.prpl";
    let source = "\nexport fn one(): int { return 1 }\n";
    let opened = server.handle_message(&json!({
        "method":"textDocument/didOpen",
        "params":{"textDocument":{"uri":uri,"version":7,"text":source}}
    }));
    assert_eq!(opened[0]["params"]["diagnostics"], json!([]));
    for level in [1, 2, 1] {
        let messages = server.handle_message(&json!({
            "method":"workspace/didChangeConfiguration",
            "params":{"settings":{"level":level}}
        }));
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["method"], "textDocument/publishDiagnostics");
        let params = &messages[0]["params"];
        assert_eq!(params["uri"], uri);
        assert_eq!(params["version"], 7);
        let diagnostics = params["diagnostics"].as_array().unwrap();
        if level == 2 {
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
        } else {
            assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
            let diagnostic = &diagnostics[0];
            assert_eq!(diagnostic["code"], "E030");
            assert_eq!(diagnostic["severity"], 1);
            assert_eq!(diagnostic["range"]["start"]["line"], 1);
            assert!(
                diagnostic["message"]
                    .as_str()
                    .unwrap()
                    .contains("'export' requires PRPL Level 2")
            );
        }
    }
}

#[test]
fn versioned_full_sync_recovers_after_stale_or_partial_edits_and_reopen() {
    let mut server = initialized_server(None);
    let uri = "untitled:version";
    let open = json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":"let x=1\nx += 1\n"}}});
    let change = |v, edit: serde_json::Value| json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":v},"contentChanges":[edit]}});
    let bad = json!({"text":"let x=1\nx += 1\n"});
    let ok = json!({"text":"let mut x=1\nx += 1\n"});
    let result = server.handle_message(&open);
    assert_eq!(result[0]["params"]["version"], 1);
    assert_eq!(result[0]["params"]["diagnostics"][0]["code"], "E003");
    let fixed = server.handle_message(&change(3, ok.clone()));
    assert_eq!(fixed[0]["params"]["version"], 3);
    assert_eq!(fixed[0]["params"]["diagnostics"], json!([]));
    assert!(server.handle_message(&change(2, bad.clone())).is_empty());
    assert!(
        server
            .handle_message(&change(4, json!({"range":{},"text":"x"})))
            .is_empty()
    );
    let close = json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":uri}}});
    assert_eq!(
        server.handle_message(&close)[0]["params"]["diagnostics"],
        json!([])
    );
    assert!(server.handle_message(&change(5, bad)).is_empty());
    assert_eq!(server.handle_message(&open)[0]["params"]["version"], 1);
    assert_eq!(
        server.handle_message(&change(2, ok))[0]["params"]["diagnostics"],
        json!([])
    );
}

#[test]
fn rename_separates_function_parameters_and_rejects_capture() {
    let mut server = initialized_server(None);
    let uri = "file:///one.prpl";
    let source = "fn first(x: int): int { return x }\nfn second(x: int): int { return x }\n// x";
    for file in [uri, "file:///two.prpl"] {
        server.handle_message(&json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":file,"text":source}}}));
    }
    let rename = |line, col, name: &str| json!({"id":8,"method":"textDocument/rename","params":{"textDocument":{"uri":uri},"position":{"line":line,"character":col},"newName":name}});
    for (line, col, name) in [
        (0, 9, "fn"),
        (0, 9, "first"),
        (0, 9, "bad name"),
        (2, 3, "total"),
    ] {
        assert!(server.handle_message(&rename(line, col, name))[0]["result"].is_null());
    }
    let out = server.handle_message(&rename(0, 9, "total"));
    let changes = &out[0]["result"]["changes"];
    assert_eq!(changes.as_object().unwrap().len(), 1);
    let edits = changes[uri].as_array().unwrap();
    assert_eq!(edits.len(), 2);
    assert!(
        edits
            .iter()
            .all(|edit| edit["range"]["start"]["line"] == 0 && edit["newText"] == "total")
    );
}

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
    let edit = &actions[0]["result"][0]["edit"]["changes"][bad_uri][0];
    assert_eq!(edit["newText"], "let mut count");
    assert_eq!(edit["range"]["start"], json!({"line":0,"character":0}));
    assert_eq!(edit["range"]["end"], json!({"line":0,"character":9}));
    let fixed = srv.handle_message(&json!({
        "method":"textDocument/didChange","params":{
            "textDocument":{"uri":bad_uri,"version":2},
            "contentChanges":[{"text":"let mut count = 0\ncount += 1\n"}]
        }
    }));
    assert_eq!(fixed[0]["params"]["diagnostics"], json!([]));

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
fn knowledge_base_hover_has_an_independent_non_builtin_witness() {
    let hover = |kb: Option<&str>, word: &str| {
        let mut server = initialized_server(kb);
        server.handle_message(&json!({"method":"textDocument/didOpen","params":{
            "textDocument":{"uri":"untitled:kb","text":format!("// {word}")}
        }}));
        server.handle_message(&json!({"id":4,"method":"textDocument/hover","params":{
            "textDocument":{"uri":"untitled:kb"},"position":{"line":0,"character":4}
        }}))[0]["result"]["contents"]["value"]
            .clone()
    };
    assert!(hover(Some("[]"), "Eytzinger").is_null());
    let lesson = hover(None, "Eytzinger");
    assert!(
        lesson
            .as_str()
            .unwrap()
            .contains("Native Parallel Radix Sort and Eytzinger Search")
    );
    let print = hover(Some("[]"), "print");
    assert!(print.as_str().unwrap().contains("Built-in function"));
    assert_eq!(print, hover(None, "print"));
}

#[test]
fn task_17_3_cross_crate_stdlib_catalog_and_embedded_kb_consistency() {
    // 1. Default LspServer embeds docs/kb.json regardless of CWD
    let mut srv = initialized_server(None);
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

#[test]
fn live_type_diagnostics_follow_edits_to_account_schemas() {
    let source = "type Seats = int(1, 100)\ntype Quantity = Seats\ntype Slot = { start: int, finish: int } check(w => w.start < w.finish, `order`)\ntype Request = { seats: Quantity, slot: Slot }\nlet count: Quantity = 100\nlet request: Request = { seats: 1, slot: { start: 9, finish: 12 } }";
    let uri = "file:///accounts.prpl";
    let mut server = initialized_server(None);
    let response = server.handle_message(&json!({"method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"text":source}}}));
    let errors = |msg: &serde_json::Value| {
        msg["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["severity"] == 1)
            .map(|d| {
                (
                    d["code"].as_str().unwrap().to_string(),
                    d["range"]["start"]["line"].as_u64().unwrap(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert!(errors(&response[0]).is_empty());
    for (from, to, line) in [
        ("= 100", "= 101", 4),
        ("= 100", "= `bad`", 4),
        ("seats: 1,", "seats: 0,", 5),
        ("start: 9", "start: false", 5),
    ] {
        let change = |text: &str| json!({"method":"textDocument/didChange","params":{"textDocument":{"uri":uri},"contentChanges":[{"text":text}]}});
        assert!(
            errors(&server.handle_message(&change(&source.replace(from, to)))[0])
                .contains(&("E005".into(), line)),
            "{to}"
        );
        assert!(errors(&server.handle_message(&change(source))[0]).is_empty());
    }
}

#[test]
fn member_completion_uses_the_type_at_the_cursor() {
    use prpl_lsp::complete::build_completions_at;
    let uri = "file:///example.prpl";
    let header = "type A = { city: text, verified: bool }\ntype B = { email: text, verified: bool }\ntype Contact = A | B\ntype Box<T> = { child: T }\nfn other(value: B): text { return value.email }\n";
    for (body, expected, absent) in [
        (
            "fn f(v: int): bool { return v.is_|even }",
            "is_even",
            "floor",
        ),
        ("fn f(v: float): int { return v.| }", "floor", "is_even"),
        ("fn f(v: bool): text { return v.| }", "to_text", "map"),
        ("fn f(v: Box<A>): A { return v.| }", "child", "city"),
        ("fn f(v: int[]): int { return v.| }", "map", "upper"),
        ("print(`🌍`.byt|e_len)", "byte_len", "map"),
        (
            "fn f(value: A): text { return value.c|ity }",
            "city",
            "email",
        ),
        (
            "fn f(value: Box<A>): text { return value.child.| }",
            "city",
            "email",
        ),
        (
            "fn f(value: Contact): bool { return value.| }",
            "verified",
            "city",
        ),
        (
            "fn f(value: Contact): text { if value is B { return value.| } return `none` }",
            "email",
            "city",
        ),
        (
            "let __prpl_completion = `🌍`\nprint({ key2: true }.k|ey2)",
            "key2",
            "city",
        ),
    ] {
        let (before, after) = body.split_once('|').unwrap();
        let prefix = format!("{header}{before}");
        let line = prefix.lines().count() - 1;
        let column = prefix.lines().last().unwrap().encode_utf16().count();
        let docs = [(uri.to_owned(), format!("{prefix}{after}"))].into();
        let items = build_completions_at(&docs, uri, line, column);
        assert!(
            items.iter().any(|i| i["label"] == expected),
            "{body} {items:?}"
        );
        assert!(
            !items.iter().any(|i| i["label"] == absent),
            "{body} {items:?}"
        );
    }
}

#[test]
fn email_field_diagnostics_preserve_the_schema_message_and_editor_range() {
    use prpl_lsp::features::analyze_document;
    let uri = "file:///accounts.prpl";
    let source = include_str!("../../../examples/account_types/main.prpl");
    for (email, message) in [
        ("🌍", "email must have 6 to 254 characters"),
        ("broken.example", "use an address such as name@example.org"),
    ] {
        let edited = source.replace("hello@example.org", email);
        let (index, line) = edited
            .lines()
            .enumerate()
            .find(|(_, l)| l.starts_with("let mail:"))
            .unwrap();
        let (_, diagnostics) = analyze_document(uri, &edited);
        assert!(diagnostics.iter().any(|d| d["code"] == "E005"
            && d["message"].as_str().unwrap().starts_with(message)
            && d["range"] == json!({"start":{"line":index,"character":0},"end":{"line":index,"character":line.encode_utf16().count()}})));
    }
}

#[test]
fn spelling_quick_fix_covers_only_the_typo_after_unicode() {
    let uri = "file:///guide.prpl";
    let source = "// 🌍 performace\n";
    let mut server = initialized_server(None);
    let opened = server.handle_message(&json!({
        "method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "text": source}}
    }));
    let range = json!({"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 16}});
    let issue = &opened[0]["params"]["diagnostics"][0];
    assert_eq!(issue["code"], "W010");
    assert_eq!(issue["range"], range);
    let actions = server.handle_message(&json!({
        "id": 1, "method": "textDocument/codeAction", "params": {"textDocument": {"uri": uri}, "range": range}
    }));
    let edit = &actions[0]["result"][0]["edit"]["changes"][uri][0];
    assert_eq!(edit["range"], range);
    assert_eq!(edit["newText"], "performance");
}

#[test]
fn workspace_declarations_report_completion_and_outline_kinds() {
    let source = "fn greet(): int { return 1 }\ntype Contact = { age: int }\nenum Status { Ready, Waiting }\n";
    let uri = "file:///greeting.prpl";
    let mut server = initialized_server(None);
    server.handle_message(&json!({"jsonrpc":"2.0","method":"textDocument/didOpen",
        "params":{"textDocument":{"uri":uri,"text":source}}}));
    let request = |server: &mut LspServer, method: &str| {
        let reply = server.handle_message(&json!({"jsonrpc":"2.0","id":1,"method": method,
            "params":{"textDocument":{"uri":uri},"position":{"line":0,"character":0}}}));
        reply[0]["result"].as_array().unwrap().clone()
    };
    let completions = request(&mut server, "textDocument/completion");
    let symbols = request(&mut server, "textDocument/documentSymbol");
    for (name, suggestion, outline) in [("greet", 3, 12), ("Contact", 22, 23), ("Status", 13, 10)] {
        assert!(
            completions
                .iter()
                .any(|entry| entry["label"] == name && entry["kind"] == suggestion),
            "{name}"
        );
        assert!(
            symbols
                .iter()
                .any(|entry| entry["name"] == name && entry["kind"] == outline),
            "{name}"
        );
    }
}

#[test]
fn server_ignores_control_messages_and_preserves_request_ids() {
    let mut server = initialized_server(None);
    for method in ["$/cancelRequest", "$/setTrace", "textDocument/didSave"] {
        assert!(
            server
                .handle_message(&json!({"id": 4, "method":method, "params":{}}))
                .is_empty()
        );
    }
    assert!(
        server
            .handle_message(&json!({"id":null,"method":"unknown"}))
            .is_empty()
    );
    let errors = server.handle_message(&json!({"id":17,"method":"unknown"}));
    assert_eq!(errors[0]["id"], 17);
    assert_eq!(errors[0]["error"]["code"], -32601);
    let response = server.handle_message(&json!({"id":5,"method":"textDocument/formatting","params":{"textDocument":{"uri":"file:///absent.prpl"}}}));
    assert_eq!(response[0]["result"], json!([]));
}

#[test]
fn frame_bounds_are_inclusive_and_unrelated_headers_do_not_supply_lengths() {
    let read = |s: &str| read_lsp_frame(&mut Cursor::new(s.as_bytes()));
    assert_eq!(read("X-Ignore: 4\r\n\r\nnull").unwrap(), None);
    assert_eq!(
        read("Content-Length: 2\r\nX-Ignore: 3\r\n\r\n{}").unwrap(),
        Some(json!({}))
    );
    for (bytes, error) in [
        (64 * 1024 * 1024, std::io::ErrorKind::UnexpectedEof),
        (64 * 1024 * 1024 + 1, std::io::ErrorKind::InvalidData),
    ] {
        let header = format!("Content-Length: {bytes}\r\n\r\n");
        assert_eq!(read(&header).unwrap_err().kind(), error);
    }
}

struct ChildGuard(Option<std::process::Child>);

impl ChildGuard {
    fn spawn_with_stdin(cmd: &mut std::process::Command) -> std::io::Result<Self> {
        cmd.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map(|child| ChildGuard(Some(child)))
    }

    fn take_stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.0.as_mut().and_then(|child| child.stdin.take())
    }

    fn wait_with_output(mut self) -> std::io::Result<std::process::Output> {
        self.0
            .take()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?
            .wait_with_output()
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn stdio_exit_requires_prior_shutdown() {
    use std::process::Command;
    const CHILD: &str = prpl_constants::env::TEST_LSP_CHILD;
    if let Some(mode) = std::env::var_os(CHILD) {
        let result = prpl_lsp::run_stdio_server(None);
        assert_eq!(result.is_ok(), mode == "shutdown");
        return;
    }
    for mode in ["shutdown", "exit"] {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "stdio_exit_requires_prior_shutdown",
            "--nocapture",
        ])
        .env(CHILD, mode);
        let mut child = ChildGuard::spawn_with_stdin(&mut cmd).unwrap();
        let mut input = child.take_stdin().unwrap();
        if mode == "shutdown" {
            write_lsp_frame(
                &mut input,
                &json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
            )
            .unwrap();
            write_lsp_frame(
                &mut input,
                &json!({"jsonrpc":"2.0","id":9,"method":"shutdown"}),
            )
            .unwrap();
        }
        write_lsp_frame(&mut input, &json!({"jsonrpc":"2.0","method":"exit"})).unwrap();
        drop(input);
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).contains("Content-Length:"),
            mode == "shutdown"
        );
    }
}

#[test]
fn strict_jsonrpc_lifecycle_errors() {
    let mut server = LspServer::default();
    // 1. ParseError (-32700) on malformed JSON
    let parse_err = server.handle_raw_json("{not valid json");
    assert_eq!(parse_err.len(), 1);
    assert_eq!(parse_err[0]["error"]["code"], -32700);
    assert!(parse_err[0]["id"].is_null());

    // 2. InvalidRequest (-32600) on non-object or missing/empty method
    assert_eq!(
        server.handle_message(&json!(42))[0]["error"]["code"],
        -32600
    );
    assert_eq!(
        server.handle_message(&json!({"jsonrpc": "2.0", "id": 1}))[0]["error"]["code"],
        -32600
    );
    assert_eq!(
        server.handle_message(&json!({"jsonrpc": "2.0", "id": 2, "method": ""}))[0]["error"]["code"],
        -32600
    );

    // 3. ServerNotInitialized (-32002) for non-initialize/exit requests before initialize
    let pre_init = server.handle_message(&json!({
        "jsonrpc": "2.0", "id": 3, "method": "textDocument/hover",
        "params": {"textDocument": {"uri": "file:///a.prpl"}, "position": {"line": 0, "character": 0}}
    }));
    assert_eq!(pre_init[0]["id"], 3);
    assert_eq!(pre_init[0]["error"]["code"], -32002);
    // Notifications before initialize are silently dropped
    assert!(
        server
            .handle_message(&json!({
                "jsonrpc": "2.0", "method": "textDocument/didOpen",
                "params": {"textDocument": {"uri": "file:///a.prpl", "text": "print(1)"}}
            }))
            .is_empty()
    );

    // 4. Initialize succeeds once; second initialize returns -32600
    let init = server.handle_message(&json!({
        "jsonrpc": "2.0", "id": 4, "method": "initialize", "params": {}
    }));
    assert_eq!(init[0]["id"], 4);
    assert!(init[0]["result"]["capabilities"].is_object());
    assert!(
        server
            .handle_message(&json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}))
            .is_empty()
    );
    let dup_init = server.handle_message(&json!({
        "jsonrpc": "2.0", "id": 5, "method": "initialize", "params": {}
    }));
    assert_eq!(dup_init[0]["error"]["code"], -32600);
}

#[test]
fn sibling_save_refreshes_dependents_and_shutdown_rejects_requests() {
    let mut server = LspServer::default();
    let _ = server.handle_message(&json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}
    }));

    // 1. Sibling didSave refreshes dependent open buffers
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    std::fs::write(dir.join(prpl_constants::MANIFEST_FILE), "").unwrap();
    std::fs::write(dir.join("types.prpl"), "type Item = { id: int }\n").unwrap();
    let main_uri = format!("file://{}/main.prpl", dir.display());
    let types_uri = format!("file://{}/types.prpl", dir.display());
    let opened = server.handle_message(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": {"textDocument": {"uri": main_uri, "version": 1, "text": "let it: Item = { id: 1 }\nprint(it.id)\n"}}
    }));
    assert!(
        opened[0]["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Update types.prpl on disk and notify didSave
    std::fs::write(dir.join("types.prpl"), "type Item = { code: int }\n").unwrap();
    let saved = server.handle_message(&json!({
        "jsonrpc": "2.0", "method": "textDocument/didSave",
        "params": {"textDocument": {"uri": types_uri}}
    }));
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["params"]["uri"], main_uri);
    assert!(
        !saved[0]["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // 2. Post-shutdown requests return -32600
    let shut = server.handle_message(&json!({
        "jsonrpc": "2.0", "id": 6, "method": "shutdown"
    }));
    assert!(shut[0]["result"].is_null());
    assert!(server.is_shutdown());
    let post_shut = server.handle_message(&json!({
        "jsonrpc": "2.0", "id": 7, "method": "textDocument/formatting",
        "params": {"textDocument": {"uri": main_uri}}
    }));
    assert_eq!(post_shut[0]["id"], 7);
    assert_eq!(post_shut[0]["error"]["code"], -32600);
}
