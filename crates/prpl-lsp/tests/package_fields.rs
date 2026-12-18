//! Exercise package discovery, stale diagnostics, and unsaved type edits.
use prpl_lsp::LspServer;
use serde_json::{Value, json};

const SOURCE: &str = "let user: User = { name: \"Ada\" }\nprint(user.name)\n";
const SCHEMA: &str = "type User = { name: text }\n";

fn open(server: &mut LspServer, uri: &str, text: &str) -> Vec<Value> {
    server.handle_message(&json!({
        "method": "textDocument/didOpen",
        "params": {"textDocument": {"uri":uri,"text":text}}
    }))
}

fn fields(server: &mut LspServer, uri: &str) -> Vec<String> {
    let reply = server.handle_message(&json!({
        "method": "textDocument/completion", "id": 1,
        "params": {"textDocument":{"uri":uri}, "position":{"line":1, "character":11}}
    }));
    reply[0]["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["label"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn disk_declarations_follow_unsaved_edits_and_recover_on_close() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let main = format!("file://{}/main.prpl", path.display());
    let schema = format!("file://{}/user.prpl", path.display());
    std::fs::write(path.join("user.prpl"), SCHEMA).unwrap();
    let mut server = LspServer::default();
    open(&mut server, &main, SOURCE);
    assert!(!fields(&mut server, &main).contains(&"name".to_owned()));
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/account_types/pkg.toml"),
        path.join(prpl_constants::MANIFEST_FILE),
    )
    .unwrap();
    assert!(fields(&mut server, &main).contains(&"name".to_owned()));
    let changed = open(&mut server, &schema, "type User = { city: text }");
    let labels = fields(&mut server, &main);
    assert!(labels.contains(&"city".to_owned()));
    assert!(!labels.contains(&"name".to_owned()));
    let messages = diagnostics(&changed, &main);
    assert!(
        messages
            .iter()
            .any(|d| d["message"].as_str().unwrap().contains("no field name"))
    );
    let closed = server.handle_message(&json!({
        "method":"textDocument/didClose", "params":{"textDocument":{"uri":schema}}
    }));
    assert!(
        !diagnostics(&closed, &main)
            .iter()
            .any(|d| d["severity"] == 1)
    );
    assert!(fields(&mut server, &main).contains(&"name".to_owned()));
}

fn diagnostics<'a>(messages: &'a [Value], uri: &str) -> &'a [Value] {
    messages
        .iter()
        .find(|msg| msg["params"]["uri"] == uri)
        .unwrap()["params"]["diagnostics"]
        .as_array()
        .unwrap()
}

#[test]
fn sibling_errors_do_not_underline_the_active_buffer() {
    let mut server = LspServer::default();
    let main = "file:///workspace/main.prpl";
    server.handle_message(&json!({
        "method":"initialize","params":{"initializationOptions":{"projectFiles":{
            "file:///workspace/pkg.toml": "",
            "file:///workspace/person.prpl": "type User = { name: text }\nfn broken(): int { return true }",
            "file:///other/types.prpl": "type User = { wrong: int }",
            "file:///workspace/a_test.prpl": "type User = { hidden: int }"
        }}}
    }));
    let opened = open(&mut server, main, SOURCE);
    assert!(
        !diagnostics(&opened, main)
            .iter()
            .any(|d| d["severity"] == 1)
    );
    let labels = fields(&mut server, main);
    assert!(labels.contains(&"name".to_owned()));
    assert!(!labels.iter().any(|s| s == "wrong" || s == "hidden"));
}

