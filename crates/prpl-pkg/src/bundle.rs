//! Multi-file folder package & `use` dependency AST bundler (`Task 6.9`):
//! flattens sibling `.prpl` files and transitive `[dependencies]` (path, workspace,
//! `$PRPL_REGISTRY` MVS) into a single self-contained [`Program`] ready for PIR/C11 compilation.

use prpl_syntax::ast::{
    Block, ElseBranch, Expr, ForKind, IndexItem, Item, LambdaBody, OrAction, Pattern, Program,
    RecordFieldInit, Stmt, StrPart,
};
use prpl_syntax::parse;
use semver::Version;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
struct DepTarget {
    pkg_name: String,
    path: Option<PathBuf>,
    workspace: bool,
    version_req: Option<String>,
}

struct BundleCtx {
    mvs: BTreeMap<(String, u64), Version>,
    dir_prefix: BTreeMap<PathBuf, String>,
    dir_exports: BTreeMap<PathBuf, (BTreeSet<String>, BTreeSet<String>)>,
    emitted_items: Vec<Item>,
    next_id: usize,
    registry_dir: Option<PathBuf>,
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
    let mut ctx = BundleCtx {
        mvs: BTreeMap::new(),
        dir_prefix: BTreeMap::new(),
        dir_exports: BTreeMap::new(),
        emitted_items: Vec::new(),
        next_id: 0,
        registry_dir: registry_dir.map(Path::to_path_buf),
    };
    let has_manifest = entry_dir.join("pkg.toml").is_file();
    if has_manifest {
        collect_mvs_versions(entry_dir, &mut ctx.mvs);
    }
    let pkg_name = read_pkg_name(entry_dir);
    let deps = parse_pkg_deps(entry_dir);

    let mut alias_map: BTreeMap<String, (String, BTreeSet<String>, BTreeSet<String>)> =
        BTreeMap::new();
    for item in &entry_program.items {
        if let Item::Use { path, .. } = item
            && !path.starts_with("std/")
        {
            let alias = path.rsplit('/').next().unwrap_or(path).to_owned();
            if let Some(dir) = resolve_import_dir(
                path,
                entry_dir,
                pkg_name.as_deref(),
                &deps,
                &ctx.mvs,
                ctx.registry_dir.as_deref(),
            ) {
                let (pfx, fns, globs) = ctx.load_module_dir(&dir);
                alias_map.insert(alias, (pfx, fns, globs));
            }
        }
    }

    let mut out_items = ctx.emitted_items;

    // Merge sibling non-test `.prpl` files in `entry_dir` into current namespace
    if has_manifest {
        let entry_name = entry_file
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("");
        for sibling in collect_pkg_prpl_files(entry_dir, true) {
            let sname = sibling.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if sname == entry_name || sname == "main.prpl" {
                continue;
            }
            if let Ok(src) = fs::read_to_string(&sibling) {
                let parsed = parse(&src, &sibling.display().to_string());
                if parsed.diags.is_empty() {
                    for mut it in parsed.program.items {
                        rewrite_item(&mut it, "", &BTreeSet::new(), &BTreeSet::new(), &alias_map);
                        if !matches!(&it, Item::Use { path, .. } if !path.starts_with("std/")) {
                            out_items.push(it);
                        }
                    }
                }
            }
        }
    }

    for mut it in entry_program.items.clone() {
        rewrite_item(&mut it, "", &BTreeSet::new(), &BTreeSet::new(), &alias_map);
        out_items.push(it);
    }

    Program { items: out_items }
}

