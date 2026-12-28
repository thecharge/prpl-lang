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

// Rename includes tests and entry points, unlike declaration lookup. Apply the
// same package boundary to disk files, in-memory projects and unsaved buffers.
fn rename_candidate(entry: &Path, path: &Path) -> bool {
    path.parent() == entry.parent()
        && path
            .extension()
            .is_some_and(|ext| ext == prpl_constants::PRPL_FILE_EXT)
}

fn read_rename_callers(
    entry: &Path,
    children: impl IntoIterator<Item = std::io::Result<std::fs::DirEntry>>,
    file_type: impl Fn(&std::fs::DirEntry) -> std::io::Result<std::fs::FileType>,
) -> Option<BTreeMap<PathBuf, String>> {
    let mut callers = BTreeMap::new();
    for child in children {
        let child = child.ok()?;
        let path = child.path();
        if rename_candidate(entry, &path) && file_type(&child).ok()?.is_file() {
            let text = std::fs::read_to_string(&path).ok()?;
            callers.insert(path, text);
        }
    }
    Some(callers)
}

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

    fn rename_callers(&self, entry: &Path) -> Option<BTreeMap<PathBuf, String>> {
        let directory = entry.parent()?;
        if let Some(files) = &self.files {
            return Some(
                files
                    .iter()
                    .filter(|(p, _)| rename_candidate(entry, p))
                    .map(|(p, s)| (p.clone(), s.clone()))
                    .collect(),
            );
        }
        read_rename_callers(
            entry,
            std::fs::read_dir(directory).ok()?,
            std::fs::DirEntry::file_type,
        )
    }

    pub(crate) fn rename_sources(
        &self,
        docs: &BTreeMap<String, String>,
        uri: &str,
    ) -> Option<BTreeMap<String, String>> {
        let (Some((prefix, _)), Some(entry)) = (uri.rsplit_once('/'), file_path(uri)) else {
            return Some(self.symbols(docs, uri));
        };
        let sources = if self.has_manifest(&entry) {
            self.rename_callers(&entry)?
        } else {
            BTreeMap::new()
        };
        let saved = sources.into_iter().map(|(path, text)| (path, None, text));
        let edits = docs.iter().filter_map(|(opened, text)| {
            let path = file_path(opened)?;
            rename_candidate(&entry, &path).then(|| (path, Some(opened), text.clone()))
        });
        let mut visible = BTreeMap::new();
        // Keep a client's spelling of the URI, including a localhost authority.
        // Never issue a partial rename if a saved source cannot be represented.
        for (path, opened, text) in saved.chain(edits) {
            let leaf = path.file_name().and_then(std::ffi::OsStr::to_str)?;
            let name = percent_encoding::utf8_percent_encode(leaf, FILE_SEGMENT);
            let canonical = format!("{prefix}/{name}");
            let key = if let Some(opened) = opened {
                visible.remove(&canonical);
                opened.clone()
            } else {
                canonical
            };
            visible.insert(key, text);
        }
        Some(visible)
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
            let label = path.display().to_string();
            let mut parsed = prpl_syntax::parser::parse_after(&text, &label, active);
            if parsed.diags.is_empty() {
                prpl_syntax::link::scope_imports(&mut parsed.program.items);
                prpl_syntax::link::scope_file_locals(&label, &mut parsed.program.items);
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

#[cfg(test)]
mod rename_source_tests {
    use super::*;
    use std::fs;

    #[test]
    fn in_memory_callers_stay_in_the_package_and_open_uri_replaces_disk_uri() {
        let entry = "file:///app/main.prpl";
        let opened = "file://localhost/app/caller%20test.prpl";
        let files = BTreeMap::from([
            (PathBuf::from("/app/main.prpl"), "print(stale())".to_owned()),
            (
                PathBuf::from("/app/caller test.prpl"),
                "print(stale())".to_owned(),
            ),
            (
                PathBuf::from("/app/lib_test.prpl"),
                "test `call` { assert(ok()) }".to_owned(),
            ),
            (PathBuf::from("/app/readme.md"), "not source".to_owned()),
            (
                PathBuf::from("/app/sub/helper.prpl"),
                "other package".to_owned(),
            ),
        ]);
        let docs = BTreeMap::from([
            (entry.to_owned(), "print(ok())".to_owned()),
            (opened.to_owned(), "let result = ok()".to_owned()),
            ("file:///app/readme.md".to_owned(), "not source".to_owned()),
            ("file:///app/README".to_owned(), "no extension".to_owned()),
            ("file:///other/entry.prpl".to_owned(), "foreign".to_owned()),
            ("untitled:notes".to_owned(), "notes".to_owned()),
        ]);
        let mut wanted = BTreeMap::from([
            (entry.to_owned(), "print(ok())".to_owned()),
            (opened.to_owned(), "let result = ok()".to_owned()),
        ]);
        let mut workspace = Workspace { files: Some(files) };
        assert_eq!(workspace.rename_sources(&docs, entry).unwrap(), wanted);
        workspace
            .files
            .as_mut()
            .unwrap()
            .insert(PathBuf::from("/app/pkg.toml"), String::new());
        wanted.insert(
            "file:///app/lib_test.prpl".to_owned(),
            "test `call` { assert(ok()) }".to_owned(),
        );
        assert_eq!(workspace.rename_sources(&docs, entry).unwrap(), wanted);
    }

    #[test]
    fn unsaved_document_only_renames_its_own_buffer() {
        let uri = "untitled:session";
        let docs = BTreeMap::from([
            (uri.to_owned(), "print(ok())".to_owned()),
            (
                "file:///work/main.prpl".to_owned(),
                "print(other())".to_owned(),
            ),
        ]);
        assert_eq!(
            Workspace::default().rename_sources(&docs, uri),
            Some(BTreeMap::from([(uri.to_owned(), "print(ok())".to_owned())]))
        );
    }

    #[test]
    fn disk_callers_require_a_directory_and_only_include_regular_source_files() {
        let workspace = Workspace::default();
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let entry = dir.join("main.prpl");
        assert!(workspace.rename_callers(Path::new("/")).is_none());
        assert!(
            workspace
                .rename_callers(&dir.join("missing/main.prpl"))
                .is_none()
        );
        fs::write(&entry, "print(ok())").unwrap();
        fs::write(dir.join("notes.txt"), "ok()").unwrap();
        fs::create_dir(dir.join("sub.prpl")).unwrap();
        fs::write(dir.join("sub.prpl/file.prpl"), "print(other())").unwrap();
        assert_eq!(
            workspace.rename_callers(&entry),
            Some(BTreeMap::from([(entry.clone(), "print(ok())".to_owned())]))
        );
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_source_or_unencodable_name_stops_the_whole_rename_until_repaired() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("pkg.toml"), "").unwrap();
        fs::write(dir.join("main.prpl"), "print(ok())").unwrap();
        let uri = diagnostic_uri(dir.join("main.prpl").to_str().unwrap()).unwrap();
        let docs = BTreeMap::new();
        let workspace = Workspace::default();
        let sources = || workspace.rename_sources(&docs, &uri);
        let path = dir.join("extra file.prpl");
        fs::write(&path, [0xff]).unwrap();
        assert!(sources().is_none());
        fs::write(&path, "let x = ok()").unwrap();
        let good = sources().unwrap();
        let extra = diagnostic_uri(path.to_str().unwrap()).unwrap();
        assert_eq!(good.len(), 2);
        assert_eq!(good[&extra], "let x = ok()");
        let bad = dir.join(OsStr::from_bytes(b"bad-\xff.prpl"));
        fs::rename(&path, &bad).unwrap();
        assert!(sources().is_none());
        fs::rename(&bad, &path).unwrap();
        assert_eq!(sources().unwrap(), good);
    }

    #[test]
    fn failed_directory_or_metadata_read_discards_partial_rename_and_allows_retry() {
        use std::io::{Error, ErrorKind};
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let entry = dir.join("a.prpl");
        let other = dir.join("b.prpl");
        fs::write(&entry, "fn ok(): bool { return true }").unwrap();
        fs::write(&other, "print(ok())").unwrap();
        let interrupted = fs::read_dir(dir)
            .unwrap()
            .chain([Err(Error::from(ErrorKind::Interrupted))]);
        assert!(read_rename_callers(&entry, interrupted, fs::DirEntry::file_type).is_none());
        let mut files = fs::read_dir(dir)
            .unwrap()
            .collect::<std::io::Result<Vec<_>>>()
            .unwrap();
        files.sort_by_key(fs::DirEntry::file_name);
        let attributes = |child: &fs::DirEntry| {
            if child.path() == other {
                Err(Error::from(ErrorKind::PermissionDenied))
            } else {
                child.file_type()
            }
        };
        assert!(read_rename_callers(&entry, files.into_iter().map(Ok), attributes).is_none());
        let recovered = Workspace::default().rename_callers(&entry).unwrap();
        assert_eq!(recovered.len(), 2);
        assert_eq!(recovered[&entry], "fn ok(): bool { return true }");
        assert_eq!(recovered[&other], "print(ok())");
    }

    #[test]
    fn unsupported_authorities_and_invalid_utf8_stay_local_to_the_open_buffer() {
        let workspace = Workspace::default();
        for uri in ["file://other/app/main.prpl", "file:///app/%FF.prpl"] {
            let docs = BTreeMap::from([
                (uri.to_owned(), "print(1)".to_owned()),
                ("file:///app/shared.prpl".to_owned(), "print(2)".to_owned()),
            ]);
            assert_eq!(
                workspace.rename_sources(&docs, uri),
                Some(BTreeMap::from([(uri.to_owned(), "print(1)".to_owned())]))
            );
        }
    }
}
