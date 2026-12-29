//! Exercise package discovery, stale diagnostics, and unsaved type edits.
use prpl_lsp::LspServer;
use serde_json::{Value, json};

const SOURCE: &str = "let user: User = { name: `Ada` }\nprint(user.name)\n";
const SCHEMA: &str = "type User = { name: text }\n";

fn initialized() -> LspServer {
    let mut server = LspServer::default();
    server.handle_message(&json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}));
    server
}

#[test]
fn projected_fields_resolve_to_the_original_key() {
    let uri = "untitled:labels.prpl";
    let source = "type Row = { `🟣`: int, waiting: int }\ntype Labels<T> = { readonly [k in keyof T as `label_{k}`]: text }\nlet labels: Labels<Row> = { `label_🟣`: `P`, label_waiting: `W` }\nprint(labels.label_waiting)\n";
    let mut server = initialized();
    open(&mut server, uri, source);
    let mut request = |method: &str| {
        let reply = server.handle_message(&json!({
            "method": format!("textDocument/{method}"), "id": 1,
            "params": {"textDocument":{"uri":uri}, "position":{"line":3, "character":16}}
        }));
        reply[0]["result"].clone()
    };
    let items = request("completion");
    let item = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["label"] == "label_waiting")
        .unwrap();
    assert_eq!(item["detail"], "readonly label_waiting: text");
    let hover = request("hover");
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("label_waiting: text")
    );
    let col = source
        .split_once("waiting")
        .unwrap()
        .0
        .encode_utf16()
        .count();
    assert_eq!(
        request("definition"),
        json!({"uri":uri, "range":{
            "start":{"line":0,"character":col}, "end":{"line":0,"character":col+7}
        }})
    );
}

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
fn rename_covers_a_closed_caller_in_the_same_package() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/account_types/pkg.toml"),
        path.join(prpl_constants::MANIFEST_FILE),
    )
    .unwrap();
    let source = "print(answer())\n";
    std::fs::write(path.join("main.prpl"), source).unwrap();
    let caller = format!("file://{}/main.prpl", path.display());
    let function = format!("file://{}/helper.prpl", path.display());
    let mut server = initialized();
    open(&mut server, &function, "fn answer(): int { return 42 }");
    open(&mut server, &caller, source);
    server.handle_message(
        &json!({"method":"textDocument/didClose","params":{"textDocument":{"uri":caller}}}),
    );
    let out = server.handle_message(&json!({"method":"textDocument/rename","id":9,"params":{
       "textDocument":{"uri":function},"position":{"line":0,"character":4},"newName":"number"
    }}));
    let edits = &out[0]["result"]["changes"];
    assert_eq!(edits.as_object().unwrap().len(), 2);
    assert_eq!(
        edits[&caller][0]["range"]["start"],
        json!({"line":0,"character":6})
    );
    assert_eq!(
        edits[&function][0]["range"]["start"],
        json!({"line":0,"character":3})
    );
    for uri in [&caller, &function] {
        assert_eq!(edits[uri][0]["newText"], "number");
        assert_eq!(edits[uri].as_array().unwrap().len(), 1);
    }
}

#[test]
fn disk_declarations_follow_unsaved_edits_and_recover_on_close() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let main = format!("file://{}/main.prpl", path.display());
    let schema = format!("file://{}/user.prpl", path.display());
    std::fs::write(path.join("user.prpl"), SCHEMA).unwrap();
    let mut server = initialized();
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
fn local_package_grants_apply_without_publishing_metadata() {
    let uri = "file:///local/main.prpl";
    for (fs, denied) in [("none", true), ("read", false), ("write", false)] {
        let mut server = LspServer::default();
        server.handle_message(&json!({
            "method":"initialize","params":{"initializationOptions":{"projectFiles":{
                "file:///local/pkg.toml": format!("[capabilities]\nfs = \"{fs}\"")
            }}}
        }));
        let opened = open(&mut server, uri, "print(is_ok(read(`input`)))");
        let errors = diagnostics(&opened, uri);
        assert_eq!(
            errors.iter().any(|d| d["code"] == "E015"),
            denied,
            "{errors:?}"
        );
    }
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
    let mut server = initialized();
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
    let mut server = initialized();
    let uri = "file:///workspace/locals.prpl";
    open(&mut server, uri, "let count = 42\nprint(`🌍`, count)\n");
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
    let mut server = initialized();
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
    let mut server = initialized();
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
    open(&mut server, main, "use `money`\nmoney.");
    assert_eq!(names(&mut server), ["amount"]);
    open(&mut server, main, "use `money` as price\nprice.");
    assert_eq!(names(&mut server), ["amount"]);
    open(
        &mut server,
        library,
        "export fn currency(): text { return `EUR` }",
    );
    assert_eq!(names(&mut server), ["currency"]);
}

