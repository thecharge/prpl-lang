//! Folder-package & `use` dependency loader for `prpl-vm` (`Task 5.4`, `S-PKG-1..25`).
//!
//! Resolves:
//! 1. Sibling `.prpl` files in the same package directory (merging into the current namespace)
//! 2. Subpackage imports `use "<pkg>/<subpkg>"`
//! 3. `[dependencies]` in `pkg.toml`: `path = "..."`, `workspace = true`, and `$PRPL_REGISTRY` MVS

use crate::eval::Vm;
use crate::value::Bindings;
use crate::value::Value;
use prpl_syntax::ast::{FnDecl, Item, Program, TypeDecl};
use prpl_syntax::parse;
use semver::Version;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Loaded runtime module namespace for an imported package.
#[derive(Debug, Clone, Default)]
pub(crate) struct LoadedModule {
    /// Module functions (including overloads).
    pub(crate) functions: BTreeMap<String, Vec<std::sync::Arc<FnDecl>>>,
    /// Module record / alias type declarations.
    pub(crate) records: BTreeMap<String, TypeDecl>,
    /// Module enum declarations.
    pub(crate) enums: BTreeMap<String, Vec<String>>,
    /// Evaluated module-level `let` bindings (`export let answer = 42`).
    pub(crate) globals: Bindings<Value>,
    /// Nested imported sub-modules visible inside this module's functions.
    pub(crate) deps: BTreeMap<String, LoadedModule>,
}

#[derive(Debug, Clone)]
struct DepTarget {
    pkg_name: String,
    path: Option<PathBuf>,
    workspace: bool,
    version_req: Option<String>,
}

type ModuleImport = (String, String);

fn external_imports(program: &Program) -> impl Iterator<Item = ModuleImport> + '_ {
    program.items.iter().filter_map(|item| match item {
        Item::Use { path, alias, .. } if !path.starts_with("std/") => Some((
            path.clone(),
            prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned(),
        )),
        _ => None,
    })
}

