//! Whole-package static checks (`S-PKG-1..27`, `E002`, `E013`, `E014`, `E015`, `E033`, `E034`).

mod cycles;

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Item, Program, Stmt};
use prpl_syntax::parse;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) use prpl_syntax::link::ModuleSymbols as ImportedExports;

/// Run static package-graph checks for a file inside a package folder (`pkg.toml`):
/// - `E014`: dependency name collides with local subpackage folder
/// - `E013`: circular package import cycle
/// - `E034`: top-level executable statement in an imported package
/// - `E033`: `prpl.lock` SHA-256 mismatch
/// - `E015`: missing `[capabilities]` entry (e.g. `net = true` for `std/http`)
/// - `E002`: accessing a non-exported function/value/type from an imported module
pub fn check_package_graph(entry_path: &Path, entry_program: &Program) -> Vec<Diagnostic> {
    check_graph(entry_path, entry_program, true)
}

/// Check the graph before the compiler links sources. The linker will apply
/// the intersection to each actual operation, including transitive imports.
/// Standalone metadata audits still report excessive declared requirements.
pub fn check_link_inputs(entry_path: &Path, entry_program: &Program) -> Vec<Diagnostic> {
    check_graph(entry_path, entry_program, false)
}

fn check_dep_collisions<V>(
    entry_dir: &Path,
    file_str: &str,
    deps: &BTreeMap<String, V>,
    diags: &mut Vec<Diagnostic>,
) {
    for dep_alias in deps.keys() {
        let local_sub = entry_dir.join(dep_alias);
        if local_sub.is_dir() && dir_has_prpl_files(&local_sub) {
            diags.push(prpl_diag::dependencies::dependency_collision(
                file_str, 1, dep_alias,
            ));
        }
    }
}

fn check_graph(entry_path: &Path, entry_program: &Program, audit_grants: bool) -> Vec<Diagnostic> {
    let entry_dir = entry_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let pkg_toml_path = entry_dir.join("pkg.toml");
    if !crate::manifest::has_manifest(entry_dir) {
        return Vec::new();
    }
    let settings = match crate::manifest::load_runtime_settings(entry_dir) {
        Ok(settings) => settings,
        Err(error) => return vec![*error],
    };

    let file_str = entry_path.display().to_string();
    let mut diags = Vec::new();
    let pkg_val = fs::read_to_string(&pkg_toml_path)
        .ok()
        .and_then(|raw| toml::from_str::<toml::Value>(&raw).ok());

    let pkg_name = pkg_val
        .as_ref()
        .and_then(|v| v.get("package"))
        .and_then(|p| p.get("name"))
        .and_then(toml::Value::as_str)
        .map(ToOwned::to_owned);

    // 1. Check dependency vs local subfolder collisions (E014) and workspace inheritance (PKG6)
    check_workspace_dep_inheritance(entry_dir, &settings.dependencies, &mut diags);
    let deps = parse_dep_paths(entry_dir, pkg_val.as_ref());
    check_dep_collisions(entry_dir, &file_str, &deps, &mut diags);

    // 2. Check prpl.lock SHA-256 integrity (E033)
    check_lockfile(entry_dir, &file_str, &mut diags);

    // 3. Check capabilities against std/* imports (E015)
    diags.extend(crate::permissions::check_imports(
        entry_program,
        &settings.capabilities,
        &file_str,
    ));

    // 3b. Check [licenses] policy (E052) and [memory] contracts (E049)
    check_manifest_policies(entry_dir, &deps, &file_str, audit_grants, &mut diags);

    // 4. Recursively walk imports: detect cycles (E013), entry-only statements (E034),
    //    and collect exported vs private symbols (E002).
    let mut module_exports: BTreeMap<String, ImportedExports> = BTreeMap::new();
    let mut visiting: Vec<PathBuf> = Vec::new();
    let mut visiting_edges: Vec<cycles::ImportEdge> = Vec::new();
    let mut visited: BTreeSet<PathBuf> = BTreeSet::new();
    let is_test_root = entry_path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|s| s.ends_with("_test.prpl"));
    let canon_entry = fs::canonicalize(entry_dir).unwrap_or_else(|_| entry_dir.to_path_buf());
    if !is_test_root {
        visiting.push(canon_entry.clone());
    }

    let mut walk_ctx = ImportWalkCtx {
        root_dir: entry_dir,
        root_pkg_name: pkg_name.as_deref(),
        visiting: &mut visiting,
        visiting_edges: &mut visiting_edges,
        visited: &mut visited,
        diags: &mut diags,
    };
    for item in &entry_program.items {
        if let Item::Use {
            path, line, alias, ..
        } = item
        {
            if path.starts_with("std/") {
                continue;
            }
            let alias = prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned();
            if let Some(target_dir) = resolve_dep_dir(path, entry_dir, pkg_name.as_deref(), &deps) {
                let edge = cycles::ImportEdge {
                    file: file_str.clone(),
                    line: *line,
                    alias: alias.clone(),
                    used: cycles::program_uses_alias(entry_program, &alias),
                };
                let exports = walk_imported_dir(&mut walk_ctx, &target_dir, edge);
                module_exports.insert(alias, exports);
            }
        }
    }

    // 5. Check entry program references to private module values or types (E002)
    if !module_exports.is_empty() {
        check_private_access_program(&entry_program.items, &module_exports, &file_str, &mut diags);
    }

    diags
}

