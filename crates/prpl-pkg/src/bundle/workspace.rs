//! Link declared path dependencies from an editor snapshot using the compiler's name rewriter.
//! Only direct workspace members participate. No registry, environment or network resolution.

use super::{AliasMap, ModuleSymbols, Rewriter};
use crate::graph_check::{ImportedExports, check_private_access_program};
use crate::manifest::parse_manifest;
use prpl_constants::MANIFEST_FILE;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Item, Program};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Files from the workspace snapshot, indexed by package directory.
#[derive(Default)]
pub struct Workspace {
    packages: BTreeMap<PathBuf, Package>,
}

#[derive(Default)]
struct Package {
    files: BTreeMap<PathBuf, String>,
    paths: BTreeMap<String, PathBuf>,
}

fn member(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
}

fn read_text(path: &Path) -> Option<String> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > prpl_syntax::parser::MAX_SOURCE_BYTES as u64 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

impl Workspace {
    /// Resolve members in the enclosing workspace. Virtual requests never read disk.
    pub fn load(entry: &Path, virtual_files: Option<&BTreeMap<PathBuf, String>>) -> Self {
        let mut graph = Self::default();
        let Some(dir) = entry.parent() else {
            return graph;
        };
        let Some(root) = dir.parent() else {
            return graph;
        };
        let read = |path: &Path| match virtual_files {
            Some(files) => files.get(path).cloned(),
            None => read_text(path),
        };
        let Some(manifest) = read(&root.join(MANIFEST_FILE))
            .and_then(|text| parse_manifest(&text, MANIFEST_FILE).ok()?.workspace)
        else {
            return graph;
        };
        let allowed: BTreeSet<_> = manifest
            .members
            .into_iter()
            .filter(|s| member(s))
            .map(|s| root.join(s))
            .collect();
        if !allowed.contains(dir) {
            return graph;
        }
        for path in &allowed {
            if virtual_files.is_none() && path.is_symlink() {
                continue;
            }
            let Some(text) = read(&path.join(MANIFEST_FILE)) else {
                continue;
            };
            if let Some(package) = Package::load(path, &text, &allowed, virtual_files) {
                graph.packages.insert(path.clone(), package);
            }
        }
        graph
    }

    /// Apply unsaved library edits only inside the known workspace.
    pub fn overlay(&mut self, path: &Path, text: &str) {
        if let Some(dir) = path.parent()
            && let Some(package) = self.packages.get_mut(dir)
            && crate::project::sibling(&dir.join("main.prpl"), path)
        {
            package.files.insert(path.to_owned(), text.to_owned());
        }
    }

    /// Return public declarations from an explicitly imported member.
    pub fn exports(&self, entry: &Path, name: &str) -> Vec<Item> {
        let Some(package) = entry
            .parent()
            .and_then(|dir| self.packages.get(dir))
            .and_then(|pkg| pkg.paths.get(name))
            .and_then(|dir| self.packages.get(dir))
        else {
            return Vec::new();
        };
        package
            .items(&mut Vec::new())
            .into_iter()
            .filter(|item| matches!(item, Item::Export { .. }))
            .collect()
    }

    /// Flatten reachable modules once, in dependency order, preserving entry offsets.
    pub fn link(&self, entry: &Path, program: &mut Program) -> Vec<Diagnostic> {
        let Some(dir) = entry.parent() else {
            return Vec::new();
        };
        if !self.packages.contains_key(dir) {
            return Vec::new();
        }
        let mut linker = Linker::default();
        linker.visiting.insert(dir.to_owned());
        let imports = linker.imports(self, dir, &program.items);
        let entry_symbols = ModuleSymbols::default();
        let rewrite = Rewriter::new(&entry_symbols, &imports);
        for item in &mut program.items {
            rewrite.item(item);
        }
        linker.items.append(&mut program.items);
        program.items = linker.items;
        linker.diags
    }
}

