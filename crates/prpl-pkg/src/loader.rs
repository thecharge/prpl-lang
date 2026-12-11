//! Folder-based package loader, file-order-independent namespace merging,
//! `_test.prpl` partitioning, `export` visibility (`S-PKG-1..4`), import cycle
//! detection (`E013`), and name-collision checks (`E014`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Item, Pattern, Program, Stmt, TypeExpr};
use prpl_syntax::parse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Parsed source file belonging to a package.
#[derive(Debug, Clone)]
pub struct PackageFile {
    /// Relative filename inside the package directory.
    pub file: String,
    /// True when the filename ends with `_test.prpl`.
    pub is_test: bool,
    /// Parsed AST of the file.
    pub program: Program,
}

/// Top-level symbol category inside a PRPL package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SymbolKind {
    /// Top-level `fn` or `extern fn`.
    Fn,
    /// Top-level `type` alias or record definition.
    Type,
    /// Top-level `enum` definition.
    Enum,
    /// Top-level `let` binding.
    Let,
}

/// One merged declaration inside a package namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Declared identifier.
    pub name: String,
    /// Declaration kind.
    pub kind: SymbolKind,
    /// Whether marked `export`.
    pub exported: bool,
    /// Relative source filename.
    pub file: String,
    /// 1-based declaration line.
    pub line: usize,
    /// Canonical first-parameter type for function overload checks (`E054`).
    pub first_param_sig: Option<String>,
}

/// One `use "<path>"` import statement extracted from a package file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRef {
    /// Import path string (e.g. `"std/math"` or `"acme/http"`).
    pub path: String,
    /// Local short name derived from the last path segment.
    pub short_name: String,
    /// Source filename containing the import.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
}

/// Complete loaded folder-based package.
#[derive(Debug, Clone)]
pub struct LoadedPackage {
    /// Package name.
    pub name: String,
    /// Package root directory.
    pub dir: PathBuf,
    /// Production `.prpl` files sorted by filename.
    pub files: Vec<PackageFile>,
    /// Test `*_test.prpl` files sorted by filename.
    pub test_files: Vec<PackageFile>,
    /// All `use` imports in deterministic order.
    pub imports: Vec<ImportRef>,
    /// Merged package namespace keyed deterministically by symbol name.
    pub symbols: BTreeMap<String, Vec<Symbol>>,
    /// Subset of `symbols` marked `export`.
    pub exports: BTreeMap<String, Vec<Symbol>>,
}

impl LoadedPackage {
    /// Resolve an exported symbol for an external caller (`S-PKG-3`, `S-PKG-4`).
    pub fn resolve_export(
        &self,
        symbol: &str,
        caller_file: &str,
        line: usize,
    ) -> crate::PkgResult<&[Symbol]> {
        if let Some(list) = self.exports.get(symbol) {
            return Ok(list.as_slice());
        }
        if self.symbols.contains_key(symbol) {
            return Err(Box::new(Diagnostic::error(
                "E002",
                caller_file,
                line,
                format!("'{symbol}' is private in package '{}'", self.name),
                "Only exported declarations are visible outside a package.",
                format!("Add export before {symbol} in package '{}'.", self.name),
            )));
        }
        Err(Box::new(Diagnostic::error(
            "E002",
            caller_file,
            line,
            format!("unknown name '{symbol}' in package '{}'", self.name),
            format!("Package '{}' does not define '{symbol}'.", self.name),
            "Check the spelling or export the missing declaration.",
        )))
    }
}