fn check_workspace_dep_inheritance(
    entry_dir: &Path,
    deps: &BTreeMap<String, crate::manifest::DepSpec>,
    diags: &mut Vec<Diagnostic>,
) {
    let has_ws_dep = deps.values().any(|s| s.detailed().workspace);
    if !has_ws_dep {
        return;
    }
    let mfile = entry_dir.join("pkg.toml").display().to_string();
    let ws_root = crate::resolver::find_workspace_root(entry_dir);
    let ws_manifest = crate::manifest::load_manifest(&ws_root).ok();
    let ws = ws_manifest.as_ref().and_then(|m| m.workspace.as_ref());
    let ws_deps = ws.map(|w| &w.dependencies);
    let member_names: BTreeSet<String> = crate::resolver::load_workspace(&ws_root)
        .map(|loaded| loaded.members.keys().cloned().collect())
        .unwrap_or_default();
    for (alias, spec) in deps {
        let d = spec.detailed();
        if !d.workspace {
            continue;
        }
        if d.path.is_some() || d.git.is_some() || d.version.is_some() || d.registry.is_some() {
            diags.push(prpl_diag::manifest::conflicting_workspace_dep(
                &mfile, alias,
            ));
            continue;
        }
        let target = d.package.as_deref().unwrap_or(alias.as_str());
        let declared = ws_deps.is_some_and(|w| w.contains_key(target));
        if !declared && !member_names.contains(target) {
            diags.push(prpl_diag::manifest::unknown_workspace_dep(&mfile, target));
        }
    }
}

fn parse_dep_paths(dir: &Path, pkg_val: Option<&toml::Value>) -> BTreeMap<String, Option<PathBuf>> {
    let mut out = BTreeMap::new();
    let Some(table) = pkg_val
        .and_then(|v| v.get("dependencies"))
        .and_then(toml::Value::as_table)
    else {
        return out;
    };
    for (alias, spec) in table {
        let p = spec
            .as_table()
            .and_then(|t| t.get("path"))
            .and_then(toml::Value::as_str)
            .map(|rel| dir.join(rel));
        out.insert(alias.clone(), p);
    }
    out
}

fn dir_has_prpl_files(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten()
            .any(|e| e.path().extension().and_then(|x| x.to_str()) == Some("prpl"))
    })
}

