//! Multi-file folder package & `use` dependency AST bundler (`Task 6.9`):
//! flattens sibling `.prpl` files and transitive `[dependencies]` (`path`, `workspace`,
//! `git`, `[registries]`, and `$PRPL_REGISTRY` MVS) into a single self-contained [`Program`]
//! ready for PIR/C11 compilation.

use crate::fetch::{FetchOptions, fetch_dependency_with_options};
use crate::manifest::{AuthEnvConfig, DetailedDep, load_manifest};
use prpl_syntax::link as rewrite;
pub mod workspace;
use prpl_syntax::ast::{Item, Program};
use prpl_syntax::parse;
use rewrite::{AliasMap, ModuleSymbols, Rewriter};
use semver::Version;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct DepTarget {
    pkg_name: String,
    path: Option<PathBuf>,
    workspace: bool,
    version_req: Option<String>,
    detailed: DetailedDep,
}

#[derive(Debug, Clone, Default)]
struct PkgFetchConfig {
    registries: BTreeMap<String, crate::manifest::RegistrySpec>,
    mirrors: BTreeMap<String, String>,
    auth: BTreeMap<String, AuthEnvConfig>,
}

/// A parsed source file and its physical text before package names are flattened.
#[derive(Clone, Copy)]
pub struct BundleSource<'a> {
    /// File contributing declarations to the linked program.
    pub path: &'a Path,
    /// Original source text for file budgets.
    pub text: &'a str,
    /// Parsed declarations before package name rewriting.
    pub program: &'a Program,
    /// Parse errors from this exact source.
    pub diagnostics: &'a [prpl_diag::Diagnostic],
}

type SourceVisitor<'a> = dyn FnMut(BundleSource<'_>) + 'a;

/// Compiler input with original declaration locations and resolution errors.
pub struct LinkedPackage {
    /// Resolved imports before the module boundaries are erased.
    pub imports: Vec<crate::permissions::Import>,
    /// Program with canonical linker names.
    pub program: Program,
    /// Function ownership for runtime memory contracts.
    pub owners: BTreeMap<String, String>,
    /// Source file per rewritten declaration.
    pub origins: prpl_syntax::origins::Origins,
    /// Resolution errors at the actual import sites.
    pub diagnostics: Vec<prpl_diag::Diagnostic>,
}

struct BundleCtx<'a> {
    imports: Vec<crate::permissions::Import>,
    owners: BTreeMap<String, String>,
    origins: prpl_syntax::origins::Origins,
    diagnostics: Vec<prpl_diag::Diagnostic>,
    visit: &'a mut SourceVisitor<'a>,
    mvs: BTreeMap<(String, u64), Version>,
    modules: BTreeMap<PathBuf, ModuleSymbols>,
    hydrated_deps: BTreeMap<(PathBuf, String), Option<PathBuf>>,
    emitted_items: Vec<Item>,
    next_id: usize,
    registry_dir: Option<PathBuf>,
    cache_dir: PathBuf,
    offline: bool,
    root_registries: BTreeMap<String, crate::manifest::RegistrySpec>,
    root_mirrors: BTreeMap<String, String>,
    root_auth: BTreeMap<String, AuthEnvConfig>,
}

/// Bundle sibling `.prpl` files and transitive `use` dependencies into one self-contained [`Program`].
pub fn bundle_package_program(
    entry_program: &Program,
    entry_dir: &Path,
    entry_file: Option<&Path>,
) -> Program {
    bundle_package_program_with_registry(entry_program, entry_dir, entry_file, None)
}

/// Bundle sibling `.prpl` files and transitive `use` dependencies with an optional explicit registry root.
pub fn bundle_package_program_with_registry(
    entry_program: &Program,
    entry_dir: &Path,
    entry_file: Option<&Path>,
    registry_dir: Option<&Path>,
) -> Program {
    bundle_with_sources(
        entry_program,
        entry_dir,
        entry_file,
        registry_dir,
        &mut |_| {},
    )
}