/// Load a folder-based PRPL package deterministically (`S-PKG-1..4`, `E014`, `E054`).
pub fn load_package(
    dir: &Path,
    pkg_name: &str,
    include_tests: bool,
) -> (LoadedPackage, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let mut filenames = collect_prpl_filenames(dir, &mut diags);
    filenames.sort();

    let mut files = Vec::new();
    let mut test_files = Vec::new();
    for name in filenames {
        let full = dir.join(&name);
        let Ok(src) = fs::read_to_string(&full) else {
            diags.push(Diagnostic::error(
                "E001",
                &name,
                1,
                "cannot read source file",
                "The package loader could not read this file.",
                "Check file permissions and UTF-8 encoding.",
            ));
            continue;
        };
        let parsed = parse(&src, &name);
        diags.extend(parsed.diags);
        let is_test = name.ends_with("_test.prpl");
        let pf = PackageFile {
            file: name,
            is_test,
            program: parsed.program,
        };
        if is_test {
            test_files.push(pf);
        } else {
            files.push(pf);
        }
    }

    let mut imports = Vec::new();
    let mut symbols: BTreeMap<String, Vec<Symbol>> = BTreeMap::new();
    let active_iter = files
        .iter()
        .chain(if include_tests { &test_files[..] } else { &[] }.iter());
    for pf in active_iter {
        collect_file_items(pf, &mut imports, &mut symbols, &mut diags);
    }
    check_import_collisions(&imports, &mut diags);

    let mut exports: BTreeMap<String, Vec<Symbol>> = BTreeMap::new();
    for (name, syms) in &symbols {
        let exp: Vec<Symbol> = syms.iter().filter(|s| s.exported).cloned().collect();
        if !exp.is_empty() {
            exports.insert(name.clone(), exp);
        }
    }

    let pkg = LoadedPackage {
        name: pkg_name.to_owned(),
        dir: dir.to_path_buf(),
        files,
        test_files,
        imports,
        symbols,
        exports,
    };
    (pkg, diags)
}

/// Detect circular package imports deterministically (`E013`, `S-PKG-10`).
pub fn check_import_cycles(graph: &BTreeMap<String, Vec<String>>, file: &str) -> Vec<Diagnostic> {
    let mut state: BTreeMap<&str, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
    let mut stack: Vec<&str> = Vec::new();
    let mut reported: BTreeSet<String> = BTreeSet::new();
    let mut diags = Vec::new();

    for node in graph.keys() {
        if state.get(node.as_str()).copied().unwrap_or(0) == 0 {
            dfs_cycles(
                node.as_str(),
                graph,
                &mut state,
                &mut stack,
                &mut reported,
                file,
                &mut diags,
            );
        }
    }
    diags
}

fn dfs_cycles<'a>(
    node: &'a str,
    graph: &'a BTreeMap<String, Vec<String>>,
    state: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    reported: &mut BTreeSet<String>,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    state.insert(node, 1);
    stack.push(node);
    if let Some(deps) = graph.get(node) {
        let mut sorted_deps: Vec<&str> = deps.iter().map(String::as_str).collect();
        sorted_deps.sort_unstable();
        for dep in sorted_deps {
            match state.get(dep).copied().unwrap_or(0) {
                1 => {
                    if let Some(pos) = stack.iter().position(|&n| n == dep) {
                        let mut cycle: Vec<&str> = stack[pos..].to_vec();
                        cycle.push(dep);
                        let key = cycle.join(" -> ");
                        if reported.insert(key.clone()) {
                            diags.push(Diagnostic::error(
                                "E013",
                                file,
                                1,
                                format!("circular package import: {key}"),
                                "Packages cannot depend on each other in a cycle.",
                                "Move shared types into a third package.",
                            ));
                        }
                    }
                }
                0 => dfs_cycles(dep, graph, state, stack, reported, file, diags),
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(node, 2);
}

fn collect_prpl_filenames(dir: &Path, diags: &mut Vec<Diagnostic>) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        diags.push(Diagnostic::error(
            "E001",
            dir.display().to_string(),
            1,
            "cannot open package directory",
            "The package directory does not exist or cannot be read.",
            "Check the package path in pkg.toml.",
        ));
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path.extension().and_then(|s| s.to_str()) == Some("prpl")
            && let Some(name) = path.file_name().and_then(|s| s.to_str())
        {
            names.push(name.to_owned());
        }
    }
    names
}

