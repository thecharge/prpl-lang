//! Exercise the real Payments project through the same snapshot used by editor tools.
use prpl_pkg::bundle::workspace::Workspace;
use prpl_syntax::ast::Item;
use prpl_test_support::ManifestBuilder;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ENTRY: &str = "app/main.prpl";

fn snapshot() -> BTreeMap<PathBuf, String> {
    let root = Path::new("../../examples/21_payments_workspace");
    let mut files = BTreeMap::new();
    for dir in ["", "app", "money", "risk", "ledger"] {
        let path = Path::new(dir).join(prpl_constants::MANIFEST_FILE);
        files.insert(
            path.clone(),
            std::fs::read_to_string(root.join(path)).unwrap(),
        );
        if !dir.is_empty() {
            let path = Path::new(dir).join(if dir == "app" {
                "main.prpl"
            } else {
                "lib.prpl"
            });
            files.insert(
                path.clone(),
                std::fs::read_to_string(root.join(path)).unwrap(),
            );
        }
    }
    files
}

fn link(files: &BTreeMap<PathBuf, String>) -> (Vec<String>, Vec<String>) {
    let entry = Path::new(ENTRY);
    let mut parsed = prpl_syntax::parse(&files[entry], ENTRY);
    let graph = Workspace::load(entry, Some(files));
    let diagnostics = graph.link(entry, &mut parsed.program);
    let names = parsed
        .program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::FnDecl(f) => Some(f.name.clone()),
            _ => None,
        })
        .collect();
    (
        names,
        diagnostics.into_iter().map(|diag| diag.code).collect(),
    )
}

#[test]
fn path_dependencies_in_virtual_projects_do_not_need_a_workspace_root() {
    let app = |grant| {
        ManifestBuilder::new("app", "1.0.0")
            .raw_section(&format!(
                "[capabilities]\nfs = \"read\"\n[dependencies]\ndata = {{ path = \"../money\", capabilities = {{ fs = \"{grant}\" }} }}\n"
            ))
            .build_toml()
    };
    let lib = Path::new("money/lib.prpl");
    let read = "fn value(): bool { return is_ok(`fixture` |> read) }\n";
    let mut files = BTreeMap::from([
        (ENTRY.into(), "use `data`\nprint(data.value())".into()),
        ("app/pkg.toml".into(), app("none")),
        (
            "money/pkg.toml".into(),
            "[capabilities]\nfs = \"read\"\n".into(),
        ),
        (lib.to_owned(), format!("export {read}")),
    ]);
    assert_eq!(link(&files).1, ["E015"]);
    files.insert("app/pkg.toml".into(), app("read"));
    files.insert(lib.to_owned(), read.to_owned());
    assert_eq!(link(&files).1, ["E002"]);
    files.insert(lib.to_owned(), format!("export {read}"));
    let (names, diags) = link(&files);
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(names.len(), 1);
    files.insert("money/pkg.toml".into(), "[capabilities]\nfs = true".into());
    assert_eq!(link(&files).1, ["E050"]);
    files.remove(Path::new("money/pkg.toml"));
    assert_eq!(link(&files).1, ["E050"]);
}

#[test]
fn declared_subdirectories_in_a_virtual_snapshot_retain_permissions() {
    let files = BTreeMap::from([
        (ENTRY.into(), "use `data`\nprint(data.value())".into()),
        (
            "app/pkg.toml".into(),
            ManifestBuilder::new("app", "1.0.0")
                .dep_path("data", "./money")
                .build_toml(),
        ),
        (
            "app/money/pkg.toml".into(),
            "[capabilities]\nfs = \"read\"\n".into(),
        ),
        (
            "app/money/lib.prpl".into(),
            "export fn value(): bool { return is_ok(`fixture` |> read) }\n".into(),
        ),
    ]);
    assert_eq!(link(&files).1, ["E015"]);
}

#[test]
fn shared_dependency_is_emitted_once_and_unreferenced_members_stay_out() {
    let mut files = snapshot();
    let (names, diagnostics) = link(&files);
    assert!(diagnostics.is_empty());
    assert_eq!(names.len(), 6);
    assert_eq!(
        names
            .iter()
            .filter(|n| n.ends_with("fee_minor_units"))
            .count(),
        1
    );
    files.insert(
        ENTRY.into(),
        "use `ledger`\nprint(ledger.net_settlement(100, 25))".into(),
    );
    let (names, diagnostics) = link(&files);
    assert!(diagnostics.is_empty());
    assert_eq!(names.len(), 3);
    assert!(!names.iter().any(|name| name.contains("risk")));
}

#[test]
fn reject_cycles_private_calls_and_import_time_side_effects_then_recover() {
    let mut files = snapshot();
    let original = files[Path::new("money/lib.prpl")].clone();
    files.insert(
        "money/lib.prpl".into(),
        "fn to_minor_units(): int { return 1 }\nprint(1)".into(),
    );
    let (_, errors) = link(&files);
    assert!(errors.iter().any(|code| code == "E002"));
    assert!(errors.iter().any(|code| code == "E034"));
    let manifest = ManifestBuilder::new("money", "1.0.0")
        .dep_path("ledger", "../ledger")
        .build_toml();
    files.insert("money/pkg.toml".into(), manifest);
    files.insert("money/lib.prpl".into(), format!("use `ledger`\n{original}"));
    assert!(link(&files).1.iter().any(|code| code == "E013"));
    files.insert("money/lib.prpl".into(), original);
    assert!(link(&files).1.is_empty());
}

#[test]
fn virtual_paths_do_not_escape_or_expand_missing_packages() {
    for target in ["../../outside", "/absolute", "missing"] {
        let files = BTreeMap::from([
            (ENTRY.into(), "use `data`\nprint(data.value())".into()),
            (
                "app/pkg.toml".into(),
                ManifestBuilder::new("app", "1.0.0")
                    .dep_path("data", target)
                    .build_toml(),
            ),
        ]);
        let expected = if target == "missing" { "E050" } else { "E001" };
        assert_eq!(link(&files).1, [expected], "{target}");
    }
}