/// Visit each imported or sibling file once as it enters the linked program.
/// The caller already owns the entry source and checks it separately.
pub fn bundle_with_sources(
    entry_program: &Program,
    entry_dir: &Path,
    entry_file: Option<&Path>,
    registry_dir: Option<&Path>,
    visit: &mut dyn FnMut(BundleSource<'_>),
) -> Program {
    bundle_with_cache(
        entry_program,
        entry_dir,
        entry_file,
        registry_dir,
        None,
        visit,
    )
}

/// Bundle from a verified dependency cache without refreshing its contents.
pub fn bundle_with_cache(
    entry_program: &Program,
    entry_dir: &Path,
    entry_file: Option<&Path>,
    registry_dir: Option<&Path>,
    offline_cache: Option<&Path>,
    visit: &mut dyn FnMut(BundleSource<'_>),
) -> Program {
    bundle_with_owners(
        entry_program,
        entry_dir,
        entry_file,
        registry_dir,
        offline_cache,
        visit,
    )
    .0
}

/// Retain function ownership when local aliases become linker symbols.
pub fn bundle_with_owners(
    entry_program: &Program,
    entry_dir: &Path,
    entry_file: Option<&Path>,
    registry_dir: Option<&Path>,
    offline_cache: Option<&Path>,
    visit: &mut dyn FnMut(BundleSource<'_>),
) -> (Program, BTreeMap<String, String>) {
    let linked = link_package(
        entry_program,
        entry_dir,
        entry_file,
        registry_dir,
        offline_cache,
        visit,
    );
    (linked.program, linked.owners)
}

/// Link one program and retain resolution and source information for checking.
pub fn link_package(
    entry_program: &Program,
    entry_dir: &Path,
    entry_file: Option<&Path>,
    registry_dir: Option<&Path>,
    offline_cache: Option<&Path>,
    visit: &mut dyn FnMut(BundleSource<'_>),
) -> LinkedPackage {
    let source = entry_file.unwrap_or(entry_dir);
    let lock_diags = crate::graph_check::check_lockfile_with_cache(
        entry_dir,
        &source.display().to_string(),
        offline_cache,
    );
    if !lock_diags.is_empty() {
        return LinkedPackage {
            imports: Vec::new(),
            program: Program { items: Vec::new() },
            owners: BTreeMap::new(),
            origins: prpl_syntax::origins::Origins::default(),
            diagnostics: lock_diags,
        };
    }
    let root_fetch_cfg = load_pkg_fetch_config(entry_dir);
    let mut ctx = BundleCtx::new(
        entry_dir,
        registry_dir,
        offline_cache,
        &root_fetch_cfg,
        visit,
    );
    if entry_dir.join("pkg.toml").is_file() {
        collect_mvs_versions(entry_dir, &mut ctx.mvs);
    }
    let pkg_name = read_pkg_name(entry_dir);
    let deps = parse_pkg_deps(entry_dir);
    let siblings = sibling_items(entry_dir, entry_file, ctx.visit);
    let mut alias_map = AliasMap::new();
    let inputs = entry_program
        .items
        .iter()
        .map(|item| (source, item))
        .chain(siblings.iter().map(|(f, item)| (f.as_path(), item)));
    for (file, item) in inputs {
        if let Some(request) = Import::new(item, file) {
            let target = ctx.resolve_import_dir(
                &request.path,
                entry_dir,
                pkg_name.as_deref(),
                &deps,
                &root_fetch_cfg,
            );
            ctx.link_import(request, target, &mut alias_map);
        }
    }
    ctx.finish_linked(entry_program, siblings, source, &alias_map)
}

impl<'a> BundleCtx<'a> {
    fn new(
        entry_dir: &Path,
        registry_dir: Option<&Path>,
        offline_cache: Option<&Path>,
        root_fetch_cfg: &PkgFetchConfig,
        visit: &'a mut SourceVisitor<'a>,
    ) -> Self {
        Self {
            imports: Vec::new(),
            owners: BTreeMap::new(),
            origins: prpl_syntax::origins::Origins::default(),
            diagnostics: Vec::new(),
            visit,
            mvs: BTreeMap::new(),
            modules: BTreeMap::new(),
            hydrated_deps: BTreeMap::new(),
            emitted_items: Vec::new(),
            next_id: 0,
            registry_dir: registry_dir.map(Path::to_path_buf),
            cache_dir: offline_cache.map_or_else(|| resolve_cache_dir(entry_dir), Path::to_owned),
            offline: offline_mode(
                offline_cache,
                std::env::var(prpl_constants::env::OFFLINE).ok().as_deref(),
            ),
            root_registries: root_fetch_cfg.registries.clone(),
            root_mirrors: root_fetch_cfg.mirrors.clone(),
            root_auth: root_fetch_cfg.auth.clone(),
        }
    }

    fn finish_linked(
        mut self,
        entry_program: &Program,
        siblings: Vec<(PathBuf, Item)>,
        source: &Path,
        alias_map: &AliasMap,
    ) -> LinkedPackage {
        let mut out_items = self.emitted_items;
        let mut entry = ModuleSymbols::collect(String::new(), &entry_program.items);
        for (_, item) in &siblings {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            entry.record_declaration(inner, false);
        }
        let rewrite = Rewriter::new(&entry, alias_map);
        for (file, mut item) in siblings {
            if !matches!(&item, Item::Use { path, .. } if !path.starts_with("std/")) {
                rewrite.checked_item(
                    &mut item,
                    &file.display().to_string(),
                    &mut self.diagnostics,
                );
                self.origins.record(&item, &file.display().to_string());
                out_items.push(item);
            }
        }
        for mut it in entry_program.items.clone() {
            rewrite.checked_item(
                &mut it,
                &source.display().to_string(),
                &mut self.diagnostics,
            );
            self.origins.record(&it, &source.display().to_string());
            out_items.push(it);
        }
        LinkedPackage {
            imports: self.imports,
            program: Program { items: out_items },
            owners: self.owners,
            origins: self.origins,
            diagnostics: self.diagnostics,
        }
    }
}

/// A sibling exporting its own main function is a separate application.
pub fn exports_main(program: &Program) -> bool {
    program.items.iter().any(|item| matches!(
        item, Item::Export { item, .. } if matches!(item.as_ref(), Item::FnDecl(f) if f.name == "main")
    ))
}

/// Candidate siblings, excluding the conventional main file and dependencies.
pub fn sibling_paths(entry_dir: &Path, entry_file: Option<&Path>) -> Vec<PathBuf> {
    if !entry_dir.join("pkg.toml").is_file() {
        return Vec::new();
    }
    let entry_name = entry_file.and_then(Path::file_name);
    collect_pkg_prpl_files(entry_dir)
        .into_iter()
        .filter(|path| {
            path.file_name() != entry_name && path.file_name() != Some("main.prpl".as_ref())
        })
        .collect()
}

fn sibling_items(
    entry_dir: &Path,
    entry_file: Option<&Path>,
    visit: &mut SourceVisitor<'_>,
) -> Vec<(PathBuf, Item)> {
    let mut items = Vec::new();
    for sibling in sibling_paths(entry_dir, entry_file) {
        if let Ok(src) = fs::read_to_string(&sibling) {
            let mut parsed = parse(&src, &sibling.display().to_string());
            if parsed.diags.is_empty() && exports_main(&parsed.program) {
                continue;
            }
            visit(BundleSource {
                path: &sibling,
                text: &src,
                program: &parsed.program,
                diagnostics: &parsed.diags,
            });
            if parsed.diags.is_empty() {
                rewrite::scope_imports(&mut parsed.program.items);
                rewrite::scope_file_locals(
                    &sibling.display().to_string(),
                    &mut parsed.program.items,
                );
                items.extend(
                    parsed
                        .program
                        .items
                        .into_iter()
                        .map(|item| (sibling.clone(), item)),
                );
            }
        }
    }
    items
}

struct Import {
    name: String,
    path: String,
    source: String,
    line: usize,
    span: prpl_diag::Span,
}

impl Import {
    fn new(item: &Item, file: &Path) -> Option<Self> {
        let Item::Use {
            path,
            alias,
            line,
            path_span,
        } = item
        else {
            return None;
        };
        if path.starts_with("std/") {
            return None;
        }
        Some(Self {
            name: prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned(),
            path: path.clone(),
            source: file.display().to_string(),
            line: *line,
            span: *path_span,
        })
    }
}

impl BundleCtx<'_> {
    fn link_import(&mut self, request: Import, target: Option<PathBuf>, aliases: &mut AliasMap) {
        if let Some(dir) = target.filter(|dir| !collect_pkg_prpl_files(dir).is_empty()) {
            self.imports.push(crate::permissions::Import {
                source: PathBuf::from(request.source),
                path: request.path,
                target: dir.clone(),
            });
            let loaded = self.load_module_dir(&dir);
            aliases.insert(request.name, loaded);
        } else {
            self.diagnostics.push(prpl_diag::imports::unresolved(
                &request.source,
                request.line,
                request.span,
                &request.path,
            ));
        }
    }

    fn load_module_dir(&mut self, dir: &Path) -> ModuleSymbols {
        let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if let Some(symbols) = self.modules.get(&canon) {
            return symbols.clone();
        }
        let prefix = format!("__m{}__", self.next_id);
        self.next_id += 1;
        let root = manifest_root(&canon);
        let pkg_name = read_pkg_name(root);
        // Subfolders share dependency resolution with their package. The memory
        // profile still identifies the imported module selected by cluster.toml.
        let owner = pkg_name
            .as_deref()
            .filter(|_| root == canon)
            .or_else(|| canon.file_name()?.to_str());
        let deps = parse_pkg_deps(root);
        let fetch_cfg = load_pkg_fetch_config(root);
        let mut raw_items = Vec::new();
        let mut files = Vec::new();
        let mut uses = Vec::new();
        for f in collect_pkg_prpl_files(dir) {
            if let Ok(src) = fs::read_to_string(&f) {
                let mut parsed = parse(&src, &f.display().to_string());
                (self.visit)(BundleSource {
                    path: &f,
                    text: &src,
                    program: &parsed.program,
                    diagnostics: &parsed.diags,
                });
                if parsed.diags.is_empty() {
                    rewrite::scope_imports(&mut parsed.program.items);
                    rewrite::scope_file_locals(&f.display().to_string(), &mut parsed.program.items);
                    for item in parsed.program.items {
                        if let Some(request) = Import::new(&item, &f) {
                            uses.push(request);
                            continue;
                        }
                        if matches!(item, Item::Use { .. }) {
                            self.origins.record(&item, &f.display().to_string());
                            self.emitted_items.push(item);
                            continue;
                        }
                        files.push(f.display().to_string());
                        raw_items.push(item);
                    }
                }
            }
        }

        let symbols = ModuleSymbols::collect(prefix, &raw_items);
        self.modules.insert(canon.clone(), symbols.clone());
        let mut child_aliases = BTreeMap::new();
        for request in uses {
            let target = self.resolve_import_dir(
                &request.path,
                root,
                pkg_name.as_deref(),
                &deps,
                &fetch_cfg,
            );
            self.link_import(request, target, &mut child_aliases);
        }

        let rewrite = Rewriter::new(&symbols, &child_aliases);
        for (item, file) in raw_items.into_iter().zip(files) {
            let mut inner = module_item(item);
            if matches!(inner, Item::TestDecl(_) | Item::ProveDecl(_)) {
                continue;
            }
            rewrite.checked_item(&mut inner, &file, &mut self.diagnostics);
            if let Item::FnDecl(function) = &inner
                && let Some(owner) = owner
            {
                self.owners.insert(function.name.clone(), owner.to_owned());
            }
            self.origins.record(&inner, &file);
            self.emitted_items.push(inner);
        }
        symbols
    }
}

/// Nested source folders use the nearest package's name and dependencies.
fn manifest_root(dir: &Path) -> &Path {
    dir.ancestors()
        .find(|p| p.join(prpl_constants::MANIFEST_FILE).is_file())
        .unwrap_or(dir)
}

fn module_item(item: Item) -> Item {
    let Item::Export {
        mut decorators,
        mut item,
        ..
    } = item
    else {
        return item;
    };
    if let Item::FnDecl(function) = item.as_mut() {
        decorators.append(&mut function.decorators);
        function.decorators = decorators;
    }
    *item
}

fn collect_pkg_prpl_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("prpl")
                && !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|s| s.ends_with("_test.prpl"))
        })
        .collect();
    files.sort();
    files
}