impl Package {
    fn load(
        dir: &Path,
        text: &str,
        allowed: &BTreeSet<PathBuf>,
        files: Option<&BTreeMap<PathBuf, String>>,
    ) -> Option<Self> {
        let manifest = parse_manifest(text, MANIFEST_FILE).ok()?;
        let root = dir.parent()?;
        let mut paths = BTreeMap::new();
        for (alias, spec) in manifest.dependencies {
            let Some(path) = spec.detailed().path else {
                continue;
            };
            if let Some(name) = path.strip_prefix("../")
                && member(name)
                && allowed.contains(&root.join(name))
            {
                paths.insert(alias, root.join(name));
            }
        }
        let entry = dir.join("main.prpl");
        let files = match files {
            Some(files) => files
                .iter()
                .filter(|(p, _)| crate::project::sibling(&entry, p))
                .map(|(p, text)| (p.clone(), text.clone()))
                .collect(),
            None => crate::project::disk_sources(&entry).ok()?,
        };
        Some(Self { files, paths })
    }

    fn items(&self, diagnostics: &mut Vec<Diagnostic>) -> Vec<Item> {
        let mut items = Vec::new();
        for (path, text) in &self.files {
            let parsed = prpl_syntax::parse(text, &path.display().to_string());
            diagnostics.extend(parsed.diags);
            items.extend(parsed.program.items);
        }
        items
    }
}

#[derive(Default)]
struct Linker {
    next_id: usize,
    visiting: BTreeSet<PathBuf>,
    linked: BTreeMap<PathBuf, ModuleSymbols>,
    visibility: BTreeMap<PathBuf, ImportedExports>,
    items: Vec<Item>,
    diags: Vec<Diagnostic>,
}

impl Linker {
    fn imports(&mut self, workspace: &Workspace, dir: &Path, items: &[Item]) -> AliasMap {
        let mut aliases = AliasMap::new();
        let mut exports = BTreeMap::new();
        let package = &workspace.packages[dir];
        for item in items {
            let Item::Use { path, line } = item else {
                continue;
            };
            let Some(target) = package.paths.get(path) else {
                continue;
            };
            if self.visiting.contains(target) {
                self.diags
                    .push(prpl_diag::imports::circular_import(path, *line));
            } else if let Some(symbols) = self.load(workspace, target) {
                aliases.insert(path.clone(), symbols);
                exports.insert(path.clone(), self.visibility[target].clone());
            } else {
                self.diags
                    .push(prpl_diag::symbols::unreadable_package(path, *line));
            }
        }
        check_private_access_program(items, &exports, &dir.display().to_string(), &mut self.diags);
        aliases
    }

    fn load(&mut self, workspace: &Workspace, dir: &Path) -> Option<ModuleSymbols> {
        if let Some(existing) = self.linked.get(dir) {
            return Some(existing.clone());
        }
        if self.visiting.len() >= prpl_syntax::parser::MAX_PARSE_DEPTH {
            return None;
        }
        let raw = workspace.packages.get(dir)?.items(&mut self.diags);
        let mut visibility = ImportedExports::default();
        for item in &raw {
            match item {
                Item::Export { item, .. } => {
                    visibility.record_declaration(item, true);
                }
                Item::Stmt(statement) if !visibility.record_declaration(item, false) => {
                    self.diags.push(prpl_diag::imports::non_entry_statement(
                        dir.display().to_string(),
                        crate::graph_check::stmt_line(statement),
                    ));
                }
                Item::Stmt(_) => {}
                _ => {
                    visibility.record_declaration(item, false);
                }
            }
        }
        self.visibility.insert(dir.to_owned(), visibility);
        self.visiting.insert(dir.to_owned());
        let prefix = format!("__m{}__", self.next_id);
        self.next_id += 1;
        let local = ModuleSymbols::collect(prefix, &raw);
        let imports = self.imports(workspace, dir, &raw);
        let rewrite = Rewriter::new(&local, &imports);
        for item in raw {
            let mut item = match item {
                Item::Use { ref path, .. } if path.starts_with("std/") => {
                    self.items.push(item);
                    continue;
                }
                Item::Use { .. } | Item::TestDecl(_) | Item::ProveDecl(_) => continue,
                Item::Export { item, .. } => *item,
                other => other,
            };
            rewrite.item(&mut item);
            self.items.push(item);
        }
        self.visiting.remove(dir);
        self.linked.insert(dir.to_owned(), local.clone());
        Some(local)
    }
}