fn resolve_dep_dir(
    use_path: &str,
    cur_dir: &Path,
    root_pkg_name: Option<&str>,
    deps: &BTreeMap<String, Option<PathBuf>>,
) -> Option<PathBuf> {
    if let Some((first, rest)) = use_path.split_once('/') {
        if root_pkg_name == Some(first) {
            let sub = cur_dir.join(rest);
            if sub.is_dir() {
                return Some(sub);
            }
        }
        if let Some(Some(base)) = deps.get(first) {
            let sub = base.join(rest);
            if sub.is_dir() {
                return Some(sub);
            }
        }
    }
    if let Some(Some(base)) = deps.get(use_path)
        && base.is_dir()
    {
        return Some(base.clone());
    }
    let local = cur_dir.join(use_path);
    if local.is_dir() {
        return Some(local);
    }
    None
}

/// Verify `prpl.lock` integrity (`E033`) before dependency resolution or bundling.
pub fn check_lockfile_with_cache(
    entry_dir: &Path,
    file: &str,
    offline_cache: Option<&Path>,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    check_lockfile_inner(entry_dir, file, offline_cache, &mut diags);
    diags
}

fn check_lockfile(entry_dir: &Path, file: &str, diags: &mut Vec<Diagnostic>) {
    check_lockfile_inner(entry_dir, file, None, diags);
}

fn check_lockfile_inner(
    entry_dir: &Path,
    file: &str,
    offline_cache: Option<&Path>,
    diags: &mut Vec<Diagnostic>,
) {
    let lock_dir = crate::find_workspace_root(entry_dir);
    let lock_path = lock_dir.join("prpl.lock");
    let raw = match fs::read_to_string(&lock_path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
        Err(_) => {
            diags.push(prpl_diag::dependencies::unreadable_hash_file(
                lock_path.display().to_string(),
                1,
            ));
            return;
        }
    };
    let Ok(val) = toml::from_str::<toml::Value>(&raw) else {
        diags.push(prpl_diag::imports::invalid_lock_syntax(file, 1));
        return;
    };
    if let Err(errors) = check_workspace_lock(&lock_dir, &raw, file) {
        diags.extend(errors);
    }
    let Some(pkgs) = val.get("package").and_then(toml::Value::as_array) else {
        return;
    };
    for entry in pkgs {
        check_locked_package(&lock_dir, file, entry, offline_cache, diags);
    }
}

fn check_workspace_lock(dir: &Path, raw: &str, file: &str) -> Result<(), Vec<Diagnostic>> {
    if !crate::load_manifest(dir).is_ok_and(|manifest| manifest.workspace.is_some()) {
        return Ok(());
    }
    let ws = crate::load_workspace(dir)?;
    let roots = crate::lockfile::workspace_roots(&ws).map_err(|err| vec![*err])?;
    let lock = crate::Lockfile::from_toml(raw, file).map_err(|err| vec![*err])?;
    if lock.root != roots {
        return Err(vec![prpl_diag::lockfile::workspace_roots(file)]);
    }
    Ok(())
}

fn check_locked_package(
    entry_dir: &Path,
    file: &str,
    entry: &toml::Value,
    offline_cache: Option<&Path>,
    diags: &mut Vec<Diagnostic>,
) {
    let Some(id) = entry
        .get("identity")
        .or_else(|| entry.get("name"))
        .and_then(toml::Value::as_str)
    else {
        return;
    };
    if let Some(expected_tree) = entry.get("tree_sha256").and_then(toml::Value::as_str) {
        if let Some(dep_dir) = resolve_locked_tree_dir(entry_dir, entry, id, offline_cache) {
            match crate::fetch::hash_tree_sha256(&dep_dir) {
                Ok(actual) if actual != expected_tree => {
                    diags.push(prpl_diag::imports::tree_hash(
                        file,
                        1,
                        id,
                        expected_tree,
                        &actual,
                    ));
                }
                Err(d) => diags.push(*d),
                _ => {}
            }
        }
        return;
    }
    let Some(expected_sha) = entry.get("sha256").and_then(toml::Value::as_str) else {
        return;
    };
    let Some(source) = entry.get("source").and_then(toml::Value::as_str) else {
        return;
    };
    let dep_dir = entry_dir.join(source);
    if !dep_dir.is_dir() {
        diags.push(prpl_diag::dependencies::missing_hash_directory(
            dep_dir.display().to_string(),
            1,
        ));
        return;
    }
    let Ok(actual_sha) = hash_package_dir(&dep_dir) else {
        diags.push(prpl_diag::dependencies::unreadable_hash_file(
            dep_dir.display().to_string(),
            1,
        ));
        return;
    };
    if actual_sha != expected_sha {
        diags.push(prpl_diag::imports::checksum(
            file,
            1,
            id,
            expected_sha,
            &actual_sha,
        ));
    }
}