fn read_pkg_name(dir: &Path) -> Option<String> {
    let raw = fs::read_to_string(dir.join("pkg.toml")).ok()?;
    let val: toml::Value = toml::from_str(&raw).ok()?;
    val.get("package")?
        .get("name")?
        .as_str()
        .map(ToOwned::to_owned)
}

fn str_field(table: &toml::map::Map<String, toml::Value>, key: &str) -> Option<String> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .map(ToOwned::to_owned)
}

fn load_pkg_fetch_config(dir: &Path) -> PkgFetchConfig {
    let Ok(manifest) = load_manifest(dir) else {
        return PkgFetchConfig::default();
    };
    PkgFetchConfig {
        registries: manifest.registries,
        mirrors: manifest.mirrors,
        auth: manifest.auth,
    }
}

fn resolve_cache_dir(base_dir: &Path) -> PathBuf {
    std::env::var(prpl_constants::CACHE_DIR_ENV)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map_or_else(|| base_dir.join(".prpl-cache"), PathBuf::from)
}

fn offline_mode(cache: Option<&Path>, flag: Option<&str>) -> bool {
    cache.is_some()
        || flag
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

fn parse_pkg_deps(dir: &Path) -> BTreeMap<String, DepTarget> {
    let mut out = BTreeMap::new();
    let Ok(raw) = fs::read_to_string(dir.join("pkg.toml")) else {
        return out;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&raw) else {
        return out;
    };
    let Some(table) = val.get("dependencies").and_then(toml::Value::as_table) else {
        return out;
    };
    for (alias, spec) in table {
        let mut target = DepTarget {
            pkg_name: alias.clone(),
            path: None,
            workspace: false,
            version_req: None,
            detailed: DetailedDep::default(),
        };
        if let Some(s) = spec.as_str() {
            target.version_req = Some(s.to_owned());
            target.detailed.version = Some(s.to_owned());
        } else if let Some(t) = spec.as_table() {
            if let Some(p) = t.get("package").and_then(toml::Value::as_str) {
                p.clone_into(&mut target.pkg_name);
            }
            if let Some(p) = t.get("path").and_then(toml::Value::as_str) {
                target.path = Some(dir.join(p));
                target.detailed.path = Some(p.to_owned());
            }
            if let Some(w) = t.get("workspace").and_then(toml::Value::as_bool) {
                target.workspace = w;
            }
            if let Some(v) = t.get("version").and_then(toml::Value::as_str) {
                target.version_req = Some(v.to_owned());
                target.detailed.version = Some(v.to_owned());
            }
            target.detailed.registry = str_field(t, "registry");
            target.detailed.git = str_field(t, "git");
            target.detailed.branch = str_field(t, "branch");
            target.detailed.tag = str_field(t, "tag");
            target.detailed.rev = str_field(t, "rev");
            target.detailed.release = str_field(t, "release");
            target.detailed.subdir = str_field(t, "subdir");
        }
        out.insert(alias.clone(), target);
    }
    out
}

fn collect_mvs_versions(dir: &Path, mvs: &mut BTreeMap<(String, u64), Version>) {
    let deps = parse_pkg_deps(dir);
    for dep in deps.values() {
        if let Some(p) = &dep.path {
            collect_mvs_versions(p, mvs);
        }
        if let Some(vreq) = &dep.version_req
            && let Some(ver) = parse_loose_semver(vreq)
        {
            let key = (dep.pkg_name.clone(), ver.major);
            mvs.entry(key)
                .and_modify(|cur| {
                    if ver > *cur {
                        *cur = ver.clone();
                    }
                })
                .or_insert(ver);
        }
    }
}

fn parse_loose_semver(s: &str) -> Option<Version> {
    let clean = s.trim().trim_start_matches('^').trim_start_matches(">=");
    if let Ok(v) = Version::parse(clean) {
        return Some(v);
    }
    let parts: Vec<&str> = clean.split('.').collect();
    match parts.len() {
        1 => Version::parse(&format!("{clean}.0.0")).ok(),
        2 => Version::parse(&format!("{clean}.0")).ok(),
        _ => None,
    }
}

impl BundleCtx<'_> {
    fn resolve_import_dir(
        &mut self,
        use_path: &str,
        cur_dir: &Path,
        cur_pkg_name: Option<&str>,
        deps: &BTreeMap<String, DepTarget>,
        fetch_cfg: &PkgFetchConfig,
    ) -> Option<PathBuf> {
        if let Some((first, rest)) = use_path.split_once('/') {
            if cur_pkg_name == Some(first) {
                let sub = cur_dir.join(rest);
                if sub.is_dir() {
                    return Some(sub);
                }
            }
            if let Some(dep) = deps.get(first)
                && let Some(base) = self.resolve_dep_dir(first, dep, cur_dir, fetch_cfg)
            {
                let sub = base.join(rest);
                if sub.is_dir() {
                    return Some(sub);
                }
            }
        }
        if let Some(dep) = deps.get(use_path) {
            return self.resolve_dep_dir(use_path, dep, cur_dir, fetch_cfg);
        }
        if cur_pkg_name == Some(use_path) {
            return Some(cur_dir.to_owned());
        }
        let local = cur_dir.join(use_path);
        (local.is_dir() && !local.join(prpl_constants::MANIFEST_FILE).exists()).then_some(local)
    }

    fn resolve_dep_dir(
        &mut self,
        alias: &str,
        dep: &DepTarget,
        cur_dir: &Path,
        fetch_cfg: &PkgFetchConfig,
    ) -> Option<PathBuf> {
        if let Some(p) = &dep.path {
            return Some(p.clone());
        }
        if dep.workspace {
            return find_workspace_member(cur_dir, &dep.pkg_name);
        }
        let registries = self.effective_registries(fetch_cfg);
        if should_fetch_dep(dep, &registries) {
            let cache_key = (cur_dir.to_path_buf(), alias.to_owned());
            if let Some(cached) = self.hydrated_deps.get(&cache_key) {
                if cached.is_some() {
                    return cached.clone();
                }
            } else {
                let hydrated = self.hydrate_remote_dep(dep, cur_dir, &registries, fetch_cfg);
                self.hydrated_deps.insert(cache_key, hydrated.clone());
                if hydrated.is_some() {
                    return hydrated;
                }
            }
        }
        self.resolve_legacy_registry_dir(dep)
    }

    fn effective_registries(
        &self,
        fetch_cfg: &PkgFetchConfig,
    ) -> BTreeMap<String, crate::manifest::RegistrySpec> {
        let mut regs = self.root_registries.clone();
        regs.extend(fetch_cfg.registries.clone());
        regs
    }

    fn hydrate_remote_dep(
        &self,
        dep: &DepTarget,
        cur_dir: &Path,
        registries: &BTreeMap<String, crate::manifest::RegistrySpec>,
        fetch_cfg: &PkgFetchConfig,
    ) -> Option<PathBuf> {
        let mut spec = dep.detailed.clone();
        if spec.git.is_none()
            && let Some(vreq) = &spec.version
            && !vreq.contains('/')
            && !vreq.contains('\\')
            && !vreq.contains("..")
            && let Some(min_ver) = parse_loose_semver(vreq)
        {
            let chosen = self
                .mvs
                .get(&(dep.pkg_name.clone(), min_ver.major))
                .cloned()
                .unwrap_or(min_ver);
            spec.version = Some(chosen.to_string());
        }
        let mut mirrors = self.root_mirrors.clone();
        mirrors.extend(fetch_cfg.mirrors.clone());
        let mut auth = self.root_auth.clone();
        auth.extend(fetch_cfg.auth.clone());
        let opts = FetchOptions {
            offline: self.offline,
            mirrors,
            auth,
        };
        fetch_dependency_with_options(
            &dep.pkg_name,
            &spec,
            cur_dir,
            registries,
            &self.cache_dir,
            &opts,
        )
        .ok()
        .map(|fetched| fetched.root_dir)
    }

    fn resolve_legacy_registry_dir(&self, dep: &DepTarget) -> Option<PathBuf> {
        let reg_root = self.registry_dir.clone().or_else(|| {
            std::env::var(prpl_constants::env::REGISTRY)
                .ok()
                .map(PathBuf::from)
        });
        if let Some(vreq) = &dep.version_req
            && let Some(min_ver) = parse_loose_semver(vreq)
            && let Some(reg_root) = reg_root
        {
            let chosen = self
                .mvs
                .get(&(dep.pkg_name.clone(), min_ver.major))
                .cloned()
                .unwrap_or(min_ver);
            let pkg_reg = reg_root.join(&dep.pkg_name);
            if let Ok(entries) = fs::read_dir(&pkg_reg) {
                let mut candidates: Vec<(Version, PathBuf)> = entries
                    .flatten()
                    .filter_map(|e| {
                        let v = Version::parse(&e.file_name().to_string_lossy()).ok()?;
                        (v.major == chosen.major && v >= chosen).then_some((v, e.path()))
                    })
                    .collect();
                candidates.sort_by(|a, b| a.0.cmp(&b.0));
                if let Some((_, dir)) = candidates.first() {
                    return Some(dir.clone());
                }
            }
        }
        None
    }
}

