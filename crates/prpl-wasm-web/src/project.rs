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