impl BundleCtx {
    fn load_module_dir(&mut self, dir: &Path) -> (String, BTreeSet<String>, BTreeSet<String>) {
        let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        if let Some(pfx) = self.dir_prefix.get(&canon) {
            let (fns, globs) = self.dir_exports.get(&canon).cloned().unwrap_or_default();
            return (pfx.clone(), fns, globs);
        }
        let pfx = format!("__m{}__", self.next_id);
        self.next_id += 1;
        self.dir_prefix.insert(canon.clone(), pfx.clone());

        let pkg_name = read_pkg_name(dir);
        let deps = parse_pkg_deps(dir);
        let mut raw_items = Vec::new();
        let mut uses = Vec::new();
        for f in collect_pkg_prpl_files(dir, false) {
            if let Ok(src) = fs::read_to_string(&f) {
                let parsed = parse(&src, &f.display().to_string());
                if parsed.diags.is_empty() {
                    for item in parsed.program.items {
                        if let Item::Use { path, .. } = &item {
                            if !path.starts_with("std/") {
                                uses.push(path.clone());
                            }
                            continue;
                        }
                        raw_items.push(item);
                    }
                }
            }
        }

        let mut child_aliases = BTreeMap::new();
        for u in uses {
            let alias = u.rsplit('/').next().unwrap_or(&u).to_owned();
            if let Some(tdir) = resolve_import_dir(
                &u,
                dir,
                pkg_name.as_deref(),
                &deps,
                &self.mvs,
                self.registry_dir.as_deref(),
            ) {
                let loaded = self.load_module_dir(&tdir);
                child_aliases.insert(alias, loaded);
            }
        }

        let mut mod_fns = BTreeSet::new();
        let mut mod_globs = BTreeSet::new();
        for item in &raw_items {
            let inner = match item {
                Item::Export { item, .. } => item.as_ref(),
                other => other,
            };
            match inner {
                Item::FnDecl(fd) => {
                    mod_fns.insert(fd.name.clone());
                }
                Item::Stmt(Stmt::Let {
                    pat: Pattern::Ident(n),
                    ..
                }) => {
                    mod_globs.insert(n.clone());
                }
                _ => {}
            }
        }
        self.dir_exports
            .insert(canon, (mod_fns.clone(), mod_globs.clone()));

        for item in raw_items {
            let mut inner = match item {
                Item::Export { item, .. } => *item,
                other => other,
            };
            rewrite_item(&mut inner, &pfx, &mod_fns, &mod_globs, &child_aliases);
            self.emitted_items.push(inner);
        }
        (pfx, mod_fns, mod_globs)
    }
}

type AliasMap = BTreeMap<String, (String, BTreeSet<String>, BTreeSet<String>)>;

fn rewrite_item(
    item: &mut Item,
    pfx: &str,
    mod_fns: &BTreeSet<String>,
    mod_globs: &BTreeSet<String>,
    aliases: &AliasMap,
) {
    match item {
        Item::Export { item: inner, .. } => {
            rewrite_item(inner, pfx, mod_fns, mod_globs, aliases);
        }
        Item::FnDecl(fd) => {
            if !pfx.is_empty() {
                fd.name = format!("{pfx}{}", fd.name);
            }
            rewrite_block(&mut fd.body, pfx, mod_fns, mod_globs, aliases);
        }
        Item::TestDecl(td) => {
            if let Some((_, iter)) = &mut td.for_each {
                rewrite_expr(iter, pfx, mod_fns, mod_globs, aliases);
            }
            rewrite_block(&mut td.body, pfx, mod_fns, mod_globs, aliases);
        }
        Item::Stmt(s) => {
            if !pfx.is_empty()
                && let Stmt::Let {
                    pat: Pattern::Ident(n),
                    ..
                } = s
            {
                *n = format!("{pfx}{n}");
            }
            rewrite_stmt(s, pfx, mod_fns, mod_globs, aliases);
        }
        _ => {}
    }
}

fn rewrite_block(
    block: &mut Block,
    pfx: &str,
    mod_fns: &BTreeSet<String>,
    mod_globs: &BTreeSet<String>,
    aliases: &AliasMap,
) {
    for s in &mut block.stmts {
        rewrite_stmt(s, pfx, mod_fns, mod_globs, aliases);
    }
}

fn rewrite_stmt(
    stmt: &mut Stmt,
    pfx: &str,
    mod_fns: &BTreeSet<String>,
    mod_globs: &BTreeSet<String>,
    aliases: &AliasMap,
) {
    match stmt {
        Stmt::Let { value, .. }
        | Stmt::Return {
            value: Some(value), ..
        }
        | Stmt::Defer { expr: value, .. }
        | Stmt::Yield { value, .. }
        | Stmt::Expr { expr: value, .. } => rewrite_expr(value, pfx, mod_fns, mod_globs, aliases),
        Stmt::Assign { target, value, .. } => {
            rewrite_expr(target, pfx, mod_fns, mod_globs, aliases);
            rewrite_expr(value, pfx, mod_fns, mod_globs, aliases);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            rewrite_expr(cond, pfx, mod_fns, mod_globs, aliases);
            rewrite_block(then_block, pfx, mod_fns, mod_globs, aliases);
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::Block(b) => rewrite_block(b, pfx, mod_fns, mod_globs, aliases),
                    ElseBranch::ElseIf(s) => rewrite_stmt(s, pfx, mod_fns, mod_globs, aliases),
                }
            }
        }
        _ => {}
    }
}