impl Vm<'_> {
    /// Parse and register declarations + top-level statements from a sibling package source.
    fn load_sibling_source(&mut self, src: &str, label: &str, imports: &mut Vec<ModuleImport>) {
        let mut parsed = parse(src, label);
        if parsed.diags.is_empty() {
            if self.cfg.statement_coverage {
                prpl_syntax::coverage::instrument(
                    &mut parsed.program,
                    prpl_syntax::origins::Sources::single(label),
                );
            }
            prpl_syntax::link::scope_imports(&mut parsed.program.items);
            prpl_syntax::link::scope_file_locals(label, &mut parsed.program.items);
            let lowered = prpl_expand::decorators::lower_http_routes(&parsed.program);
            imports.extend(external_imports(lowered.as_ref()));
            self.register_decls(lowered.as_ref());
            for item in &lowered.items {
                let inner = match item {
                    Item::Export { item, .. } => item.as_ref(),
                    other => other,
                };
                if let Item::Stmt(s) = inner {
                    let _ = self.exec_stmt(s);
                }
            }
        }
    }

    /// Load sibling package `.prpl` files and virtual `use` modules from `virtual_files` (browser WASM IDE).
    fn load_virtual_package_context(&mut self, entry_program: &Program) {
        let pkg_name = self
            .cfg
            .virtual_files
            .get("pkg.toml")
            .and_then(|raw| toml::from_str::<toml::Value>(raw).ok())
            .and_then(|v| {
                v.get("package")
                    .and_then(|p| p.get("name"))
                    .and_then(toml::Value::as_str)
                    .map(ToOwned::to_owned)
            });

        let mut imports = Vec::new();
        if self.cfg.virtual_files.contains_key("pkg.toml") {
            let current_base = self.current_file.clone();
            let siblings: Vec<(String, String)> = self
                .cfg
                .virtual_files
                .iter()
                .filter(|(k, _)| {
                    std::path::Path::new(k).extension().and_then(|e| e.to_str()) == Some("prpl")
                        && !k.contains('/')
                        && !k.ends_with("_test.prpl")
                        && k.as_str() != "main.prpl"
                        && k.as_str() != current_base.as_str()
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            for (name, src) in siblings {
                self.load_sibling_source(&src, &name, &mut imports);
            }
        }

        // Resolve virtual `use` imports from `virtual_files` (e.g. `use "shop/tax"` or `use "tax"`).
        for (path, alias) in external_imports(entry_program).chain(imports) {
            let path = path.as_str();
            let stripped = pkg_name
                .as_deref()
                .and_then(|pn| path.strip_prefix(&format!("{pn}/")))
                .unwrap_or(path);
            let prefix = format!("{stripped}/");
            let single_file = format!("{stripped}.prpl");
            let mod_files: Vec<(String, String)> = self
                .cfg
                .virtual_files
                .iter()
                .filter(|(k, _)| {
                    (k.starts_with(&prefix) || k.as_str() == single_file)
                        && Path::new(k).extension().and_then(|e| e.to_str()) == Some("prpl")
                        && !k.ends_with("_test.prpl")
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if !mod_files.is_empty() {
                let mut loaded = LoadedModule::default();
                for (fname, fsrc) in mod_files {
                    let parsed = parse(&fsrc, &fname);
                    if parsed.diags.is_empty() {
                        collect_virtual_module_items(&parsed.program, &mut loaded);
                    }
                }
                self.modules.insert(alias, loaded);
            }
        }
    }

    /// Load sibling package `.prpl` files and recursively resolve all `use` imports.
    pub(crate) fn load_package_context(&mut self, entry_program: &Program, entry_dir: &Path) {
        if self.cfg.uses_virtual_files() {
            self.load_virtual_package_context(entry_program);
            return;
        }
        let mut imports = Vec::new();
        let mut reg_versions = BTreeMap::new();
        let mut deps = BTreeMap::new();
        let mut name = None;
        if entry_dir.join("pkg.toml").is_file() {
            collect_mvs_registry_versions(entry_dir, &mut reg_versions);
            self.load_disk_siblings(entry_dir, &mut imports);
            deps = parse_pkg_deps(entry_dir);
            name = read_pkg_name(entry_dir);
        }
        let mut loaded = BTreeMap::new();
        for (path, alias) in external_imports(entry_program).chain(imports) {
            if let Some(module) = self.resolve_and_load_import(
                &path,
                entry_dir,
                name.as_deref(),
                &deps,
                &reg_versions,
                &mut loaded,
            ) {
                self.modules.insert(alias, module);
            }
        }
    }

    fn load_disk_siblings(&mut self, entry_dir: &Path, imports: &mut Vec<ModuleImport>) {
        // 1. Merge sibling non-test `.prpl` files in `entry_dir` into the current namespace
        if let Ok(entries) = fs::read_dir(entry_dir) {
            let mut files: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().and_then(|e| e.to_str()) == Some("prpl")
                        && !p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|s| s.ends_with("_test.prpl") || s == "main.prpl")
                })
                .collect();
            files.sort();
            for sibling in files {
                let base_name = sibling
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_owned();
                let src_opt = self
                    .cfg
                    .mutated_files
                    .get(&base_name)
                    .cloned()
                    .or_else(|| fs::read_to_string(&sibling).ok());
                if let Some(src) = src_opt {
                    self.load_sibling_source(&src, &sibling.display().to_string(), imports);
                }
            }
        }
    }

    fn resolve_and_load_import(
        &mut self,
        use_path: &str,
        cur_dir: &Path,
        cur_pkg_name: Option<&str>,
        deps: &BTreeMap<String, DepTarget>,
        mvs: &BTreeMap<(String, u64), Version>,
        loaded: &mut BTreeMap<PathBuf, LoadedModule>,
    ) -> Option<LoadedModule> {
        let target_dir = resolve_import_dir(
            use_path,
            cur_dir,
            cur_pkg_name,
            deps,
            mvs,
            self.cfg.registry_dir.as_deref(),
        )?;
        let key = target_dir.canonicalize().ok()?;
        if let Some(module) = loaded.get(&key) {
            return Some(module.clone());
        }
        // The graph checker rejects cycles. Guard direct VM use against recursion too.
        loaded.insert(key.clone(), LoadedModule::default());
        let module = self.load_module_dir(&key, mvs, loaded);
        loaded.insert(key, module.clone());
        Some(module)
    }

    fn load_module_dir(
        &mut self,
        dir: &Path,
        mvs: &BTreeMap<(String, u64), Version>,
        loaded: &mut BTreeMap<PathBuf, LoadedModule>,
    ) -> LoadedModule {
        let mut mod_obj = LoadedModule::default();
        let pkg_name = read_pkg_name(dir);
        let deps = parse_pkg_deps(dir);

        let Ok(entries) = fs::read_dir(dir) else {
            return mod_obj;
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

        let mut stmts = Vec::new();
        let mut uses = Vec::new();
        for f in files {
            collect_loaded_file_items(&f, &mut mod_obj, &mut stmts, &mut uses);
        }

        for (u, alias) in uses {
            if let Some(child) =
                self.resolve_and_load_import(&u, dir, pkg_name.as_deref(), &deps, mvs, loaded)
            {
                mod_obj.deps.insert(alias, child);
            }
        }

        if !stmts.is_empty() {
            let saved_fns = std::mem::replace(&mut self.functions, mod_obj.functions.clone());
            let saved_recs = std::mem::replace(&mut self.records, mod_obj.records.clone());
            let saved_mods = std::mem::replace(&mut self.modules, mod_obj.deps.clone());
            let previous = std::mem::replace(&mut self.globals_index, self.scopes.len());
            self.scopes.push(Bindings::default());
            for s in &stmts {
                let _ = self.exec_stmt(s);
            }
            let scope_vals = self.scopes.pop().unwrap_or_default();
            self.globals_index = previous;
            mod_obj.globals = scope_vals;
            self.functions = saved_fns;
            self.records = saved_recs;
            self.modules = saved_mods;
        }
        mod_obj
    }
}

fn collect_loaded_file_items(
    f: &Path,
    mod_obj: &mut LoadedModule,
    stmts: &mut Vec<prpl_syntax::ast::Stmt>,
    uses: &mut Vec<ModuleImport>,
) {
    let Ok(src) = fs::read_to_string(f) else {
        return;
    };
    let label = f.display().to_string();
    let mut parsed = parse(&src, &label);
    if !parsed.diags.is_empty() {
        return;
    }
    prpl_syntax::link::scope_imports(&mut parsed.program.items);
    prpl_syntax::link::scope_file_locals(&label, &mut parsed.program.items);
    for item in parsed.program.items {
        if let Item::Use { path, alias, .. } = &item {
            if !path.starts_with("std/") {
                uses.push((
                    path.clone(),
                    prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned(),
                ));
            }
            continue;
        }
        let (export_decs, inner) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators, *item),
            other => (Vec::new(), other),
        };
        match inner {
            Item::FnDecl(mut fd) => {
                if !export_decs.is_empty() {
                    let mut combined = export_decs;
                    combined.extend(fd.decorators);
                    fd.decorators = combined;
                }
                mod_obj
                    .functions
                    .entry(fd.name.clone())
                    .or_default()
                    .push(fd.into());
            }
            Item::TypeDecl(td) => {
                mod_obj.records.insert(td.name.clone(), td);
            }
            Item::EnumDecl(ed) => {
                mod_obj.enums.insert(
                    ed.name.clone(),
                    ed.variants.into_iter().map(|v| v.name).collect(),
                );
            }
            Item::Stmt(s) => stmts.push(s),
            _ => {}
        }
    }
}