fn resolve_locked_tree_dir(
    entry_dir: &Path,
    entry: &toml::Value,
    id: &str,
    offline_cache: Option<&Path>,
) -> Option<PathBuf> {
    let source = entry.get("source");
    let path_rel = source
        .and_then(toml::Value::as_table)
        .and_then(|t| t.get("path"))
        .and_then(toml::Value::as_str)
        .or_else(|| source.and_then(toml::Value::as_str));
    if let Some(rel) = path_rel {
        return Some(entry_dir.join(rel));
    }
    let pkg_name = id.split('@').next().unwrap_or(id);
    let version = entry
        .get("version")
        .and_then(toml::Value::as_str)
        .unwrap_or("");
    let src_table = source.and_then(toml::Value::as_table)?;
    if let Some(reg) = src_table.get("registry").and_then(toml::Value::as_str) {
        return find_cached_or_local_registry(entry_dir, offline_cache, reg, pkg_name, version);
    }
    if src_table.get("git").and_then(toml::Value::as_str).is_some() {
        let prefix = format!("git_{pkg_name}_");
        let base = find_prefixed_cache_dir(entry_dir, offline_cache, &prefix)?;
        return Some(
            src_table
                .get("subdir")
                .and_then(toml::Value::as_str)
                .map_or(base.clone(), |sub| base.join(sub)),
        );
    }
    None
}

fn find_cached_or_local_registry(
    entry_dir: &Path,
    offline_cache: Option<&Path>,
    registry: &str,
    name: &str,
    version: &str,
) -> Option<PathBuf> {
    let prefix = format!("reg_{name}_{version}_");
    if let Some(cached) = find_prefixed_cache_dir(entry_dir, offline_cache, &prefix) {
        return Some(cached);
    }
    let local_reg = registry.strip_prefix("file://").unwrap_or(registry);
    let reg_candidate = Path::new(local_reg).join(name).join(version);
    if reg_candidate.is_dir() {
        return Some(reg_candidate);
    }
    std::env::var(prpl_constants::env::REGISTRY)
        .ok()
        .map(|root| PathBuf::from(root).join(name).join(version))
        .filter(|p| p.is_dir())
}

fn find_prefixed_cache_dir(
    entry_dir: &Path,
    offline_cache: Option<&Path>,
    prefix: &str,
) -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Some(c) = offline_cache {
        roots.push(c.to_path_buf());
    }
    if let Ok(env_cache) = std::env::var(prpl_constants::CACHE_DIR_ENV) {
        let trimmed = env_cache.trim();
        if !trimmed.is_empty() {
            roots.push(PathBuf::from(trimmed));
        }
    }
    roots.push(crate::lockfile::dependency_cache(entry_dir));
    roots.push(entry_dir.join(".prpl-cache"));
    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with(prefix))
            {
                return Some(path);
            }
        }
    }
    None
}

fn hash_package_dir(dir: &Path) -> std::io::Result<String> {
    hash_package_entries(fs::read_dir(dir)?)
}