fn collect_file_items(
    pf: &PackageFile,
    imports: &mut Vec<ImportRef>,
    symbols: &mut BTreeMap<String, Vec<Symbol>>,
    diags: &mut Vec<Diagnostic>,
) {
    for item in &pf.program.items {
        match item {
            Item::Use { path, line } => {
                let short_name = short_import_name(path);
                imports.push(ImportRef {
                    path: path.clone(),
                    short_name,
                    file: pf.file.clone(),
                    line: *line,
                });
            }
            Item::Export { item: inner, .. } => {
                register_item(inner, true, &pf.file, symbols, diags);
            }
            other => register_item(other, false, &pf.file, symbols, diags),
        }
    }
}

fn register_item(
    item: &Item,
    exported: bool,
    file: &str,
    symbols: &mut BTreeMap<String, Vec<Symbol>>,
    diags: &mut Vec<Diagnostic>,
) {
    match item {
        Item::FnDecl(f) => {
            let first = f.params.first().map(|p| canonical_type_sig(&p.ty));
            insert_symbol(
                Symbol {
                    name: f.name.clone(),
                    kind: SymbolKind::Fn,
                    exported,
                    file: file.to_owned(),
                    line: f.line,
                    first_param_sig: first,
                },
                symbols,
                diags,
            );
        }
        Item::ExternDecl(e) => {
            let first = e.params.first().map(|p| canonical_type_sig(&p.ty));
            insert_symbol(
                Symbol {
                    name: e.name.clone(),
                    kind: SymbolKind::Fn,
                    exported,
                    file: file.to_owned(),
                    line: e.line,
                    first_param_sig: first,
                },
                symbols,
                diags,
            );
        }
        Item::TypeDecl(t) => insert_symbol(
            Symbol {
                name: t.name.clone(),
                kind: SymbolKind::Type,
                exported,
                file: file.to_owned(),
                line: t.line,
                first_param_sig: None,
            },
            symbols,
            diags,
        ),
        Item::EnumDecl(e) => insert_symbol(
            Symbol {
                name: e.name.clone(),
                kind: SymbolKind::Enum,
                exported,
                file: file.to_owned(),
                line: e.line,
                first_param_sig: None,
            },
            symbols,
            diags,
        ),
        Item::Stmt(Stmt::Let { pat, line, .. }) => {
            for name in pattern_names(pat) {
                insert_symbol(
                    Symbol {
                        name,
                        kind: SymbolKind::Let,
                        exported,
                        file: file.to_owned(),
                        line: *line,
                        first_param_sig: None,
                    },
                    symbols,
                    diags,
                );
            }
        }
        _ => {}
    }
}

fn insert_symbol(
    sym: Symbol,
    symbols: &mut BTreeMap<String, Vec<Symbol>>,
    diags: &mut Vec<Diagnostic>,
) {
    let entry = symbols.entry(sym.name.clone()).or_default();
    for existing in entry.iter() {
        if existing.kind == SymbolKind::Fn && sym.kind == SymbolKind::Fn {
            if existing.first_param_sig == sym.first_param_sig {
                diags.push(Diagnostic::error(
                    "E054",
                    &sym.file,
                    sym.line,
                    format!(
                        "duplicate function '{}' with same first parameter",
                        sym.name
                    ),
                    format!(
                        "Already defined in {} on line {}.",
                        existing.file, existing.line
                    ),
                    "Rename one function or use distinct first-parameter types.",
                ));
                return;
            }
        } else {
            diags.push(Diagnostic::error(
                "E014",
                &sym.file,
                sym.line,
                format!("duplicate name '{}' in package", sym.name),
                format!(
                    "Already defined in {} on line {}.",
                    existing.file, existing.line
                ),
                "Rename one of the colliding declarations.",
            ));
            return;
        }
    }
    entry.push(sym);
}

