//! Multi-file folder package & `use` dependency AST bundler (`Task 6.9`):
//! flattens sibling `.prpl` files and transitive `[dependencies]` (`path`, `workspace`,
//! `git`, `[registries]`, and `$PRPL_REGISTRY` MVS) into a single self-contained [`Program`]
//! ready for PIR/C11 compilation.

use crate::fetch::{FetchOptions, fetch_dependency_with_options};
use crate::manifest::{AuthEnvConfig, DetailedDep, load_manifest};
mod rewrite;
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
    registries: BTreeMap<String, String>,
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

struct BundleCtx<'a> {
    visit: &'a mut SourceVisitor<'a>,
    mvs: BTreeMap<(String, u64), Version>,
    modules: BTreeMap<PathBuf, ModuleSymbols>,
    hydrated_deps: BTreeMap<(PathBuf, String), Option<PathBuf>>,
    emitted_items: Vec<Item>,
    next_id: usize,
    registry_dir: Option<PathBuf>,
    cache_dir: PathBuf,
    offline: bool,
    root_registries: BTreeMap<String, String>,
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
    let root_fetch_cfg = load_pkg_fetch_config(entry_dir);
    let mut ctx = BundleCtx {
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
    };
    let has_manifest = entry_dir.join("pkg.toml").is_file();
    if has_manifest {
        collect_mvs_versions(entry_dir, &mut ctx.mvs);
    }
    let pkg_name = read_pkg_name(entry_dir);
    let deps = parse_pkg_deps(entry_dir);

    let siblings = sibling_items(entry_dir, entry_file, ctx.visit);
    let mut alias_map = AliasMap::new();
    for item in entry_program.items.iter().chain(&siblings) {
        if let Item::Use { path, .. } = item
            && !path.starts_with("std/")
        {
            let alias = path.rsplit('/').next().unwrap_or(path).to_owned();
            if let Some(dir) =
                ctx.resolve_import_dir(path, entry_dir, pkg_name.as_deref(), &deps, &root_fetch_cfg)
            {
                alias_map.insert(alias, ctx.load_module_dir(&dir));
            }
        }
    }

    let mut out_items = ctx.emitted_items;
    let entry = ModuleSymbols::default();
    let rewrite = Rewriter::new(&entry, &alias_map);

    for mut item in siblings {
        if !matches!(&item, Item::Use { path, .. } if !path.starts_with("std/")) {
            rewrite.item(&mut item);
            out_items.push(item);
        }
    }

    for mut it in entry_program.items.clone() {
        rewrite.item(&mut it);
        out_items.push(it);
    }

    Program { items: out_items }
}

/// Files linked beside the entry, excluding application entry points and dependencies.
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
) -> Vec<Item> {
    let mut items = Vec::new();
    for sibling in sibling_paths(entry_dir, entry_file) {
        if let Ok(src) = fs::read_to_string(&sibling) {
            let parsed = parse(&src, &sibling.display().to_string());
            visit(BundleSource {
                path: &sibling,
                text: &src,
                program: &parsed.program,
                diagnostics: &parsed.diags,
            });
            if parsed.diags.is_empty() {
                items.extend(parsed.program.items);
            }
        }
    }
    items
}

impl BundleCtx<'_> {
    fn load_module_dir(&mut self, dir: &Path) -> ModuleSymbols {
        let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if let Some(symbols) = self.modules.get(&canon) {
            return symbols.clone();
        }
        let prefix = format!("__m{}__", self.next_id);
        self.next_id += 1;
        let pkg_name = read_pkg_name(dir);
        let deps = parse_pkg_deps(dir);
        let fetch_cfg = load_pkg_fetch_config(dir);
        let mut raw_items = Vec::new();
        let mut uses = Vec::new();
        for f in collect_pkg_prpl_files(dir) {
            if let Ok(src) = fs::read_to_string(&f) {
                let parsed = parse(&src, &f.display().to_string());
                (self.visit)(BundleSource {
                    path: &f,
                    text: &src,
                    program: &parsed.program,
                    diagnostics: &parsed.diags,
                });
                if parsed.diags.is_empty() {
                    for item in parsed.program.items {
                        if let Item::Use { path, .. } = &item {
                            if path.starts_with("std/") {
                                self.emitted_items.push(item);
                            } else {
                                uses.push(path.clone());
                            }
                            continue;
                        }
                        raw_items.push(item);
                    }
                }
            }
        }

        let symbols = ModuleSymbols::collect(prefix, &raw_items);
        self.modules.insert(canon, symbols.clone());
        let mut child_aliases = BTreeMap::new();
        for u in uses {
            let alias = u.rsplit('/').next().unwrap_or(&u).to_owned();
            if let Some(tdir) =
                self.resolve_import_dir(&u, dir, pkg_name.as_deref(), &deps, &fetch_cfg)
            {
                let loaded = self.load_module_dir(&tdir);
                child_aliases.insert(alias, loaded);
            }
        }

        let rewrite = Rewriter::new(&symbols, &child_aliases);
        for item in raw_items {
            let mut inner = match item {
                Item::Export { item, .. } => *item,
                other => other,
            };
            if matches!(inner, Item::TestDecl(_) | Item::ProveDecl(_)) {
                continue;
            }
            rewrite.item(&mut inner);
            self.emitted_items.push(inner);
        }
        symbols
    }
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
        let local = cur_dir.join(use_path);
        local.is_dir().then_some(local)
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

    fn effective_registries(&self, fetch_cfg: &PkgFetchConfig) -> BTreeMap<String, String> {
        let mut regs = self.root_registries.clone();
        regs.extend(fetch_cfg.registries.clone());
        regs
    }

    fn hydrate_remote_dep(
        &self,
        dep: &DepTarget,
        cur_dir: &Path,
        registries: &BTreeMap<String, String>,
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

fn should_fetch_dep(dep: &DepTarget, registries: &BTreeMap<String, String>) -> bool {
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
            && let Some(members) = ws.get("members").and_then(toml::Value::as_array)
        {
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