fn rewrite_expr(
    expr: &mut Expr,
    pfx: &str,
    mod_fns: &BTreeSet<String>,
    mod_globs: &BTreeSet<String>,
    aliases: &AliasMap,
) {
    match expr {
        Expr::Ident { name, .. } => {
            if !pfx.is_empty() && (mod_fns.contains(name) || mod_globs.contains(name)) {
                *name = format!("{pfx}{name}");
            }
        }
        Expr::Field { value, field, line } => {
            if let Expr::Ident { name: alias, .. } = value.as_ref()
                && let Some((mpfx, mfns, mglobs)) = aliases.get(alias)
                && (mfns.contains(field) || mglobs.contains(field))
            {
                let line_v = *line;
                let qualified = format!("{mpfx}{field}");
                *expr = Expr::Ident {
                    name: qualified,
                    line: line_v,
                };
                return;
            }
            rewrite_expr(value, pfx, mod_fns, mod_globs, aliases);
        }
        Expr::Call { callee, args, .. } => {
            rewrite_expr(callee, pfx, mod_fns, mod_globs, aliases);
            for (_, a) in args {
                rewrite_expr(a, pfx, mod_fns, mod_globs, aliases);
            }
        }
        Expr::Str { parts, .. } => {
            for p in parts {
                if let StrPart::Interp(e) = p {
                    rewrite_expr(e, pfx, mod_fns, mod_globs, aliases);
                }
            }
        }
        Expr::List { items, .. } => {
            for (_, it) in items {
                rewrite_expr(it, pfx, mod_fns, mod_globs, aliases);
            }
        }
        Expr::Record { fields, .. } => {
            for f in fields {
                match f {
                    RecordFieldInit::Field { value, .. } | RecordFieldInit::Spread(value) => {
                        rewrite_expr(value, pfx, mod_fns, mod_globs, aliases);
                    }
                }
            }
        }
        Expr::Binary { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::Pipe { left, right, .. } => {
            rewrite_expr(left, pfx, mod_fns, mod_globs, aliases);
            rewrite_expr(right, pfx, mod_fns, mod_globs, aliases);
        }
        Expr::Unary { expr: inner, .. }
        | Expr::As { expr: inner, .. }
        | Expr::Is { expr: inner, .. } => {
            rewrite_expr(inner, pfx, mod_fns, mod_globs, aliases);
        }
        other => rewrite_compound_expr(other, pfx, mod_fns, mod_globs, aliases),
    }
}

fn rewrite_compound_expr(
    expr: &mut Expr,
    pfx: &str,
    mod_fns: &BTreeSet<String>,
    mod_globs: &BTreeSet<String>,
    aliases: &AliasMap,
) {
    match expr {
        Expr::Or { left, action, .. } => {
            rewrite_expr(left, pfx, mod_fns, mod_globs, aliases);
            match action {
                OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) => {
                    rewrite_expr(e, pfx, mod_fns, mod_globs, aliases);
                }
                _ => {}
            }
        }
        Expr::Index { value, indices, .. } => {
            rewrite_expr(value, pfx, mod_fns, mod_globs, aliases);
            for it in indices {
                match it {
                    IndexItem::Single(e) => rewrite_expr(e, pfx, mod_fns, mod_globs, aliases),
                    IndexItem::Slice { start, end, .. } => {
                        if let Some(s) = start {
                            rewrite_expr(s, pfx, mod_fns, mod_globs, aliases);
                        }
                        if let Some(e) = end {
                            rewrite_expr(e, pfx, mod_fns, mod_globs, aliases);
                        }
                    }
                }
            }
        }
        Expr::Lambda { body, .. } => match body {
            LambdaBody::Expr(e) => rewrite_expr(e, pfx, mod_fns, mod_globs, aliases),
            LambdaBody::Block(b) => rewrite_block(b, pfx, mod_fns, mod_globs, aliases),
        },
        Expr::For { kind, body, .. } => {
            match kind {
                ForKind::Each { iter, .. } => rewrite_expr(iter, pfx, mod_fns, mod_globs, aliases),
                ForKind::While(c) => rewrite_expr(c, pfx, mod_fns, mod_globs, aliases),
                ForKind::Forever => {}
            }
            rewrite_block(body, pfx, mod_fns, mod_globs, aliases);
        }
        _ => {}
    }
}

fn collect_pkg_prpl_files(dir: &Path, skip_tests: bool) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("prpl")
                && (!skip_tests
                    || !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|s| s.ends_with("_test.prpl")))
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
    let reg_root = reg_override
        .map(Path::to_path_buf)
        .or_else(|| std::env::var("PRPL_REGISTRY").ok().map(PathBuf::from));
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