fn read_pkg_name(dir: &Path) -> Option<String> {
    let raw = fs::read_to_string(dir.join("pkg.toml")).ok()?;
    let val: toml::Value = toml::from_str(&raw).ok()?;
    val.get("package")?
        .get("name")?
        .as_str()
        .map(ToOwned::to_owned)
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
        };
        if let Some(s) = spec.as_str() {
            target.version_req = Some(s.to_owned());
        } else if let Some(t) = spec.as_table() {
            if let Some(p) = t.get("package").and_then(toml::Value::as_str) {
                p.clone_into(&mut target.pkg_name);
            }
            if let Some(p) = t.get("path").and_then(toml::Value::as_str) {
                target.path = Some(dir.join(p));
            }
            if let Some(w) = t.get("workspace").and_then(toml::Value::as_bool) {
                target.workspace = w;
            }
            if let Some(v) = t.get("version").and_then(toml::Value::as_str) {
                target.version_req = Some(v.to_owned());
            }
        }
        out.insert(alias.clone(), target);
    }
    out
}

fn collect_mvs_registry_versions(dir: &Path, mvs: &mut BTreeMap<(String, u64), Version>) {
    let deps = parse_pkg_deps(dir);
    for dep in deps.values() {
        if let Some(p) = &dep.path {
            collect_mvs_registry_versions(p, mvs);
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

fn resolve_import_dir(
    use_path: &str,
    cur_dir: &Path,
    cur_pkg_name: Option<&str>,
    deps: &BTreeMap<String, DepTarget>,
    mvs: &BTreeMap<(String, u64), Version>,
    reg_override: Option<&Path>,
) -> Option<PathBuf> {
    if let Some((first, rest)) = use_path.split_once('/') {
        if cur_pkg_name == Some(first) {
            let sub = cur_dir.join(rest);
            if sub.is_dir() {
                return Some(sub);
            }
        }
        if let Some(dep) = deps.get(first)
            && let Some(base) = resolve_dep_dir(dep, cur_dir, mvs, reg_override)
        {
            let sub = base.join(rest);
            if sub.is_dir() {
                return Some(sub);
            }
        }
    }
    if let Some(dep) = deps.get(use_path) {
        return resolve_dep_dir(dep, cur_dir, mvs, reg_override);
    }
    let local = cur_dir.join(use_path);
    local.is_dir().then_some(local)
}

fn resolve_dep_dir(
    dep: &DepTarget,
    cur_dir: &Path,
    mvs: &BTreeMap<(String, u64), Version>,
    reg_override: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = &dep.path {
        return Some(p.clone());
    }
    if dep.workspace {
        return find_workspace_member(cur_dir, &dep.pkg_name);
    }
    let reg_root = reg_override.map(Path::to_path_buf).or_else(|| {
        std::env::var(prpl_constants::env::REGISTRY)
            .ok()
            .map(PathBuf::from)
    });
    if let Some(vreq) = &dep.version_req
        && let Some(min_ver) = parse_loose_semver(vreq)
        && let Some(reg_root) = reg_root
    {
        let chosen = mvs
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

fn find_workspace_member(start_dir: &Path, target_name: &str) -> Option<PathBuf> {
    let mut cur = Some(start_dir.to_path_buf());
    while let Some(dir) = cur {
        let manifest_path = dir.join("pkg.toml");
        if let Ok(raw) = fs::read_to_string(&manifest_path)
            && let Ok(val) = toml::from_str::<toml::Value>(&raw)
            && let Some(ws) = val.get("workspace")
            && let Some(members) = ws.get("members").and_then(toml::Value::as_array)
        {
            for m in members.iter().filter_map(toml::Value::as_str) {
                let candidate_dirs: Vec<PathBuf> = if let Some(prefix) = m.strip_suffix("/*") {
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
                for cdir in candidate_dirs {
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

fn collect_virtual_module_items(prog: &Program, loaded: &mut LoadedModule) {
    for item in &prog.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::FnDecl(fd) => {
                loaded
                    .functions
                    .entry(fd.name.clone())
                    .or_default()
                    .push(fd.clone().into());
            }
            Item::TypeDecl(td) => {
                loaded.records.insert(td.name.clone(), td.clone());
            }
            Item::EnumDecl(ed) => {
                loaded.enums.insert(
                    ed.name.clone(),
                    ed.variants.iter().map(|v| v.name.clone()).collect(),
                );
            }
            _ => {}
        }
    }
}

#[test]
fn standard_modules_never_enter_external_dependency_resolution() {
    let source = "use `std/math`\nuse `vendor/metrics`\n";
    let parsed = parse(source, "imports.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    assert_eq!(
        external_imports(&parsed.program).collect::<Vec<_>>(),
        [("vendor/metrics".to_owned(), "metrics".to_owned())]
    );
}
