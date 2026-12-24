//! Select the same package for browser execution and inspection.
use prpl_syntax::parser::ParseOutput;
use std::collections::BTreeMap;
use std::path::Path;

fn sources<'a>(
    file: &'a str,
    files: &'a BTreeMap<String, String>,
) -> impl Iterator<Item = (&'a Path, &'a str)> {
    let entry = Path::new(file);
    let manifest = entry
        .parent()
        .unwrap_or(Path::new(""))
        .join(prpl_constants::MANIFEST_FILE);
    let package = manifest
        .to_str()
        .is_some_and(|path| files.contains_key(path));
    files.iter().filter_map(move |(name, text)| {
        let path = Path::new(name);
        (package && prpl_pkg::project::sibling(entry, path)).then_some((path, text.as_str()))
    })
}

pub(super) fn include_siblings(parsed: &mut ParseOutput, file: &str, json: &str) {
    prepare(parsed, file, &super::parse_string_map(json));
}

fn prepare(parsed: &mut ParseOutput, file: &str, files: &BTreeMap<String, String>) {
    prpl_pkg::project::prepend(parsed, sources(file, files));
    let path = Path::new(file).with_file_name(prpl_constants::MANIFEST_FILE);
    if let Some(manifest) = path.to_str().and_then(|name| files.get(name)) {
        parsed
            .diags
            .extend(prpl_pkg::graph_check::import_permissions(
                &parsed.program,
                manifest,
                file,
            ));
    }
    if parsed.program.items.iter().any(|item| matches!(item, prpl_syntax::ast::Item::Use { path, .. } if !path.starts_with("std/"))) {
        let paths = files.iter().filter(|(name, _)| {
            let path = Path::new(name);
            path.extension().is_some_and(|ext| ext == prpl_constants::PRPL_FILE_EXT)
                || path.file_name().is_some_and(|n| n == prpl_constants::MANIFEST_FILE)
        }).map(|(name, text)| (std::path::PathBuf::from(name), text.clone())).collect();
        let entry = Path::new(file);
        let workspace = prpl_pkg::bundle::workspace::Workspace::load(entry, Some(&paths));
        parsed.diags.extend(workspace.link(entry, &mut parsed.program));
    }
}

pub(super) fn parse_project(
    source: &str,
    file: &str,
    files: &BTreeMap<String, String>,
) -> ParseOutput {
    let mut parsed = prpl_syntax::parse(source, file);
    prepare(&mut parsed, file, files);
    parsed
}

#[test]
fn virtual_packages_check_grants_before_execution() {
    let source = "print(is_ok(read(`input`)))";
    for (grants, code) in [
        ("fs_read = [\"./data\"]", Some("E050")),
        ("fs = \"none\"", Some("E015")),
        ("fs = \"read\"", None),
        ("fs = \"write\"", None),
    ] {
        let files = BTreeMap::from([("app/pkg.toml".into(), format!("[capabilities]\n{grants}"))]);
        let result = parse_project(source, "app/main.prpl", &files);
        assert_eq!(result.diags.first().map(|d| d.code.as_str()), code);
    }
}

#[test]
fn virtual_packages_resolve_declared_paths_with_and_without_a_workspace() {
    let source = "use `data`\nprint(data.value())";
    let library = "fn value(): bool { return is_ok(`input` |> read) }\n";
    for (entry, manifest, relative, child) in [
        ("app/main.prpl", "app/pkg.toml", "../money", "money"),
        ("main.prpl", "pkg.toml", "./money", "money"),
        (
            "app/main.prpl",
            "app/pkg.toml",
            "lib/./money",
            "app/lib/money",
        ),
    ] {
        let grant = |fs| {
            format!(
                "[capabilities]\nfs = \"read\"\n[dependencies]\ndata = {{ path = \"{relative}\", capabilities = {{ fs = \"{fs}\" }} }}\n"
            )
        };
        let mut files = BTreeMap::from([
            (manifest.into(), grant("none")),
            (
                format!("{child}/pkg.toml"),
                "[capabilities]\nfs = \"read\"\n".into(),
            ),
            (format!("{child}/lib.prpl"), format!("export {library}")),
        ]);
        let parsed = parse_project(source, entry, &files);
        assert_eq!(parsed.diags.len(), 1, "{entry}: {:?}", parsed.diags);
        assert_eq!(parsed.diags[0].code, "E015");
        files.insert(manifest.into(), grant("read"));
        let parsed = parse_project(source, entry, &files);
        assert!(parsed.diags.is_empty(), "{entry}: {:?}", parsed.diags);
        assert!(
            parsed
                .program
                .items
                .iter()
                .any(|item| matches!(item, prpl_syntax::ast::Item::FnDecl(_)))
        );
        files.insert(format!("{child}/lib.prpl"), library.into());
        let parsed = parse_project(source, entry, &files);
        assert_eq!(parsed.diags.len(), 1, "{entry}: {:?}", parsed.diags);
        assert_eq!(parsed.diags[0].code, "E002");
    }
}
