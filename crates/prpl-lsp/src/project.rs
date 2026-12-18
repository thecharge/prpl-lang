//! Overlay unsaved buffers on the current package without changing cursor offsets.
use crate::spelling::{Workspace, file_path};
use prpl_syntax::ast::Item;
use std::collections::BTreeMap;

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
        self.files
            .as_ref()
            .map_or_else(|| manifest.is_file(), |files| files.contains_key(&manifest))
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
            let parsed =
                prpl_syntax::parser::parse_after(&text, &path.display().to_string(), active);
            if parsed.diags.is_empty() {
                items.extend(parsed.program.items);
            }
        }
        items
    }
}

#[derive(Default)]
pub(crate) struct Scope {
    siblings: Vec<Item>,
    workspace: prpl_pkg::bundle::workspace::Workspace,
    entry: std::path::PathBuf,
}

impl Workspace {
    pub(crate) fn scope(&self, docs: &BTreeMap<String, String>, uri: &str) -> Scope {
        let Some(entry) = file_path(uri) else {
            return Scope::default();
        };
        let siblings = self.declarations(docs, uri);
        let mut workspace =
            prpl_pkg::bundle::workspace::Workspace::load(&entry, self.files.as_ref());
        for (name, text) in docs {
            if let Some(path) = file_path(name) {
                workspace.overlay(&path, text);
            }
        }
        Scope {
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
        self.siblings.append(&mut program.items);
        program.items = self.siblings;
        self.workspace.link(&self.entry, program)
    }

    pub(crate) fn exports(&self, module: &str, text: &str) -> Vec<Item> {
        let exports = self.workspace.exports(&self.entry, module);
        if !exports.is_empty()
            && prpl_syntax::parse(text, &self.entry.display().to_string())
                .program
                .items
                .iter()
                .any(|item| matches!(item, Item::Use { path, .. } if path == module))
        {
            return exports;
        }
        Vec::new()
    }
}