fn hash_package_entries(
    entries: impl IntoIterator<Item = std::io::Result<fs::DirEntry>>,
) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.metadata()?.is_file() {
            files.push(entry.path());
        }
    }
    files.sort();
    for f in files {
        if let Some(name) = f.file_name().and_then(|n| n.to_str()) {
            hasher.update(name.as_bytes());
        }
        hasher.update(fs::read(&f)?);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

/// Apply the same standard-module policy to an editor's manifest snapshot.
pub fn import_permissions(program: &Program, manifest: &str, file: &str) -> Vec<Diagnostic> {
    let path = Path::new(file).with_file_name(prpl_constants::MANIFEST_FILE);
    match crate::manifest::parse_runtime_settings(manifest, &path.display().to_string()) {
        Ok(settings) => {
            let grants = &settings.capabilities;
            let mut errors = crate::permissions::check_imports(program, grants, file);
            let mut local = program.clone();
            if !grants.env {
                crate::bundle::use_environment_defaults(&mut local);
            }
            errors.extend(crate::permissions::check(&local, Some(grants), file));
            errors
        }
        Err(error) => vec![*error],
    }
}

fn check_manifest_policies(
    entry_dir: &Path,
    deps: &BTreeMap<String, Option<PathBuf>>,
    file: &str,
    audit_grants: bool,
    diags: &mut Vec<Diagnostic>,
) {
    let Ok(manifest) = crate::load_manifest(entry_dir) else {
        return;
    };
    let root_name = manifest
        .package
        .as_ref()
        .map_or("root", |p| p.name.as_str());
    let ws_root = crate::resolver::find_workspace_root(entry_dir);
    let ws_freezes = if ws_root == entry_dir {
        manifest
            .workspace
            .as_ref()
            .map(|w| w.freeze.clone())
            .unwrap_or_default()
    } else {
        crate::load_manifest(&ws_root)
            .ok()
            .and_then(|m| m.workspace.map(|w| w.freeze))
            .unwrap_or_default()
    };
    diags.extend(crate::resolver::enforce_manifest_freezes(
        entry_dir,
        &manifest,
        &ws_freezes,
        file,
    ));
    check_lockfile_freezes(&ws_root, &manifest, &ws_freezes, file, diags);
    diags.extend(crate::validate_memory_contract(
        &manifest.memory,
        root_name,
        file,
    ));

    let app_mem = load_cluster_memory_config(entry_dir);
    let mut subjects = Vec::new();
    let mut seen = BTreeSet::new();
    collect_dep_policy_subjects(
        deps,
        root_name,
        audit_grants.then_some(&manifest.capabilities),
        app_mem.as_ref(),
        file,
        &mut seen,
        &mut subjects,
        diags,
    );

    if (!subjects.is_empty()
        && (!manifest.licenses.allow_unlicensed
            || !manifest.licenses.allow.is_empty()
            || !manifest.licenses.deny.is_empty()
            || !manifest.licenses.exceptions.is_empty()))
        || !manifest.licenses.exceptions.is_empty()
    {
        let (_, lic_diags) = crate::evaluate_license_policy(&manifest.licenses, &subjects, file);
        diags.extend(lic_diags);
    }
}

fn check_lockfile_freezes(
    lock_dir: &Path,
    manifest: &crate::Manifest,
    ws_freezes: &[crate::FreezeRule],
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let mut collect_diags = Vec::new();
    let freezes = crate::resolver::collect_freezes(manifest, ws_freezes, file, &mut collect_diags);
    if freezes.is_empty() {
        return;
    }
    let lock_path = lock_dir.join("prpl.lock");
    let Ok(raw) = fs::read_to_string(&lock_path) else {
        return;
    };
    let Ok(lock) = crate::Lockfile::from_toml(&raw, file) else {
        return;
    };
    let root_name = manifest
        .package
        .as_ref()
        .map_or("root", |p| p.name.as_str());
    for pkg in &lock.package {
        let name = pkg.identity.split('@').next().unwrap_or(&pkg.identity);
        let Ok(ver) = semver::Version::parse(&pkg.version) else {
            continue;
        };
        if let Some(frz) = crate::resolver::find_matching_freeze(&freezes, name, &ver)
            && ver != frz.version
        {
            diags.push(prpl_diag::resolution::incompatible_requirement(
                file,
                root_name,
                name,
                &ver,
                &frz.identity,
                &frz.version,
                &frz.reason,
            ));
        }
    }
}

fn load_cluster_memory_config(entry_dir: &Path) -> Option<crate::AppMemoryConfig> {
    let raw = fs::read_to_string(entry_dir.join("cluster.toml")).ok()?;
    let val = toml::from_str::<toml::Value>(&raw).ok()?;
    let mem = val.get("memory")?.as_table()?;
    let mut cfg = crate::AppMemoryConfig::default();
    if let Some(b) = mem.get("backend").and_then(toml::Value::as_str) {
        b.clone_into(&mut cfg.backend);
    }
    if let Some(s) = mem.get("spill").and_then(toml::Value::as_str) {
        s.clone_into(&mut cfg.spill);
    }
    if let Some(bits) = mem
        .get("pointer_bits")
        .and_then(toml::Value::as_integer)
        .and_then(|v| u8::try_from(v).ok())
    {
        cfg.pointer_bits = bits;
    }
    if let Some(pkgs) = mem.get("packages").and_then(toml::Value::as_table) {
        for (k, v) in pkgs {
            if let Some(b) = v.as_str() {
                cfg.package_overrides.insert(k.clone(), b.to_owned());
            }
        }
    }
    Some(cfg)
}

#[allow(clippy::too_many_arguments)]
fn collect_dep_policy_subjects(
    deps: &BTreeMap<String, Option<PathBuf>>,
    parent_name: &str,
    parent_caps: Option<&crate::Capabilities>,
    app_mem: Option<&crate::AppMemoryConfig>,
    file: &str,
    seen: &mut BTreeSet<PathBuf>,
    subjects: &mut Vec<crate::LicenseSubject>,
    diags: &mut Vec<Diagnostic>,
) {
    for (alias, dep_path_opt) in deps {
        let Some(dep_dir) = dep_path_opt.as_ref().filter(|p| p.is_dir()) else {
            continue;
        };
        let canon = fs::canonicalize(dep_dir).unwrap_or_else(|_| dep_dir.clone());
        if !seen.insert(canon) {
            continue;
        }
        let Ok(dep_manifest) = crate::load_manifest(dep_dir) else {
            continue;
        };
        let dep_name = dep_manifest
            .package
            .as_ref()
            .map_or(alias.as_str(), |p| p.name.as_str());
        if let Some(grants) = parent_caps {
            diags.extend(crate::check_capability_attenuation(
                dep_name,
                &dep_manifest.capabilities,
                grants,
                file,
            ));
        }
        if let Some(app_cfg) = app_mem {
            diags.extend(crate::check_memory_compatibility(
                dep_name,
                &dep_manifest.memory,
                app_cfg,
                file,
            ));
        } else {
            diags.extend(crate::validate_memory_contract(
                &dep_manifest.memory,
                dep_name,
                file,
            ));
        }
        if let Some(meta) = &dep_manifest.package {
            let major = meta.version.split('.').next().unwrap_or("0");
            let identity = format!("{}@{major}", meta.name);
            subjects.push(crate::LicenseSubject {
                identity: identity.clone(),
                version: meta.version.clone(),
                owner: meta.owner.clone(),
                license: meta.license.clone(),
                authors: meta.authors.clone(),
                chain: vec![parent_name.to_owned(), identity],
                freeze_reason: None,
            });
        }
        let sub_val = fs::read_to_string(dep_dir.join("pkg.toml"))
            .ok()
            .and_then(|raw| toml::from_str::<toml::Value>(&raw).ok());
        let sub_deps = parse_dep_paths(dep_dir, sub_val.as_ref());
        collect_dep_policy_subjects(
            &sub_deps,
            dep_name,
            parent_caps.map(|_| &dep_manifest.capabilities),
            app_mem,
            file,
            seen,
            subjects,
            diags,
        );
    }
}

struct ImportWalkCtx<'a> {
    root_dir: &'a Path,
    root_pkg_name: Option<&'a str>,
    visiting: &'a mut Vec<PathBuf>,
    visiting_edges: &'a mut Vec<cycles::ImportEdge>,
    visited: &'a mut BTreeSet<PathBuf>,
    diags: &'a mut Vec<Diagnostic>,
}