#[test]
fn completions_observe_the_cursor_siblings_and_function_boundaries() {
    let mut server = LspServer::default();
    let uri = "file:///workspace/locals.prpl";
    let source = "let before = 1\nfn read(input: int): int {\n let current = input\n let later = 2\n return current\n}\nlet after = 3\n";
    open(&mut server, uri, source);
    let response = server.handle_message(&json!({"method":"textDocument/completion","id":9,
        "params":{"textDocument":{"uri":uri},"position":{"line":2,"character":20}}}));
    let locals: Vec<_> = response[0]["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["detail"] == "local variable")
        .map(|v| v["label"].as_str().unwrap())
        .collect();
    assert_eq!(locals, ["before", "input", "current"]);
}

#[test]
fn hover_at_local_use_returns_semantic_type_and_utf16_range() {
    let mut server = LspServer::default();
    let uri = "file:///workspace/locals.prpl";
    open(&mut server, uri, "let count = 42\nprint(\"🌍\", count)\n");
    let response = server.handle_message(&json!({"method":"textDocument/hover","id":7,
        "params":{"textDocument":{"uri":uri},"position":{"line":1,"character":14}}}));
    let result = &response[0]["result"];
    assert_eq!(
        result["range"],
        json!({"start":{"line":1,"character":12},"end":{"line":1,"character":17}}),
        "{response:?}"
    );
    assert!(
        result["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("count: int")
    );
}

#[test]
fn locals_do_not_leak_between_functions_or_repeat_ignored_bindings() {
    let uri = "file:///workspace/local-scope.prpl";
    let mut server = LspServer::default();
    let source = "let [head, ..._] = [1, 2]\nfn hidden(secret: int): int { return secret }\nfn read(value: int): int {\n let only = value\n return only\n}\n";
    open(&mut server, uri, source);
    let response = server.handle_message(&json!({"method":"textDocument/completion","id":11,
        "params":{"textDocument":{"uri":uri},"position":{"line":4,"character":1}}}));
    let locals: Vec<_> = response[0]["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["detail"] == "local variable")
        .map(|v| v["label"].as_str().unwrap())
        .collect();
    assert_eq!(locals, ["head", "value", "only"]);
}

#[test]
fn watched_dictionary_changes_refresh_only_its_package() {
    let mut server = LspServer::default();
    let main = "file:///guide/main.prpl";
    let other = "file:///notes/main.prpl";
    let dictionary = "file:///guide/terms.txt";
    let source = "// performace\n";
    open(&mut server, main, source);
    open(&mut server, other, source);
    let response = server.handle_message(
        &json!({"method":"workspace/didChangeConfiguration","params":{"settings":{"projectFiles":{
            "file:///guide/pkg.toml":"[spell]\ndictionary_file = \"terms.txt\"",
            (dictionary):"performace"
        }}}}),
    );
    let typo = |items: &[Value]| items.iter().any(|d| d["code"] == "W010");
    assert!(!typo(diagnostics(&response, main)));
    assert!(typo(diagnostics(&response, other)));
    let mut refresh = |uri: &str| {
        server.handle_message(&json!({"method":"workspace/didChangeWatchedFiles","params":{"changes":[{"uri":uri,"type":2}]}}))
    };
    for uri in [
        dictionary,
        "file:///guide/pkg.toml",
        "file:///guide/other.prpl",
    ] {
        let messages = refresh(uri);
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert_eq!(messages[0]["params"]["uri"], main);
    }
    for uri in [
        "file:///notes/other.prpl",
        "file:///guide/ignored.txt",
        "file:///other/pkg.toml",
    ] {
        assert!(refresh(uri).is_empty(), "{uri}");
    }
}

#[test]
fn virtual_workspace_suggests_only_imported_module_exports() {
    let mut server = LspServer::default();
    let main = "file:///project/app/main.prpl";
    let library = "file:///project/money/lib.prpl";
    server.handle_message(&json!({"method":"initialize","params":{"initializationOptions":{"projectFiles":{
        "file:///project/pkg.toml":include_str!("../../../examples/21_payments_workspace/pkg.toml"),
        "file:///project/app/pkg.toml":include_str!("../../../examples/21_payments_workspace/app/pkg.toml"),
        "file:///project/money/pkg.toml":include_str!("../../../examples/21_payments_workspace/money/pkg.toml"),
        (library):"export fn amount(): int { return 1 }\nfn hidden(): int { return 2 }"
    }}}}));
    let names = |server: &mut LspServer| {
        let result=server.handle_message(&json!({"method":"textDocument/completion","id":13,"params":{"textDocument":{"uri":main},"position":{"line":1,"character":6}}}));
        result[0]["result"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["label"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    open(&mut server, main, "// package\nmoney.");
    assert!(!names(&mut server).contains(&"amount".to_owned()));
    open(&mut server, main, "use \"money\"\nmoney.");
    assert_eq!(names(&mut server), ["amount"]);
    open(
        &mut server,
        library,
        "export fn currency(): text { return \"EUR\" }",
    );
    assert_eq!(names(&mut server), ["currency"]);
}

#[test]
fn loose_files_do_not_load_unopened_definitions_or_refresh_peers() {
    let mut server = LspServer::default();
    let main = "file:///workspace/main.prpl";
    server.handle_message(
        &json!({"method":"initialize","params":{"initializationOptions":{"projectFiles":{
            "file:///workspace/other.prpl":"fn unrelated(): int { return 1 }"
        }}}}),
    );
    open(&mut server, main, "print(unrelated())");
    let result = server.handle_message(&json!({"method":"textDocument/definition","id":12,
        "params":{"textDocument":{"uri":main},"position":{"line":0,"character":8}}}));
    assert!(result[0]["result"].is_null(), "{result:?}");
    let opened = open(&mut server, "file:///workspace/peer.prpl", "print(1)");
    assert_eq!(opened.len(), 1, "{opened:?}");
}
