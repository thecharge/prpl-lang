//! Manifest errors must survive editor overlays and disappear on repair.
use prpl_lsp::LspServer;
use serde_json::{Value, json};

const APP: &str = "file:///editor/app/main.prpl";
const SOURCE: &str = "use `data`\nprint(data.value())";
const ROOT: &str = "file:///editor/app/pkg.toml";
const CHILD: &str = "file:///editor/money/pkg.toml";
const GRANTED: &str = "[capabilities]\nfs = \"read\"\n";
const INVALID: &str = "[capabilities]\nfs = true\n";
const DEPS: &str = "[dependencies]\ndata = { path = \"../money\" }\n";

fn open(server: &mut LspServer, uri: &str, text: &str) -> Vec<Value> {
    server.handle_message(&json!({"method":"textDocument/didOpen",
        "params":{"textDocument":{"uri":uri,"text": text}}}))
}

fn errors<'a>(messages: &'a [Value], uri: &str) -> Vec<&'a Value> {
    messages.iter().find(|msg| msg["params"]["uri"] == uri)
        .unwrap_or_else(|| panic!("missing {uri} diagnostics in {messages:?}"))
        ["params"]["diagnostics"].as_array().unwrap().iter()
        .filter(|d| d["severity"] == 1).collect()
}

fn project(app: &str, child: &str) -> LspServer {
    snapshot(app, child, true)
}

fn snapshot(app: &str, child: &str, workspace: bool) -> LspServer {
    let mut server = LspServer::default();
    let mut files = json!({
        (ROOT):format!("{app}{DEPS}"), (CHILD):child,
        "file:///editor/money/lib.prpl":"export fn value(): bool { return is_ok(`fixture` |> read) }"
    });
    if workspace {
        files["file:///editor/pkg.toml"] = json!(include_str!(
            "../../../examples/21_payments_workspace/pkg.toml"
        ));
    }
    server.handle_message(
        &json!({"method":"initialize","params":{"initializationOptions":{"projectFiles":files}}}),
    );
    server
}

#[test]
fn editor_tracks_declared_dependencies_without_workspace_metadata() {
    let mut server = snapshot("", GRANTED, false);
    let diagnostics = open(&mut server, APP, SOURCE);
    assert_eq!(errors(&diagnostics, APP)[0]["code"], "E015");
    let repaired = open(&mut server, ROOT, &format!("{GRANTED}{DEPS}"));
    assert!(errors(&repaired, APP).is_empty(), "{repaired:?}");
    let invalid = open(&mut server, CHILD, INVALID);
    assert_origin(&invalid, CHILD);
    let repaired = open(&mut server, CHILD, GRANTED);
    assert!(errors(&repaired, APP).is_empty(), "{repaired:?}");
}

#[test]
fn editor_tracks_invalid_and_repaired_manifests() {
    for uri in [CHILD, ROOT] {
        let mut server = project(GRANTED, GRANTED);
        let opened = open(&mut server, APP, SOURCE);
        assert!(errors(&opened, APP).is_empty(), "{opened:?}");
        let deps = if uri == CHILD { "" } else { DEPS };
        let invalid = open(&mut server, uri, &format!("{INVALID}{deps}"));
        let problems = errors(&invalid, uri);
        assert_eq!(problems.len(), 1, "{invalid:?}");
        assert_eq!(problems[0]["code"], "E050");
        assert_eq!(problems[0]["range"]["start"]["line"], 1);
        assert_origin(&invalid, uri);
        let fixed = server.handle_message(&json!({"method":"textDocument/didChange","params":{
            "textDocument":{"uri":uri},"contentChanges":[{"text":format!("{GRANTED}{deps}")}]
        }}));
        for file in [uri, APP] {
            assert!(errors(&fixed, file).is_empty(), "{fixed:?}");
        }
    }
}

fn assert_origin(messages: &[Value], uri: &str) {
    let errors = errors(messages, APP);
    assert_eq!(errors.len(), 1, "{messages:?}");
    assert_eq!(errors[0]["code"], "E050");
    let origin = &errors[0]["relatedInformation"][0]["location"];
    assert_eq!(origin["uri"], uri);
    assert_eq!(origin["range"]["start"]["line"], 1);
}

#[test]
fn broken_metadata_and_operation_limits_reach_the_editor() {
    let mut broken = project(GRANTED, INVALID);
    assert_origin(&open(&mut broken, APP, SOURCE), CHILD);
    let mut broken = project(INVALID, GRANTED);
    assert_origin(&open(&mut broken, APP, SOURCE), ROOT);
    for (app, child) in [("", GRANTED), (GRANTED, ""), (GRANTED, GRANTED)] {
        let mut server = project(app, child);
        let result = open(&mut server, APP, SOURCE);
        let diagnostics = errors(&result, APP);
        if app.is_empty() || child.is_empty() {
            assert_eq!(diagnostics.len(), 1, "{result:?}");
            assert_eq!(diagnostics[0]["code"], "E015");
        } else {
            assert!(diagnostics.is_empty(), "{result:?}");
        }
    }
}

#[cfg(unix)]
#[test]
fn broken_link_is_distinct_from_a_missing_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let uri = format!("file://{}/main.prpl", dir.path().display());
    let path = dir.path().join("pkg.toml");
    let mut server = LspServer::default();
    let source = "print(2)";
    let opened = open(&mut server, &uri, source);
    assert!(errors(&opened, &uri).is_empty(), "{opened:?}");
    std::os::unix::fs::symlink("missing", &path).unwrap();
    let opened = open(&mut server, &uri, source);
    assert_eq!(errors(&opened, &uri)[0]["code"], "E050");
    std::fs::remove_file(path).unwrap();
    std::fs::write(dir.path().join("pkg.toml"), GRANTED).unwrap();
    let fixed = open(&mut server, &uri, source);
    assert!(errors(&fixed, &uri).is_empty(), "{fixed:?}");
}

#[test]
fn nested_dependencies_refresh_on_manifest_edits() {
    let child = "file:///editor/app/lib/money/pkg.toml";
    let mut server = LspServer::default();
    server.handle_message(&json!({"method":"initialize","params":{"initializationOptions":{"projectFiles":{
        (ROOT):format!("{GRANTED}[dependencies]\ndata = {{ path = \"./lib/money\" }}\n"),
        (child):GRANTED,
        "file:///editor/app/lib/money/lib.prpl":"export fn value(): bool { return is_ok(`fixture` |> read) }"
    }}}}));
    let opened = open(&mut server, APP, SOURCE);
    assert!(errors(&opened, APP).is_empty(), "{opened:?}");
    let invalid = open(&mut server, child, INVALID);
    assert_origin(&invalid, child);
    let repaired = open(&mut server, child, GRANTED);
    assert!(errors(&repaired, APP).is_empty(), "{repaired:?}");
    let unrelated = open(
        &mut server,
        "file:///editor/app/lib/other/pkg.toml",
        INVALID,
    );
    assert!(
        !unrelated
            .iter()
            .any(|message| message["params"]["uri"] == APP)
    );
}