fn walk_imported_dir(
    ctx: &mut ImportWalkCtx<'_>,
    dir: &Path,
    incoming_edge: cycles::ImportEdge,
) -> ImportedExports {
    let mut exports = ImportedExports::default();
    let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if ctx.visiting.contains(&canon) {
        ctx.diags.push(cycles::build_cycle_diagnostic(
            ctx.visiting,
            ctx.visiting_edges,
            &canon,
            &incoming_edge,
        ));
        return exports;
    }
    ctx.visiting.push(canon.clone());
    ctx.visiting_edges.push(incoming_edge);
    let already_walked = !ctx.visited.insert(canon.clone());

    let sub_pkg_val = fs::read_to_string(dir.join("pkg.toml"))
        .ok()
        .and_then(|raw| toml::from_str::<toml::Value>(&raw).ok());
    let sub_deps = parse_dep_paths(dir, sub_pkg_val.as_ref());

    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|x| x.to_str()) == Some("prpl")
                && !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|s| s.ends_with("_test.prpl"))
        })
        .collect();
    files.sort();

    let mut child_uses: Vec<(String, String, usize, String, bool)> = Vec::new();
    for f in files {
        collect_module_file_symbols(&f, already_walked, &mut exports, &mut child_uses, ctx.diags);
    }

    if !already_walked {
        for (u, f_str, u_line, alias, used) in child_uses {
            let target = resolve_dep_dir(&u, dir, ctx.root_pkg_name, &sub_deps)
                .or_else(|| resolve_dep_dir(&u, ctx.root_dir, ctx.root_pkg_name, &sub_deps));
            if let Some(tdir) = target {
                let edge = cycles::ImportEdge {
                    file: f_str,
                    line: u_line,
                    alias,
                    used,
                };
                let _ = walk_imported_dir(ctx, &tdir, edge);
            }
        }
    }

    let _ = ctx.visiting_edges.pop();
    let _ = ctx.visiting.pop();
    exports
}

