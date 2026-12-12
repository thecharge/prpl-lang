//! Whole-package static checks (`S-PKG-1..27`, `E002`, `E013`, `E014`, `E015`, `E033`, `E034`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Block, ElseBranch, Expr, Item, Program, Stmt, TypeArg, TypeExpr};
use prpl_syntax::parse;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
struct ImportedExports {
    exported_values: BTreeSet<String>,
    private_values: BTreeSet<String>,
    exported_types: BTreeSet<String>,
    private_types: BTreeSet<String>,
}

/// Run static package-graph checks for a file inside a package folder (`pkg.toml`):
/// - `E014`: dependency name collides with local subpackage folder
/// - `E013`: circular package import cycle
/// - `E034`: top-level executable statement in an imported package
/// - `E033`: `prpl.lock` SHA-256 mismatch
/// - `E015`: missing `[capabilities]` entry (e.g. `net = true` for `std/http`)
/// - `E002`: accessing a non-exported function/value/type from an imported module
pub fn check_package_graph(entry_path: &Path, entry_program: &Program) -> Vec<Diagnostic> {
    let entry_dir = entry_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let pkg_toml_path = entry_dir.join("pkg.toml");
    if !pkg_toml_path.is_file() {
        return Vec::new();
    }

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

    // 1. Check dependency vs local subfolder collisions (E014)
    let deps = parse_dep_paths(entry_dir, pkg_val.as_ref());
    for dep_alias in deps.keys() {
        let local_sub = entry_dir.join(dep_alias);
        if local_sub.is_dir() && dir_has_prpl_files(&local_sub) {
            diags.push(Diagnostic::error(
                "E014",
                &file_str,
                1,
                format!("package name '{dep_alias}' collides with local folder '{dep_alias}/'"),
                "A dependency and a local subpackage cannot share the same name.",
                format!("Rename the dependency or the local folder '{dep_alias}'."),
            ));
        }
    }

    // 2. Check prpl.lock SHA-256 integrity (E033)
    check_lockfile(entry_dir, &file_str, &mut diags);

    // 3. Check capabilities against std/* imports (E015)
    check_capabilities(entry_program, pkg_val.as_ref(), &file_str, &mut diags);

    // 3b. Check [licenses] policy (E052) and [memory] contracts (E049)
    check_manifest_policies(entry_dir, &deps, &file_str, &mut diags);

    // 4. Recursively walk imports: detect cycles (E013), entry-only statements (E034),
    //    and collect exported vs private symbols (E002).
    let mut module_exports: BTreeMap<String, ImportedExports> = BTreeMap::new();
    let mut visiting: Vec<PathBuf> = Vec::new();
    let mut visited: BTreeSet<PathBuf> = BTreeSet::new();
    if let Ok(canon_entry) = fs::canonicalize(entry_dir) {
        visiting.push(canon_entry);
    }

    let mut walk_ctx = ImportWalkCtx {
        root_dir: entry_dir,
        root_pkg_name: pkg_name.as_deref(),
        visiting: &mut visiting,
        visited: &mut visited,
        diags: &mut diags,
    };
    for item in &entry_program.items {
        if let Item::Use { path, line } = item {
            if path.starts_with("std/") {
                continue;
            }
            let alias = path.rsplit('/').next().unwrap_or(path).to_owned();
            if let Some(target_dir) = resolve_dep_dir(path, entry_dir, pkg_name.as_deref(), &deps) {
                let exports = walk_imported_dir(&mut walk_ctx, &target_dir, &file_str, *line);
                module_exports.insert(alias, exports);
            }
        }
    }

    // 5. Check entry program references to private module values or types (E002)
    if !module_exports.is_empty() {
        check_private_access_program(entry_program, &module_exports, &file_str, &mut diags);
    }

    diags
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

fn check_lockfile(entry_dir: &Path, file: &str, diags: &mut Vec<Diagnostic>) {
    let lock_path = entry_dir.join("prpl.lock");
    let Ok(raw) = fs::read_to_string(&lock_path) else {
        return;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&raw) else {
        diags.push(Diagnostic::error(
            "E033",
            file,
            1,
            "invalid prpl.lock syntax",
            "Could not parse prpl.lock as valid TOML.",
            "Restore a valid prpl.lock or regenerate it with prpl lock.",
        ));
        return;
    };
    let Some(pkgs) = val.get("package").and_then(toml::Value::as_array) else {
        return;
    };
    for entry in pkgs {
        let Some(id) = entry.get("identity").and_then(toml::Value::as_str) else {
            continue;
        };
        if let Some(expected_tree) = entry.get("tree_sha256").and_then(toml::Value::as_str) {
            let rel = entry
                .get("source")
                .and_then(toml::Value::as_table)
                .and_then(|t| t.get("path"))
                .and_then(toml::Value::as_str)
                .or_else(|| entry.get("source").and_then(toml::Value::as_str));
            if let Some(src_path) = rel {
                let dep_dir = entry_dir.join(src_path);
                if dep_dir.is_dir() {
                    match crate::fetch::hash_tree_sha256(&dep_dir) {
                        Ok(actual) if actual != expected_tree => {
                            diags.push(Diagnostic::error(
                                "E033",
                                file,
                                1,
                                format!("lockfile tree_sha256 mismatch for '{id}'"),
                                format!("Expected tree_sha256 {expected_tree}, got {actual}."),
                                "Restore the dependency source or update prpl.lock intentionally.",
                            ));
                        }
                        Err(d) => diags.push(*d),
                        _ => {}
                    }
                }
            }
            continue;
        }
        let Some(expected_sha) = entry.get("sha256").and_then(toml::Value::as_str) else {
            continue;
        };
        let Some(source) = entry.get("source").and_then(toml::Value::as_str) else {
            continue;
        };
        let dep_dir = entry_dir.join(source);
        if dep_dir.is_dir() {
            let actual_sha = hash_package_dir(&dep_dir);
            if actual_sha != expected_sha {
                diags.push(Diagnostic::error(
                    "E033",
                    file,
                    1,
                    format!("lockfile checksum mismatch for '{id}'"),
                    format!("Expected sha256 {expected_sha}, got {actual_sha}."),
                    "Restore the dependency source or update prpl.lock intentionally.",
                ));
            }
        }
    }
}

fn hash_package_dir(dir: &Path) -> String {
    let mut hasher = Sha256::new();
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    for f in files {
        if let Some(name) = f.file_name().and_then(|n| n.to_str()) {
            hasher.update(name.as_bytes());
        }
        if let Ok(bytes) = fs::read(&f) {
            hasher.update(&bytes);
        }
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn check_capabilities(
    program: &Program,
    pkg_val: Option<&toml::Value>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let caps = pkg_val
        .and_then(|v| v.get("capabilities"))
        .and_then(toml::Value::as_table);
    let has_bool_cap = |k: &str| {
        caps.and_then(|t| t.get(k))
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    };
    let has_fs_cap = |need_write: bool| -> bool {
        match caps.and_then(|t| t.get("fs")) {
            Some(toml::Value::String(s)) => {
                if need_write {
                    s == "write"
                } else {
                    s == "read" || s == "write"
                }
            }
            Some(toml::Value::Boolean(b)) => *b,
            _ => false,
        }
    };
    for item in &program.items {
        let Item::Use { path, line } = item else {
            continue;
        };
        let Some(spec) = prpl_stdlib::lookup_std_module(path) else {
            continue;
        };
        let Some(cap) = spec.capability else {
            continue;
        };
        let (granted, fix_hint) = match cap {
            "fs:read" => (
                has_fs_cap(false),
                "Add fs = \"read\" (or \"write\") under [capabilities] in pkg.toml.".to_owned(),
            ),
            "fs:write" => (
                has_fs_cap(true),
                "Add fs = \"write\" under [capabilities] in pkg.toml.".to_owned(),
            ),
            other => (
                has_bool_cap(other),
                format!("Add {other} = true under [capabilities] in pkg.toml."),
            ),
        };
        if !granted {
            diags.push(Diagnostic::error(
                "E015",
                file,
                *line,
                format!("capability '{cap}' is required for {path}"),
                format!("This package does not declare {cap} in pkg.toml."),
                fix_hint,
            ));
        }
    }
}

fn check_manifest_policies(
    entry_dir: &Path,
    deps: &BTreeMap<String, Option<PathBuf>>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let Ok(manifest) = crate::load_manifest(entry_dir) else {
        return;
    };
    let root_name = manifest
        .package
        .as_ref()
        .map_or("root", |p| p.name.as_str());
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
        &manifest.capabilities,
        app_mem.as_ref(),
        file,
        &mut seen,
        &mut subjects,
        diags,
    );

    if !subjects.is_empty()
        && (!manifest.licenses.allow_unlicensed
            || !manifest.licenses.allow.is_empty()
            || !manifest.licenses.deny.is_empty()
            || !manifest.licenses.exceptions.is_empty())
    {
        let (_, lic_diags) = crate::evaluate_license_policy(&manifest.licenses, &subjects, file);
        diags.extend(lic_diags);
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
    parent_caps: &crate::Capabilities,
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
        diags.extend(crate::check_capability_attenuation(
            dep_name,
            &dep_manifest.capabilities,
            parent_caps,
            file,
        ));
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
            &dep_manifest.capabilities,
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
    visited: &'a mut BTreeSet<PathBuf>,
    diags: &'a mut Vec<Diagnostic>,
}

fn walk_imported_dir(
    ctx: &mut ImportWalkCtx<'_>,
    dir: &Path,
    caller_file: &str,
    caller_line: usize,
) -> ImportedExports {
    let mut exports = ImportedExports::default();
    let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if ctx.visiting.contains(&canon) {
        ctx.diags.push(Diagnostic::error(
            "E013",
            caller_file,
            caller_line,
            "circular package import detected",
            "Two packages cannot import each other in a cycle.",
            "Move shared definitions into a third package.",
        ));
        return exports;
    }
    ctx.visiting.push(canon.clone());
    let already_walked = !ctx.visited.insert(canon);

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

    let mut child_uses: Vec<(String, String, usize)> = Vec::new();
    for f in files {
        collect_module_file_symbols(&f, already_walked, &mut exports, &mut child_uses, ctx.diags);
    }

    if !already_walked {
        for (u, f_str, u_line) in child_uses {
            let target = resolve_dep_dir(&u, dir, ctx.root_pkg_name, &sub_deps)
                .or_else(|| resolve_dep_dir(&u, ctx.root_dir, ctx.root_pkg_name, &sub_deps));
            if let Some(tdir) = target {
                let _ = walk_imported_dir(ctx, &tdir, &f_str, u_line);
            }
        }
    }

    let _ = ctx.visiting.pop();
    exports
}

fn collect_module_file_symbols(
    f: &Path,
    already_walked: bool,
    exports: &mut ImportedExports,
    child_uses: &mut Vec<(String, String, usize)>,
    diags: &mut Vec<Diagnostic>,
) {
    let Ok(src) = fs::read_to_string(f) else {
        return;
    };
    let f_str = f.display().to_string();
    let parsed = parse(&src, &f_str);
    for item in &parsed.program.items {
        match item {
            Item::Use { path, line } if !path.starts_with("std/") => {
                child_uses.push((path.clone(), f_str.clone(), *line));
            }
            Item::Export { item: inner, .. } => match inner.as_ref() {
                Item::FnDecl(fd) => {
                    exports.exported_values.insert(fd.name.clone());
                }
                Item::TypeDecl(td) => {
                    exports.exported_types.insert(td.name.clone());
                }
                Item::EnumDecl(ed) => {
                    exports.exported_types.insert(ed.name.clone());
                    exports.exported_values.insert(ed.name.clone());
                }
                Item::Stmt(Stmt::Let {
                    pat: prpl_syntax::ast::Pattern::Ident(n),
                    ..
                }) => {
                    exports.exported_values.insert(n.clone());
                }
                _ => {}
            },
            Item::FnDecl(fd) => {
                exports.private_values.insert(fd.name.clone());
            }
            Item::TypeDecl(td) => {
                exports.private_types.insert(td.name.clone());
            }
            Item::EnumDecl(ed) => {
                exports.private_types.insert(ed.name.clone());
                exports.private_values.insert(ed.name.clone());
            }
            Item::Stmt(Stmt::Let {
                pat: prpl_syntax::ast::Pattern::Ident(n),
                ..
            }) => {
                exports.private_values.insert(n.clone());
            }
            Item::Stmt(stmt) if !already_walked => {
                let line = stmt_line(stmt);
                diags.push(Diagnostic::error(
                    "E034",
                    &f_str,
                    line,
                    "statements are only allowed in the entry file",
                    "Importing a package must not execute top-level statements.",
                    "Move this statement into a function or into the entry file.",
                ));
            }
            _ => {}
        }
    }
}

const fn stmt_line(stmt: &Stmt) -> usize {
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

fn check_private_access_program(
    program: &Program,
    mods: &BTreeMap<String, ImportedExports>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        match inner {
            Item::FnDecl(fd) => {
                for p in &fd.params {
                    check_private_type_expr(&p.ty, p.line, mods, file, diags);
                }
                if let Some(r) = &fd.ret {
                    check_private_type_expr(&r.ok_ty, fd.line, mods, file, diags);
                }
                check_private_block(&fd.body, mods, file, diags);
            }
            Item::TypeDecl(td) => {
                check_private_type_expr(&td.ty, td.line, mods, file, diags);
            }
            Item::Stmt(s) => check_private_stmt(s, mods, file, diags),
            Item::TestDecl(td) => check_private_block(&td.body, mods, file, diags),
            _ => {}
        }
    }
}

fn check_private_block(
    block: &Block,
    mods: &BTreeMap<String, ImportedExports>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    for s in &block.stmts {
        check_private_stmt(s, mods, file, diags);
    }
}

fn check_private_stmt(
    stmt: &Stmt,
    mods: &BTreeMap<String, ImportedExports>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    match stmt {
        Stmt::Let {
            ty, value, line, ..
        } => {
            if let Some(t) = ty {
                check_private_type_expr(t, *line, mods, file, diags);
            }
            check_private_expr(value, mods, file, diags);
        }
        Stmt::Assign { target, value, .. } => {
            check_private_expr(target, mods, file, diags);
            check_private_expr(value, mods, file, diags);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            check_private_expr(cond, mods, file, diags);
            check_private_block(then_block, mods, file, diags);
            if let Some(ElseBranch::Block(b)) = else_branch {
                check_private_block(b, mods, file, diags);
            } else if let Some(ElseBranch::ElseIf(inner)) = else_branch {
                check_private_stmt(inner, mods, file, diags);
            }
        }
        Stmt::Expr { expr, .. }
        | Stmt::Yield { value: expr, .. }
        | Stmt::Defer { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        }
        | Stmt::Exit {
            message: Some(expr),
            ..
        } => check_private_expr(expr, mods, file, diags),
        _ => {}
    }
}

fn check_private_expr(
    expr: &Expr,
    mods: &BTreeMap<String, ImportedExports>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    match expr {
        Expr::Field { value, field, line } => {
            if let Expr::Ident { name: mod_name, .. } = value.as_ref()
                && let Some(exp) = mods.get(mod_name)
                && !exp.exported_values.contains(field)
                && exp.private_values.contains(field)
            {
                diags.push(Diagnostic::error(
                    "E002",
                    file,
                    *line,
                    format!("{mod_name}.{field} is private"),
                    format!("{field} is not marked export in package {mod_name}."),
                    format!("Add `export` before {field} in package {mod_name}."),
                ));
            }
            check_private_expr(value, mods, file, diags);
        }
        Expr::Call { callee, args, .. } => {
            check_private_expr(callee, mods, file, diags);
            for (_, a) in args {
                check_private_expr(a, mods, file, diags);
            }
        }
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            check_private_expr(left, mods, file, diags);
            check_private_expr(right, mods, file, diags);
        }
        Expr::Or { left, .. } | Expr::Unary { expr: left, .. } | Expr::As { expr: left, .. } => {
            check_private_expr(left, mods, file, diags);
        }
        Expr::List { items, .. } => {
            for (_, it) in items {
                check_private_expr(it, mods, file, diags);
            }
        }
        Expr::For { body, .. } => check_private_block(body, mods, file, diags),
        _ => {}
    }
}

fn check_private_type_expr(
    te: &TypeExpr,
    line: usize,
    mods: &BTreeMap<String, ImportedExports>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    match te {
        TypeExpr::Named { path, args } => {
            if path.len() == 2
                && let Some(exp) = mods.get(&path[0])
                && !exp.exported_types.contains(&path[1])
                && exp.private_types.contains(&path[1])
            {
                diags.push(Diagnostic::error(
                    "E002",
                    file,
                    line,
                    format!("{}.{} is private", path[0], path[1]),
                    format!("{} is not marked export in package {}.", path[1], path[0]),
                    format!(
                        "Add `export` before type {} in package {}.",
                        path[1], path[0]
                    ),
                ));
            }
            for a in args {
                if let TypeArg::Type(inner) = a {
                    check_private_type_expr(inner, line, mods, file, diags);
                }
            }
        }
        TypeExpr::Optional(inner) | TypeExpr::List(inner) | TypeExpr::Array { elem: inner, .. } => {
            check_private_type_expr(inner, line, mods, file, diags);
        }
        TypeExpr::Record(fields) => {
            for f in fields {
                check_private_type_expr(&f.ty, line, mods, file, diags);
            }
        }
        _ => {}
    }
}