fn should_fetch_dep(
    dep: &DepTarget,
    registries: &BTreeMap<String, crate::manifest::RegistrySpec>,
) -> bool {
    if dep.detailed.git.is_some() {
        return true;
    }
    if dep.detailed.version.is_some() {
        let reg_name = dep.detailed.registry.as_deref().unwrap_or("default");
        return registries.contains_key(reg_name);
    }
    false
}

fn find_workspace_member(start_dir: &Path, target_name: &str) -> Option<PathBuf> {
    let mut cur = Some(start_dir.to_path_buf());
    while let Some(dir) = cur {
        if let Ok(raw) = fs::read_to_string(dir.join("pkg.toml"))
            && let Ok(val) = toml::from_str::<toml::Value>(&raw)
            && let Some(ws) = val.get("workspace")
        {
            if let Some(dep_path) = ws
                .get("dependencies")
                .and_then(toml::Value::as_table)
                .and_then(|deps| deps.get(target_name))
                .and_then(toml::Value::as_table)
                .and_then(|t| t.get("path"))
                .and_then(toml::Value::as_str)
            {
                return Some(dir.join(dep_path));
            }
            if let Some(members) = ws.get("members").and_then(toml::Value::as_array) {
                for m in members.iter().filter_map(toml::Value::as_str) {
                    let cdirs: Vec<PathBuf> = if let Some(prefix) = m.strip_suffix("/*") {
                        fs::read_dir(dir.join(prefix))
                            .ok()
                            .into_iter()
                            .flatten()
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| p.is_dir())
                            .collect()
                    } else {
                        vec![dir.join(m)]
                    };
                    for cdir in cdirs {
                        if read_pkg_name(&cdir).as_deref() == Some(target_name) {
                            return Some(cdir);
                        }
                    }
                }
            }
        }
        cur = dir.parent().map(Path::to_path_buf);
    }
    None
}

