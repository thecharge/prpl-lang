//! Link declared path dependencies from an editor snapshot using the compiler's name rewriter.
//! No registry, environment or network resolution. Disk reads are limited to direct workspace members.

use super::{AliasMap, ModuleSymbols, Rewriter};
use crate::manifest::{parse_manifest, parse_runtime_settings};
use crate::permissions::Policies;
use prpl_config::manifest::RuntimeSettings;
use prpl_constants::MANIFEST_FILE;
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Item, Program};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Files from the workspace snapshot, indexed by package directory.
#[derive(Default)]
pub struct Workspace {
    packages: BTreeMap<PathBuf, Package>,
    invalid: BTreeMap<PathBuf, Diagnostic>,
}

#[derive(Default)]
struct Package {
    files: BTreeMap<PathBuf, String>,
    paths: BTreeMap<String, PathBuf>,
    settings: RuntimeSettings,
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

/// Disk sessions read only named workspace members. A virtual session can
/// resolve declared paths within its snapshot without opening any host file.
fn disk_members(dir: &Path, read: &impl Fn(&Path) -> Option<String>) -> Option<BTreeSet<PathBuf>> {
    let root = dir.parent()?;
    let text = read(&root.join(MANIFEST_FILE))?;
    let workspace = parse_manifest(&text, MANIFEST_FILE).ok()?.workspace?;
    let members: BTreeSet<_> = workspace
        .members
        .into_iter()
        .filter(|s| member(s))
        .map(|s| root.join(s))
        .collect();
    members.contains(dir).then_some(members)
}

fn dependency(dir: &Path, path: &str, members: Option<&BTreeSet<PathBuf>>) -> Option<PathBuf> {
    if let Some(allowed) = members {
        let name = path.strip_prefix("../").filter(|name| member(name))?;
        let target = dir.parent()?.join(name);
        return allowed.contains(&target).then_some(target);
    }
    let mut target = dir.to_owned();
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) => target.push(name),
            Component::CurDir => {}
            Component::ParentDir if target.pop() => {}
            _ => return None,
        }
    }
    Some(target)
}

impl Workspace {
    /// Resolve members in the enclosing workspace. Virtual requests never read disk.
    pub fn load(entry: &Path, virtual_files: Option<&BTreeMap<PathBuf, String>>) -> Self {
        Self::with_manifests(entry, virtual_files, &BTreeMap::new())
    }

    /// Resolve unsaved manifests before constructing edges. A virtual snapshot
    /// remains self contained even when an edited package no longer parses.
    pub fn with_manifests(
        entry: &Path,
        virtual_files: Option<&BTreeMap<PathBuf, String>>,
        edits: &BTreeMap<PathBuf, &str>,
    ) -> Self {
        let mut graph = Self::default();
        let Some(dir) = entry.parent() else {
            return graph;
        };
        let read = |path: &Path| {
            edits
                .get(path)
                .map(|s| (*s).to_owned())
                .or_else(|| match virtual_files {
                    Some(files) => files.get(path).cloned(),
                    None => read_text(path),
                })
        };
        let members = if let Some(files) = virtual_files {
            let file = dir.join(MANIFEST_FILE);
            if !files.contains_key(&file) && !edits.contains_key(&file) {
                return graph;
            }
            None
        } else {
            let Some(allowed) = disk_members(dir, &read) else {
                return graph;
            };
            Some(allowed)
        };
        let mut pending = BTreeSet::from([dir.to_owned()]);
        let mut seen = BTreeSet::new();
        while let Some(path) = pending.pop_first() {
            if !seen.insert(path.clone()) || (virtual_files.is_none() && path.is_symlink()) {
                continue;
            }
            let file = path.join(MANIFEST_FILE);
            let name = file.display().to_string();
            let settings = read(&file)
                .ok_or_else(|| Box::new(prpl_diag::manifest::read_manifest(&name, 1)))
                .and_then(|text| parse_runtime_settings(&text, &name));
            match settings {
                Ok(settings) => {
                    if let Some(package) =
                        Package::load(&path, settings, members.as_ref(), virtual_files)
                    {
                        pending.extend(package.paths.values().cloned());
                        graph.packages.insert(path, package);
                    }
                }
                Err(error) => {
                    graph.invalid.insert(path, *error);
                }
            }
        }
        graph
    }

    /// Identify open documents affected by a manifest edit, including repairs.
    pub fn contains_package(&self, dir: &Path) -> bool {
        self.packages.contains_key(dir) || self.invalid.contains_key(dir)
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
            .items(&mut Vec::new(), &mut Policies::default(), &mut Vec::new())
            .into_iter()
            .filter(|item| matches!(item, Item::Export { .. }))
            .collect()
    }

    /// Flatten reachable modules once, in dependency order, preserving entry offsets.
    pub fn link(&self, entry: &Path, program: &mut Program) -> Vec<Diagnostic> {
        let Some(dir) = entry.parent() else {
            return Vec::new();
        };
        let Some(package) = self.packages.get(dir) else {
            return self.invalid.get(dir).cloned().into_iter().collect();
        };
        let mut linker = Linker::default();
        linker.permissions.register(dir, &package.settings);
        let is_test_root = entry
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|s| s.ends_with("_test.prpl"));
        if !is_test_root {
            linker.visiting.insert(dir.to_owned());
        }
        let imports = linker.imports(self, dir, &program.items);
        let entry_symbols = ModuleSymbols::collect(String::new(), &program.items);
        let rewrite = Rewriter::new(&entry_symbols, &imports);
        for item in &mut program.items {
            rewrite.checked_item(item, &entry.display().to_string(), &mut linker.diags);
        }
        linker.items.append(&mut program.items);
        program.items = linker.items;
        linker.diags.extend(linker.permissions.finish());
        linker.diags
    }
}