#[test]
fn import_permissions_follow_the_active_manifest() {
    let uri = "file:///workspace/alias.prpl";
    let source = "use `std/http` as client\nlet response = client.get(`https://example.org`)";
    for (net, count) in [(false, 1), (true, 0)] {
        let mut server = LspServer::default();
        let manifest = if net {
            include_str!("../../../tests/language/conformance/pkgs/withcap/pkg.toml")
        } else {
            include_str!("../../../tests/language/conformance/pkgs/nocap/pkg.toml")
        };
        server.handle_message(
            &json!({"method":"initialize","params":{"initializationOptions":{"projectFiles":{
                "file:///workspace/pkg.toml":manifest
            }}}}),
        );
        let messages = open(&mut server, uri, source);
        let issues = diagnostics(&messages, uri);
        let denied = issues
            .iter()
            .filter(|d| d["code"] == "E015")
            .collect::<Vec<_>>();
        assert_eq!(denied.len(), count, "{issues:?}");
        if !net {
            assert_eq!(denied[0]["range"]["start"], json!({"line":0,"character":4}));
        }
    }
}

#[test]
fn import_rename_edits_only_resolved_receivers_and_types() {
    let mut server = initialized();
    let uri = "file:///workspace/alias.prpl";
    let text = "use `money` as usd\nlet row: usd.Row = { amount: 1 }\nfn local(usd: Row): int { return usd.amount }\nprint(`💶 usd.amount`, usd.amount(row)) // usd\n";
    open(&mut server, uri, text);
    let rename = |server: &mut LspServer, name: &str| {
        let response = server
            .handle_message(&json!({"method":"textDocument/rename","id":13,"params":{
            "textDocument":{"uri":uri},"position":{"line":3,"character":24},"newName":name}}));
        response[0]["result"]["changes"][uri].clone()
    };
    let edits = rename(&mut server, "currency");
    let starts = edits
        .as_array()
        .unwrap()
        .iter()
        .map(|edit| {
            assert_eq!(edit["newText"], "currency");
            edit["range"]["start"].clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        starts,
        [
            json!({"line":0,"character":15}),
            json!({"line":1,"character":9}),
            json!({"line":3,"character":23})
        ]
    );
    for rejected in ["row", "type", "a.b", "2"] {
        assert_eq!(rename(&mut server, rejected), json!([]));
    }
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

#[test]
fn overdeep_operator_chain_reports_once_and_recovers_in_the_same_editor() {
    let mut server = initialized();
    let uri = "untitled:chain.prpl";
    let source = format!("// chain\nlet x=1{}\n", "+1".repeat(20_000));
    let opened = open(&mut server, uri, &source);
    let errors = diagnostics(&opened, uri);
    let depth = errors
        .iter()
        .filter(|d| {
            d["code"] == "E001"
                && d["message"]
                    .as_str()
                    .is_some_and(|s| s.contains("nesting depth"))
        })
        .collect::<Vec<_>>();
    assert_eq!(depth.len(), 1, "{errors:?}");
    assert_eq!(depth[0]["range"]["start"]["line"], 1);
    let format =
        json!({"method":"textDocument/formatting","id":13,"params":{"textDocument":{"uri":uri}}});
    assert_eq!(server.handle_message(&format)[0]["result"], json!([]));
    let changed = server.handle_message(&json!({
        "method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":2},
        "contentChanges":[{"text":"let x=1+2\nprint(x)\n"}]}
    }));
    assert!(diagnostics(&changed, uri).is_empty(), "{changed:?}");
    assert_eq!(
        server.handle_message(&format)[0]["result"][0]["newText"],
        "let x = 1 + 2\nprint(x)\n"
    );
}

#[test]
fn mutable_arguments_survive_formatting_and_rechecking_in_the_editor() {
    let mut server = initialized();
    let uri = "untitled:mutable.prpl";
    let source = "fn increase(mut n: int) { n += 1 }\nlet mut n=1\nincrease(mut n)\nincrease(n)\n";
    let opened = open(&mut server, uri, source);
    assert!(diagnostics(&opened, uri).is_empty(), "{opened:?}");
    let formatted = server.handle_message(&json!({
        "method":"textDocument/formatting","id":14,"params":{"textDocument":{"uri":uri}}
    }));
    let text = formatted[0]["result"][0]["newText"]
        .as_str()
        .expect("formatted source");
    assert!(text.contains("increase(mut n)"), "{text}");
    for (version, content) in [
        (2, text.replace("let mut n", "let n")),
        (3, text.to_owned()),
    ] {
        let response = server.handle_message(&json!({
            "method":"textDocument/didChange","params":{"textDocument":{"uri":uri,"version":version},
            "contentChanges":[{"text":content}]}
        }));
        let errors = diagnostics(&response, uri);
        if version == 2 {
            assert_eq!(
                errors.iter().filter(|d| d["code"] == "E003").count(),
                2,
                "{errors:?}"
            );
        } else {
            assert!(errors.is_empty(), "{errors:?}");
        }
    }
}
