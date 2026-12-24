//! Overlay unsaved buffers on the current package without changing cursor offsets.
use crate::spelling::{Workspace, file_path};
use prpl_syntax::ast::Item;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FILE_SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'.')
    .remove(b'-')
    .remove(b'_')
    .remove(b'~');

impl Workspace {
    pub(crate) fn has_manifest(&self, entry: &std::path::Path) -> bool {
        let Some(parent) = entry.parent() else {
            return false;
        };
        let manifest = parent.join(prpl_constants::MANIFEST_FILE);
        self.files.as_ref().map_or_else(
            || prpl_pkg::manifest::has_manifest(parent),
            |files| files.contains_key(&manifest),
        )
    }

    pub(crate) fn affected_by_manifest(
        &self,
        entry: &Path,
        changed: &Path,
        edits: &BTreeMap<PathBuf, &str>,
    ) -> bool {
        let Some(dir) = changed.parent() else {
            return false;
        };
        if entry.starts_with(dir) {
            return true;
        }
        if let Some(files) = &self.files {
            return prpl_pkg::bundle::workspace::Workspace::with_manifests(
                entry,
                Some(files),
                edits,
            )
            .contains_package(dir);
        }
        dir.parent() == entry.parent().and_then(Path::parent) && self.has_manifest(dir)
    }

    fn siblings(
        &self,
        docs: &BTreeMap<String, String>,
        entry: &std::path::Path,
    ) -> BTreeMap<std::path::PathBuf, String> {
        let mut sources = match &self.files {
            _ if !self.has_manifest(entry) => BTreeMap::new(),
            Some(files) => files
                .iter()
                .filter(|(path, _)| prpl_pkg::project::sibling(entry, path))
                .map(|(path, text)| (path.clone(), text.clone()))
                .collect(),
            None => prpl_pkg::project::disk_sources(entry).unwrap_or_default(),
        };
        for (name, text) in docs {
            if let Some(path) = file_path(name)
                && prpl_pkg::project::sibling(entry, &path)
            {
                sources.insert(path, text.clone());
            }
        }
        sources
    }

    pub(crate) fn symbols(
        &self,
        docs: &BTreeMap<String, String>,
        uri: &str,
    ) -> BTreeMap<String, String> {
        let mut visible = BTreeMap::new();
        if let Some(text) = docs.get(uri) {
            visible.insert(uri.to_owned(), text.clone());
        }
        let Some(entry) = file_path(uri) else {
            return visible;
        };
        let Some((parent, _)) = uri.rsplit_once('/') else {
            return visible;
        };
        for (path, text) in self.siblings(docs, &entry) {
            let Some(name) = path.file_name().and_then(|part| part.to_str()) else {
                continue;
            };
            let encoded = percent_encoding::utf8_percent_encode(name, FILE_SEGMENT);
            let opened = docs
                .keys()
                .find(|key| file_path(key).as_ref() == Some(&path));
            let key = opened
                .cloned()
                .unwrap_or_else(|| format!("{parent}/{encoded}"));
            visible.insert(key, text);
        }
        visible
    }

    pub(crate) fn declarations(&self, docs: &BTreeMap<String, String>, uri: &str) -> Vec<Item> {
        let Some(entry) = file_path(uri) else {
            return Vec::new();
        };
        if !self.has_manifest(&entry) {
            return Vec::new();
        }

        let sources = self.siblings(docs, &entry);
        let mut items = Vec::new();
        for (path, text) in sources {
            let active = docs.get(uri).map_or("", String::as_str);
            let mut parsed =
                prpl_syntax::parser::parse_after(&text, &path.display().to_string(), active);
            if parsed.diags.is_empty() {
                prpl_syntax::link::scope_imports(&mut parsed.program.items);
                items.extend(parsed.program.items);
            }
        }
        items
    }
}

#[derive(Default)]
pub(crate) struct Scope {
    manifest: Option<prpl_pkg::PkgResult<String>>,
    siblings: Vec<Item>,
    workspace: prpl_pkg::bundle::workspace::Workspace,
    entry: std::path::PathBuf,
}

pub(crate) fn is_manifest(path: &Path) -> bool {
    path.file_name().and_then(|p| p.to_str()) == Some(prpl_constants::MANIFEST_FILE)
}

pub(crate) fn diagnostic_uri(path: &str) -> Option<String> {
    let path = path.strip_prefix('/')?;
    let segments = path
        .split('/')
        .map(|s| percent_encoding::utf8_percent_encode(s, FILE_SEGMENT).to_string())
        .collect::<Vec<_>>();
    Some(format!("file:///{}", segments.join("/")))
}

pub(crate) fn manifest_edits(docs: &BTreeMap<String, String>) -> BTreeMap<PathBuf, &str> {
    docs.iter()
        .filter_map(|(name, text)| {
            let path = file_path(name)?;
            is_manifest(&path).then_some((path, text.as_str()))
        })
        .collect()
}

impl Workspace {
    fn manifest(
        &self,
        entry: &Path,
        edits: &BTreeMap<PathBuf, &str>,
    ) -> Option<prpl_pkg::PkgResult<String>> {
        let path = entry.parent()?.join(prpl_constants::MANIFEST_FILE);
        if let Some(text) = edits.get(&path) {
            return Some(Ok((*text).to_owned()));
        }
        if let Some(files) = &self.files {
            return files.get(&path).cloned().map(Ok);
        }
        if !self.has_manifest(entry) {
            return None;
        }
        let text = path
            .symlink_metadata()
            .ok()
            .filter(|m| m.is_file() && m.len() <= prpl_syntax::parser::MAX_SOURCE_BYTES as u64)
            .and_then(|_| std::fs::read_to_string(&path).ok());
        Some(text.ok_or_else(|| {
            Box::new(prpl_diag::manifest::read_manifest(
                path.display().to_string(),
                1,
            ))
        }))
    }

    pub(crate) fn scope(&self, docs: &BTreeMap<String, String>, uri: &str) -> Scope {
        let Some(entry) = file_path(uri) else {
            return Scope::default();
        };
        let siblings = self.declarations(docs, uri);
        let edits = manifest_edits(docs);
        let manifest = self.manifest(&entry, &edits);
        let mut workspace = prpl_pkg::bundle::workspace::Workspace::with_manifests(
            &entry,
            self.files.as_ref(),
            &edits,
        );
        for (name, text) in docs {
            if let Some(path) = file_path(name) {
                workspace.overlay(&path, text);
            }
        }
        Scope {
            manifest,
            siblings,
            workspace,
            entry,
        }
    }
}

impl Scope {
    pub(crate) fn link(
        mut self,
        program: &mut prpl_syntax::ast::Program,
    ) -> Vec<prpl_diag::Diagnostic> {
        let manifest = match self.manifest.transpose() {
            Ok(value) => value,
            Err(error) => return vec![*error],
        };
        let mut diagnostics = manifest
            .as_deref()
            .map(|manifest| {
                prpl_pkg::graph_check::import_permissions(
                    program,
                    manifest,
                    &self.entry.display().to_string(),
                )
            })
            .unwrap_or_default();
        if diagnostics.iter().any(|d| d.code == prpl_diag::code::E050) {
            return diagnostics;
        }
        self.siblings.append(&mut program.items);
        program.items = self.siblings;
        diagnostics.extend(self.workspace.link(&self.entry, program));
        diagnostics
    }

    pub(crate) fn exports(&self, module: &str) -> Vec<Item> {
        self.workspace.exports(&self.entry, module)
    }
}