fn check_import_collisions(imports: &[ImportRef], diags: &mut Vec<Diagnostic>) {
    let mut seen: BTreeMap<&str, &ImportRef> = BTreeMap::new();
    for imp in imports {
        if let Some(prev) = seen.get(imp.short_name.as_str()) {
            if prev.path != imp.path {
                diags.push(Diagnostic::error(
                    "E014",
                    &imp.file,
                    imp.line,
                    format!("imported package name '{}' collides", imp.short_name),
                    format!(
                        "Both '{}' and '{}' share this short name.",
                        prev.path, imp.path
                    ),
                    "Rename one dependency in pkg.toml.",
                ));
            }
        } else {
            seen.insert(&imp.short_name, imp);
        }
    }
}

fn short_import_name(path: &str) -> String {
    let last = path.rsplit('/').next().unwrap_or(path);
    last.split('@').next().unwrap_or(last).to_owned()
}

fn pattern_names(pat: &Pattern) -> Vec<String> {
    match pat {
        Pattern::Ident(n) if n != "_" => vec![n.clone()],
        Pattern::Ident(_) => Vec::new(),
        Pattern::List(items) => items
            .iter()
            .flat_map(|it| match it {
                prpl_syntax::ast::ListPatItem::Item { pat, .. } => pattern_names(pat),
                prpl_syntax::ast::ListPatItem::Rest(r) => vec![r.clone()],
            })
            .collect(),
        Pattern::Record(fields) => fields
            .iter()
            .flat_map(|f| match f {
                prpl_syntax::ast::RecPatField::Field { pat, .. } => pattern_names(pat),
                prpl_syntax::ast::RecPatField::Rest(r) => vec![r.clone()],
            })
            .collect(),
    }
}

/// Produce a deterministic canonical signature string for a `TypeExpr`.
pub fn canonical_type_sig(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named { path, args } => {
            let base = path.join(".");
            if args.is_empty() {
                base
            } else {
                let parts: Vec<String> = args
                    .iter()
                    .map(|a| match a {
                        prpl_syntax::ast::TypeArg::Type(t) => canonical_type_sig(t),
                        prpl_syntax::ast::TypeArg::Unit(u) => u.clone(),
                        prpl_syntax::ast::TypeArg::Int(v) => v.to_string(),
                        prpl_syntax::ast::TypeArg::Float(v) => format!("{v}"),
                        prpl_syntax::ast::TypeArg::Text(s) => format!("\"{s}\""),
                    })
                    .collect();
                format!("{base}<{}>", parts.join(","))
            }
        }
        TypeExpr::List(inner) => format!("{}[]", canonical_type_sig(inner)),
        TypeExpr::Array { elem, dims } => {
            let ds: Vec<String> = dims
                .iter()
                .map(|d| match d {
                    prpl_syntax::ast::ArrayDim::Fixed(n) => n.to_string(),
                    prpl_syntax::ast::ArrayDim::Named(s) => s.clone(),
                })
                .collect();
            format!("{}[{}]", canonical_type_sig(elem), ds.join(","))
        }
        TypeExpr::Optional(inner) => format!("{}?", canonical_type_sig(inner)),
        TypeExpr::Limits { base, .. } | TypeExpr::Check { base, .. } => canonical_type_sig(base),
        TypeExpr::Union(items) => {
            let mut parts: Vec<String> = items.iter().map(canonical_type_sig).collect();
            parts.sort();
            parts.join("|")
        }
        TypeExpr::Intersection(items) => {
            let mut parts: Vec<String> = items.iter().map(canonical_type_sig).collect();
            parts.sort();
            parts.join("&")
        }
        TypeExpr::Record(fields) => {
            let mut parts: Vec<String> = fields
                .iter()
                .map(|f| format!("{}:{}", f.name, canonical_type_sig(&f.ty)))
                .collect();
            parts.sort();
            format!("{{{}}}", parts.join(","))
        }
        TypeExpr::Fn { params, .. } => {
            let ps: Vec<String> = params.iter().map(canonical_type_sig).collect();
            format!("fn({})", ps.join(","))
        }
    }
}