/// Resolve local source imports for tools that must never fetch remote code.
pub fn local_import(dir: &Path, path: &str) -> Option<PathBuf> {
    let (alias, rest) = path.split_once('/').unwrap_or((path, ""));
    let deps = parse_pkg_deps(dir);
    let base = if !rest.is_empty() && read_pkg_name(dir).as_deref() == Some(alias) {
        dir.to_owned()
    } else if let Some(dep) = deps.get(alias) {
        dep.path.clone().or_else(|| {
            dep.workspace
                .then(|| find_workspace_member(dir, &dep.pkg_name))
                .flatten()
        })?
    } else {
        dir.join(alias)
    };
    base.join(rest)
        .canonicalize()
        .ok()
        .filter(|path| path.is_dir())
}

/// Resolve literal environment reads with defaults without consulting the host.
/// Other reads still require an explicit grant before code generation.
pub fn use_environment_defaults(program: &mut Program) {
    rewrite::environment_defaults(&mut program.items);
}

#[test]
fn cache_and_environment_independently_forbid_network_access() {
    for flag in [None, Some("false"), Some("0"), Some("no")] {
        assert!(!offline_mode(None, flag));
        assert!(offline_mode(Some(Path::new("vendor")), flag));
    }
    for flag in ["1", " TRUE ", "YeS"] {
        assert!(offline_mode(None, Some(flag)));
    }
}