fn collect_module_file_symbols(
    f: &Path,
    already_walked: bool,
    exports: &mut ImportedExports,
    child_uses: &mut Vec<(String, String, usize, String, bool)>,
    diags: &mut Vec<Diagnostic>,
) {
    let Ok(src) = fs::read_to_string(f) else {
        return;
    };
    let f_str = f.display().to_string();
    let parsed = parse(&src, &f_str);
    for item in &parsed.program.items {
        match item {
            Item::Use {
                path, line, alias, ..
            } if !path.starts_with("std/") => {
                let local_alias = prpl_syntax::ast::import_name(path, alias.as_ref()).to_owned();
                let used = cycles::program_uses_alias(&parsed.program, &local_alias);
                child_uses.push((path.clone(), f_str.clone(), *line, local_alias, used));
            }
            Item::Export { item, .. } => {
                exports.record_declaration(item, true);
            }
            item if exports.record_declaration(item, false) => {}
            Item::Stmt(stmt) if !already_walked => diags.push(
                prpl_diag::imports::non_entry_statement(&f_str, stmt_line(stmt)),
            ),
            _ => {}
        }
    }
}

pub(crate) const fn stmt_line(stmt: &Stmt) -> usize {
    match stmt {
        Stmt::Let { line, .. }
        | Stmt::Assign { line, .. }
        | Stmt::If { line, .. }
        | Stmt::Return { line, .. }
        | Stmt::Yield { line, .. }
        | Stmt::Skip { line }
        | Stmt::Stop { line }
        | Stmt::Defer { line, .. }
        | Stmt::Exit { line, .. }
        | Stmt::Expr { line, .. } => *line,
    }
}

pub(crate) fn check_private_access_program(
    items: &[Item],
    mods: &BTreeMap<String, ImportedExports>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let local = ImportedExports::collect(String::new(), items);
    let resolver = prpl_syntax::link::Rewriter::new(&local, mods);
    for item in items {
        resolver.checked_item(&mut item.clone(), file, diags);
    }
}

#[cfg(test)]
mod tests;