impl Package {
    fn load(
        dir: &Path,
        settings: RuntimeSettings,
        members: Option<&BTreeSet<PathBuf>>,
        files: Option<&BTreeMap<PathBuf, String>>,
    ) -> Option<Self> {
        let paths = settings
            .dependencies
            .iter()
            .filter_map(|(alias, spec)| {
                let path = spec.detailed().path?;
                let target = dependency(dir, &path, members)?;
                Some((alias.clone(), target))
            })
            .collect();
        let entry = dir.join("main.prpl");
        let files = match files {
            Some(files) => files
                .iter()
                .filter(|(p, _)| crate::project::sibling(&entry, p))
                .map(|(p, text)| (p.clone(), text.clone()))
                .collect(),
            None => crate::project::disk_sources(&entry).ok()?,
        };
        Some(Self {
            files,
            paths,
            settings,
        })
    }

    fn items(
        &self,
        diagnostics: &mut Vec<Diagnostic>,
        policies: &mut Policies,
        origins: &mut Vec<String>,
    ) -> Vec<Item> {
        let mut items = Vec::new();
        for (path, text) in &self.files {
            let mut parsed = prpl_syntax::parse(text, &path.display().to_string());
            diagnostics.extend(parsed.diags);
            let file = path.display().to_string();
            origins.extend(std::iter::repeat_n(
                file.clone(),
                parsed.program.items.len(),
            ));
            if let Some(owner) = path.parent() {
                policies.collect(owner, &parsed.program, &file);
            }
            prpl_syntax::link::scope_imports(&mut parsed.program.items);
            prpl_syntax::link::scope_file_locals(&file, &mut parsed.program.items);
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
    permissions: Policies,
    items: Vec<Item>,
    diags: Vec<Diagnostic>,
}

impl Linker {
    fn imports(&mut self, workspace: &Workspace, dir: &Path, items: &[Item]) -> AliasMap {
        let mut aliases = AliasMap::new();
        let package = &workspace.packages[dir];
        for item in items {
            let Item::Use {
                path, line, alias, ..
            } = item
            else {
                continue;
            };
            let Some(target) = package.paths.get(path) else {
                if package
                    .settings
                    .dependencies
                    .get(path)
                    .is_some_and(|spec| spec.detailed().path.is_some())
                {
                    self.diags
                        .push(prpl_diag::symbols::unreadable_package(path, *line));
                }
                continue;
            };
            self.permissions.connect(dir, path, target);
            if let Some(error) = workspace.invalid.get(target) {
                self.diags.push(error.clone());
            } else if self.visiting.contains(target) {
                self.diags
                    .push(prpl_diag::imports::circular_import(path, *line));
            } else if let Some(symbols) = self.load(workspace, target) {
                let local = prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned();
                aliases.insert(local, symbols);
            } else {
                self.diags
                    .push(prpl_diag::symbols::unreadable_package(path, *line));
            }
        }
        aliases
    }

    fn load(&mut self, workspace: &Workspace, dir: &Path) -> Option<ModuleSymbols> {
        if let Some(existing) = self.linked.get(dir) {
            return Some(existing.clone());
        }
        if self.visiting.len() >= prpl_syntax::parser::MAX_PARSE_DEPTH {
            return None;
        }
        let package = workspace.packages.get(dir)?;
        self.permissions.register(dir, &package.settings);
        let mut origins = Vec::new();
        let raw = package.items(&mut self.diags, &mut self.permissions, &mut origins);
        self.visiting.insert(dir.to_owned());
        let prefix = format!("__m{}__", self.next_id);
        self.next_id += 1;
        let local = ModuleSymbols::collect(prefix, &raw);
        let imports = self.imports(workspace, dir, &raw);
        let rewrite = Rewriter::new(&local, &imports);
        for (item, file) in raw.into_iter().zip(origins) {
            if let Item::Stmt(statement) = &item
                && !matches!(
                    statement,
                    prpl_syntax::ast::Stmt::Let {
                        pat: prpl_syntax::ast::Pattern::Ident(_),
                        ..
                    }
                )
            {
                self.diags.push(prpl_diag::imports::non_entry_statement(
                    &file,
                    crate::graph_check::stmt_line(statement),
                ));
            }
            let mut item = match item {
                Item::Use { ref path, .. } if path.starts_with("std/") => {
                    self.items.push(item);
                    continue;
                }
                Item::Use { .. } | Item::TestDecl(_) | Item::ProveDecl(_) => continue,
                Item::Export { item, .. } => *item,
                other => other,
            };
            rewrite.checked_item(&mut item, &file, &mut self.diags);
            self.items.push(item);
        }
        self.visiting.remove(dir);
        self.linked.insert(dir.to_owned(), local.clone());
        Some(local)
    }
}
