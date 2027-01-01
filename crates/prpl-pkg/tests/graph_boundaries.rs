//! Exercise graph validation with real dependency directories and lock contents.
use prpl_test_support::{ManifestBuilder, TempWorkspace};

fn codes(ws: &TempWorkspace, source: &str) -> Vec<String> {
    let path = ws.write_prpl("main.prpl", source);
    let parsed = prpl_syntax::parse(source, "main.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    prpl_pkg::check_package_graph(&path, &parsed.program)
        .into_iter()
        .map(|d| d.code)
        .collect()
}

#[test]
fn permissions_and_dependency_aliases_do_not_silently_change() {
    let ws = TempWorkspace::new("capabilities");
    let config = ManifestBuilder::new("app", "1.0.0").dep_path("tools", "lib");
    ws.write_manifest(&config);
    let source = "use `std/http`";
    assert!(codes(&ws, source).contains(&"E015".to_owned()));
    let renamed = "use `std/http` as client\nlet response = client.get(`https://example.org`)";
    assert_eq!(codes(&ws, renamed), ["E015"]);
    ws.write_manifest(&config.raw_section("[capabilities]\nnet = true"));
    assert!(codes(&ws, source).is_empty());
    assert!(codes(&ws, renamed).is_empty());
    ws.write_file("tools/notes.txt", "notes");
    assert!(codes(&ws, source).is_empty());
    ws.write_prpl("tools/lib.prpl", "export let item = 1");
    assert!(codes(&ws, source).contains(&"E014".to_owned()));
}

#[test]
fn private_types_and_values_stay_inside_the_module() {
    let ws = TempWorkspace::new("visibility");
    ws.write_manifest(&ManifestBuilder::new("app", "1.0.0").dep_path("tools", "lib"));
    let file = "lib/tools.prpl";
    ws.write_prpl(
        file,
        "type Hidden = int\nenum Choice { First, }\nlet internal = 42\nexport let shown = 1",
    );
    let source =
        "use `tools`\nlet n: tools.Hidden = tools.internal\nlet kind: tools.Choice = tools.shown";
    let errors = codes(&ws, source);
    assert_eq!(errors, ["E002", "E002", "E002"]);
    let renamed = source
        .replace("tools.", "local.")
        .replace("use `tools`", "use `tools` as local");
    assert_eq!(codes(&ws, &renamed), errors);
    ws.write_prpl(file,"export type Hidden = int\nexport enum Choice { First, }\nexport let internal = 42\nexport let shown = 1");
    assert!(codes(&ws, source).is_empty());
    assert!(codes(&ws, &renamed).is_empty());
    ws.write_prpl(file, "print(1)");
    assert!(codes(&ws, source).contains(&"E034".to_owned()));
}

#[test]
fn lock_hash_tracks_dependency_bytes_and_recovers_after_restore() {
    let ws = TempWorkspace::new("integrity");
    ws.write_manifest(&ManifestBuilder::new("app", "1.0.0"));
    let file = "lib/code.prpl";
    ws.write_prpl(file, "export let answer = 1");
    let digest = prpl_pkg::fetch::hash_tree_sha256(&ws.path().join("lib")).unwrap();
    ws.write_file(
        prpl_constants::LOCK_FILE,
        &format!(
            r#"[[package]]
identity = "lib"
source = {{ path = "lib" }}
tree_sha256 = "{digest}"
"#
        ),
    );
    assert!(codes(&ws, "print(1)").is_empty());
    std::fs::rename(ws.path().join("lib"), ws.path().join("missing")).unwrap();
    assert_eq!(codes(&ws, "print(1)"), ["E033"]);
    std::fs::rename(ws.path().join("missing"), ws.path().join("lib")).unwrap();
    assert!(codes(&ws, "print(1)").is_empty());
    ws.write_prpl(file, "export let answer = 2");
    assert_eq!(codes(&ws, "print(1)"), ["E033"]);
    ws.write_prpl(file, "export let answer = 1");
    assert!(codes(&ws, "print(1)").is_empty());
}

#[test]
fn dependency_cache_remains_under_its_owner() {
    let ws = TempWorkspace::new("cache");
    assert_eq!(
        prpl_pkg::lockfile::dependency_cache(ws.path()),
        ws.path().join(".prpl-cache/deps")
    );
}
