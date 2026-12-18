//! Resolve editor spelling rules against disk or the browser's project files.

use percent_encoding::percent_decode_str;
use prpl_spell::{SpellChecker, SpellConfig, SpellIssue};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

#[derive(Default, Debug)]
pub(crate) struct Workspace {
    pub(crate) files: Option<BTreeMap<PathBuf, String>>,
}

pub(crate) fn file_path(uri: &str) -> Option<PathBuf> {
    let uri_path = uri.strip_prefix("file://")?;
    let local = uri_path
        .strip_prefix("localhost/")
        .map_or_else(|| uri_path.strip_prefix('/'), Some)?;
    let decoded = percent_decode_str(local).decode_utf8().ok()?;
    let path = Path::new(&*decoded);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    Some(Path::new("/").join(path))
}

impl Workspace {
    pub(crate) fn configure(&mut self, settings: &Value) {
        if let Some(files) = settings["projectFiles"].as_object() {
            self.files = Some(
                files
                    .iter()
                    .filter_map(|(uri, contents)| {
                        Some((file_path(uri)?, contents.as_str()?.to_owned()))
                    })
                    .collect(),
            );
        }
    }

    fn package(&self, path: &Path) -> Option<(PathBuf, SpellConfig)> {
        let directory = path.parent()?;
        if let Some(files) = &self.files {
            for root in directory.ancestors() {
                if let Some(manifest) = files.get(&root.join(prpl_constants::MANIFEST_FILE)) {
                    let mut cfg = SpellConfig::from_manifest(manifest).unwrap_or_default();
                    if let Some(dictionary) = &cfg.dictionary_file {
                        let path = Path::new(dictionary);
                        if path
                            .components()
                            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
                            && let Some(words) = files.get(&root.join(path))
                        {
                            cfg.add_dictionary_words(words);
                        }
                    }
                    return Some((root.to_owned(), cfg));
                }
            }
            return None;
        }
        #[cfg(not(target_family = "wasm"))]
        if let Some(root) = SpellConfig::package_root(directory) {
            let config = SpellConfig::for_package(&root);
            return Some((root, config));
        }
        None
    }

    pub(crate) fn issues(&self, uri: &str, source: &str) -> Vec<SpellIssue> {
        let path = file_path(uri);
        let package = path.as_deref().and_then(|path| self.package(path));
        let (root, config) = package.unwrap_or_default();
        let label = path
            .as_deref()
            .and_then(|p| p.strip_prefix(root).ok())
            .and_then(Path::to_str)
            .unwrap_or(uri);
        SpellChecker::new(config).check_prpl(label, source)
    }

    pub(crate) fn affected(&self, uri: &str, changes: &[Value]) -> bool {
        let Some(document) = file_path(uri) else {
            return false;
        };
        let package = self.package(&document);
        changes
            .iter()
            .filter_map(|change| file_path(change["uri"].as_str()?))
            .any(|changed| {
                if changed.file_name().and_then(|name| name.to_str())
                    == Some(prpl_constants::MANIFEST_FILE)
                {
                    return changed
                        .parent()
                        .is_some_and(|parent| document.starts_with(parent));
                }
                if prpl_pkg::project::sibling(&document, &changed) && self.has_manifest(&document) {
                    return true;
                }
                package.as_ref().is_some_and(|(root, config)| {
                    config
                        .dictionary_file
                        .as_ref()
                        .is_some_and(|name| root.join(name) == changed)
                })
            })
    }
}
