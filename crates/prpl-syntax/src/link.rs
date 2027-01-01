//! Bind source names to their defining package before flattening the module graph.

use crate::ast::{
    Block, ElseBranch, EnumDecl, Expr, ForKind, IndexItem, IsTarget, Item, LambdaBody, OrAction,
    Param, Pattern, RecordFieldInit, RetType, Stmt, StrPart, TypeArg, TypeExpr, TypeParam,
};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// File-local names pointing to already resolved modules.
pub type AliasMap = BTreeMap<String, ModuleSymbols>;

/// Symbols with a single identity across local import names.
#[derive(Debug, Clone, Default)]
pub struct ModuleSymbols {
    receiver: Option<String>,
    prefix: String,
    functions: BTreeSet<String>,
    globals: BTreeSet<String>,
    enums: BTreeSet<String>,
    types: BTreeSet<String>,
    exported_types: BTreeSet<String>,
    exported_values: BTreeSet<String>,
}

impl ModuleSymbols {
    pub(crate) fn receiver(name: &str) -> Self {
        Self {
            receiver: Some(name.to_owned()),
            ..Self::default()
        }
    }

    /// Collect names before rewriting any individual source file.
    pub fn collect(prefix: String, items: &[Item]) -> Self {
        let mut symbols = Self {
            prefix,
            ..Self::default()
        };
        for item in items {
            let (inner, exported) = match item {
                Item::Export { item, .. } => (item.as_ref(), true),
                item => (item, false),
            };
            symbols.record_declaration(inner, exported);
        }
        symbols
    }

    /// Build the same public interface for direct checks and package linking.
    pub fn record_declaration(&mut self, item: &Item, exported: bool) -> bool {
        let name = match item {
            Item::TypeDecl(decl) => {
                self.record_type(&decl.name, exported);
                return true;
            }
            Item::EnumDecl(decl) => {
                self.record_type(&decl.name, exported);
                self.enums.insert(decl.name.clone());
                self.globals.insert(decl.name.clone());
                &decl.name
            }
            Item::FnDecl(decl) => {
                self.functions.insert(decl.name.clone());
                &decl.name
            }
            Item::Stmt(Stmt::Let {
                pat: Pattern::Ident(name),
                ..
            }) => {
                self.globals.insert(name.clone());
                name
            }
            _ => return false,
        };
        if exported {
            self.exported_values.insert(name.clone());
        }
        true
    }

    fn record_type(&mut self, name: &str, exported: bool) {
        self.types.insert(name.to_owned());
        if exported {
            self.exported_types.insert(name.to_owned());
        }
    }

    /// Whether a caller outside the declaring package may use this value.
    pub fn exports_value(&self, name: &str) -> bool {
        self.exported_values.contains(name)
    }

    fn qualified(&self, name: &str) -> String {
        format!("{}{name}", self.prefix)
    }
}

/// Resolve references while tracking lexical shadowing.
pub struct Rewriter<'a> {
    visibility: Option<(&'a str, &'a RefCell<Vec<prpl_diag::Diagnostic>>)>,
    references: Option<&'a std::cell::RefCell<BTreeMap<String, Vec<crate::Span>>>>,
    bindings: BTreeSet<String>,
    local: &'a ModuleSymbols,
    imports: &'a AliasMap,
    params: &'a [TypeParam],
    use_environment_defaults: bool,
}

impl<'a> Rewriter<'a> {
    /// Create a resolver for this file's module and imports.
    pub fn new(local: &'a ModuleSymbols, imports: &'a AliasMap) -> Self {
        Self {
            visibility: None,
            references: None,
            bindings: BTreeSet::new(),
            local,
            imports,
            params: &[],
            use_environment_defaults: false,
        }
    }
    pub(crate) fn track(
        &mut self,
        references: &'a std::cell::RefCell<BTreeMap<String, Vec<crate::Span>>>,
    ) {
        self.references = Some(references);
    }
    fn with_params<'b>(&'b self, params: &'b [TypeParam]) -> Rewriter<'b> {
        Rewriter {
            visibility: self.visibility,
            references: self.references,
            bindings: self.bindings.clone(),
            local: self.local,
            imports: self.imports,
            params,
            use_environment_defaults: self.use_environment_defaults,
        }
    }
    /// Resolve and enforce visibility in the same lexical scope. This avoids
    /// mistaking fields of a shadowing local record for package references.
    pub fn checked_item(
        &self,
        item: &mut Item,
        file: &str,
        issues: &mut Vec<prpl_diag::Diagnostic>,
    ) {
        let errors = RefCell::new(Vec::new());
        let mut scope = self.with_params(self.params);
        scope.visibility = Some((file, &errors));
        scope.item(item);
        issues.extend(errors.into_inner());
    }

    fn private_access(&self, alias: &str, member: &str, line: usize, ty: bool) {
        if let Some((file, errors)) = self.visibility {
            let name = alias.strip_prefix("$import:").unwrap_or(alias);
            let error = if ty {
                prpl_diag::imports::private_type(file, line, name, member)
            } else {
                prpl_diag::imports::private_member(file, line, name, member)
            };
            errors.borrow_mut().push(error);
        }
    }

    // Enum choices may be written as Phase.Idle at both the declaring
    // site and a direct importer. Only an unambiguous public enum can
    // supply that short spelling. Keep its identity across aliases.
    fn enum_name(&self, name: &str, line: usize) -> Option<String> {
        if self.local.types.contains(name) {
            return self
                .local
                .enums
                .contains(name)
                .then(|| self.local.qualified(name));
        }
        let mut available = self
            .imports
            .iter()
            .filter(|(_, module)| module.enums.contains(name) && module.exports_value(name));
        let (first, module) = available.next()?;
        if let Some((other, _)) = available.find(|(_, m)| m.prefix != module.prefix) {
            if let Some((file, errors)) = self.visibility {
                errors.borrow_mut().push(prpl_diag::imports::ambiguous_enum(
                    file, line, name, first, other,
                ));
            }
            return None;
        }
        Some(module.qualified(name))
    }

    fn path(&self, path: &mut Vec<String>, line: usize) {
        let qualified = match path.as_slice() {
            [name]
                if self.local.types.contains(name)
                    && !self.params.iter().any(|p| p.name == *name) =>
            {
                self.local.qualified(name)
            }
            [name] if !self.params.iter().any(|p| p.name == *name) => {
                let Some(qualified) = self.enum_name(name, line) else {
                    return;
                };
                qualified
            }
            [alias, name] => {
                let Some(module) = self.imports.get(alias) else {
                    return;
                };
                if let Some(name) = &module.receiver {
                    path[0].clone_from(name);
                    return;
                }
                if !module.exported_types.contains(name) {
                    if module.types.contains(name) {
                        self.private_access(alias, name, line, true);
                    }
                    return;
                }
                module.qualified(name)
            }
            _ => return,
        };
        *path = vec![qualified];
    }
    fn signature(&self, params: &mut [Param], ret: Option<&mut RetType>, line: usize) {
        for p in params {
            self.ty(&mut p.ty, p.line);
            if let Some(default) = &mut p.default {
                self.expr(default);
            }
        }
        if let Some(ret) = ret {
            self.ret(ret, line);
        }
    }
    fn ret(&self, ret: &mut RetType, line: usize) {
        self.ty(&mut ret.ok_ty, line);
        if let Some(err) = &mut ret.err_ty {
            self.ty(err, line);
        }
    }
    fn arguments(&self, args: &mut [TypeArg], line: usize) {
        for arg in args {
            if let TypeArg::Type(inner) = arg {
                self.ty(inner, line);
            }
        }
    }

    fn ty(&self, ty: &mut TypeExpr, line: usize) {
        if let TypeExpr::Indexed { index, .. } = ty {
            self.ty(&mut index.value, line);
        }
        match ty {
            TypeExpr::Named { path, args } => {
                self.path(path, line);
                self.arguments(args, line);
            }
            TypeExpr::Literal(..) => {}
            TypeExpr::Mapped(map) => {
                self.ty(&mut map.domain, line);
                self.ty(&mut map.value, line);
            }
            TypeExpr::Record(fields) | TypeExpr::Indexed { fields, .. } => {
                for field in fields {
                    self.ty(
                        &mut field.ty,
                        if field.key_line == 0 {
                            line
                        } else {
                            field.key_line
                        },
                    );
                    if let Some(expr) = &mut field.default {
                        self.expr(expr);
                    }
                }
            }
            TypeExpr::Fn { params, ret } => {
                for param in params {
                    self.ty(param, line);
                }
                if let Some(ret) = ret {
                    self.ret(ret, line);
                }
            }
            TypeExpr::Optional(base)
            | TypeExpr::List(base)
            | TypeExpr::Array { elem: base, .. }
            | TypeExpr::Limits { base, .. } => self.ty(base, line),
            TypeExpr::Check { base, cond, .. } => {
                self.ty(base, line);
                self.expr(cond);
            }
            TypeExpr::Union(parts) | TypeExpr::Intersection(parts) => {
                for part in parts {
                    self.ty(part, line);
                }
            }
        }
    }
    fn qualify_top_stmt(&self, s: &mut Stmt) {
        if !self.local.prefix.is_empty()
            && let Stmt::Let {
                pat: Pattern::Ident(n),
                ..
            } = s
            && self.local.globals.contains(n)
        {
            *n = self.local.qualified(n);
        }
        self.stmt(s);
    }

    /// Resolve references in one declaration or top-level statement.
    pub fn item(&self, item: &mut Item) {
        match item {
            Item::Export { item: inner, .. } => {
                self.item(inner);
            }
            Item::TypeDecl(td) => {
                if self.local.types.contains(&td.name) {
                    td.name = self.local.qualified(&td.name);
                }
                self.with_params(&td.tparams).ty(&mut td.ty, td.line);
            }
            Item::EnumDecl(ed) => self.enum_payloads(ed),
            Item::ProveDecl(proof) => self.block(&mut proof.body),
            Item::ExternDecl(fd) => self.signature(&mut fd.params, fd.ret.as_mut(), fd.line),
            Item::FnDecl(fd) => {
                if !self.local.prefix.is_empty() && self.local.functions.contains(&fd.name) {
                    fd.name = self.local.qualified(&fd.name);
                }
                let mut scope = self.with_params(&fd.tparams);
                scope.signature(&mut fd.params, fd.ret.as_mut(), fd.line);
                for param in &fd.params {
                    scope.bind(&param.pat);
                }
                scope.block(&mut fd.body);
            }
            Item::TestDecl(td) => {
                if let Some((_, iter)) = &mut td.for_each {
                    self.expr(iter);
                }
                self.block(&mut td.body);
            }
            Item::Stmt(s) => self.qualify_top_stmt(s),
            Item::Use { .. } => {}
        }
    }

    fn enum_payloads(&self, ed: &mut EnumDecl) {
        if self.local.types.contains(&ed.name) {
            ed.name = self.local.qualified(&ed.name);
        }
        let scope = self.with_params(&ed.tparams);
        for ty in ed
            .variants
            .iter_mut()
            .flat_map(|variant| &mut variant.fields)
        {
            scope.ty(ty, ed.line);
        }
    }

    fn bind(&mut self, pattern: &Pattern) {
        use crate::ast::{ListPatItem, RecPatField};
        match pattern {
            Pattern::Ident(name) => {
                self.bindings.insert(name.clone());
            }
            Pattern::Record(fields) => {
                for field in fields {
                    match field {
                        RecPatField::Rest(name) => {
                            self.bindings.insert(name.clone());
                        }
                        RecPatField::Field { pat, .. } => self.bind(pat),
                    }
                }
            }
            Pattern::List(items) => {
                for item in items {
                    match item {
                        ListPatItem::Rest(name) => {
                            self.bindings.insert(name.clone());
                        }
                        ListPatItem::Item { pat, .. } => self.bind(pat),
                    }
                }
            }
        }
    }

    fn block(&self, block: &mut Block) {
        let mut scope = self.with_params(self.params);
        for s in &mut block.stmts {
            scope.stmt(s);
            if let Stmt::Let { pat, .. } = s {
                scope.bind(pat);
            }
        }
    }

    fn stmt(&self, stmt: &mut Stmt) {
        match stmt {
            Stmt::Let {
                ty, value, line, ..
            } => {
                if let Some(ty) = ty {
                    self.ty(ty, *line);
                }
                self.expr(value);
            }
            Stmt::Exit {
                message: Some(value),
                ..
            }
            | Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Defer { expr: value, .. }
            | Stmt::Yield { value, .. }
            | Stmt::Expr { expr: value, .. } => self.expr(value),
            Stmt::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_block);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => self.block(b),
                        ElseBranch::ElseIf(s) => self.stmt(s),
                    }
                }
            }
            Stmt::Return { value: None, .. }
            | Stmt::Exit { message: None, .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }

    fn expr(&self, expr: &mut Expr) {
        if self.use_environment_defaults
            && let Expr::Or {
                left,
                action: OrAction::Default(default),
                ..
            } = expr
            && literal_environment_read(left)
        {
            *expr = *default.clone();
            self.expr(expr);
            return;
        }
        match expr {
            Expr::Ident { .. } | Expr::Field { .. } => self.value_reference(expr),
            Expr::Call { callee, args, .. } => {
                self.expr(callee);
                for (_, a) in args {
                    self.expr(a);
                }
            }
            Expr::Str { .. } | Expr::List { .. } | Expr::Record { .. } => self.literal(expr),
            Expr::Binary { left, right, .. }
            | Expr::Range {
                start: left,
                end: right,
                ..
            }
            | Expr::Pipe { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
            Expr::As { expr, ty, line, .. } => {
                self.ty(ty, *line);
                self.expr(expr);
            }
            Expr::Is {
                expr, target, line, ..
            } => {
                self.is_target(target, *line);
                self.expr(expr);
            }
            Expr::Unary { expr: inner, .. } => {
                self.expr(inner);
            }
            Expr::Ternary { .. }
            | Expr::Or { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => self.compound_expr(expr),
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. } => {}
        }
    }

    fn is_target(&self, target: &mut IsTarget, line: usize) {
        if let IsTarget::Named { path, .. } = target {
            if let [name, _] = path.as_mut_slice()
                && !self.imports.contains_key(name)
                && let Some(qualified) = self.enum_name(name, line)
            {
                *name = qualified;
            } else {
                self.path(path, line);
            }
        }
    }

    fn module_value(&self, expr: &mut Expr) -> bool {
        let Expr::Field {
            value,
            field,
            line,
            span,
        } = expr
        else {
            return false;
        };
        let Expr::Ident {
            name: alias,
            span: source,
            ..
        } = value.as_mut()
        else {
            return false;
        };
        if self.bindings.contains(alias) {
            return false;
        }
        let Some(module) = self.imports.get(alias) else {
            return false;
        };
        if let (Some(refs), Some(range)) = (self.references, *source) {
            refs.borrow_mut()
                .entry(alias.clone())
                .or_default()
                .push(range);
        }
        if let Some(name) = &module.receiver {
            alias.clone_from(name);
        } else if module.functions.contains(field) || module.globals.contains(field) {
            if module.exports_value(field) {
                *expr = Expr::Ident {
                    mut_arg: false,
                    name: module.qualified(field),
                    span: *span,
                    line: *line,
                };
            } else {
                self.private_access(alias, field, *line, false);
            }
        }
        true
    }

    fn value_reference(&self, expr: &mut Expr) {
        if self.module_value(expr) {
            return;
        }
        match expr {
            Expr::Ident { name, .. } => {
                if !self.local.prefix.is_empty()
                    && !self.bindings.contains(name)
                    && (self.local.functions.contains(name) || self.local.globals.contains(name))
                {
                    *name = self.local.qualified(name);
                }
            }
            Expr::Field { value, line, .. } => {
                if let Expr::Ident { name, .. } = value.as_mut()
                    && !self.bindings.contains(name)
                    && let Some(qualified) = self.enum_name(name, *line)
                {
                    *name = qualified;
                } else {
                    self.expr(value);
                }
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
    }

    fn literal(&self, expr: &mut Expr) {
        match expr {
            Expr::Str { parts, .. } => {
                for p in parts {
                    if let StrPart::Interp(e) = p {
                        self.expr(e);
                    }
                }
            }
            Expr::List { items, .. } => {
                for (_, it) in items {
                    self.expr(it);
                }
            }
            Expr::Record { fields, .. } => {
                for f in fields {
                    match f {
                        RecordFieldInit::Field { value, .. } | RecordFieldInit::Spread(value) => {
                            self.expr(value);
                        }
                    }
                }
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Ident { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
    }

    fn index(&self, index: &mut IndexItem) {
        match index {
            IndexItem::Single(expr) => self.expr(expr),
            IndexItem::Slice {
                start, end, step, ..
            } => {
                for expr in [start, end, step].into_iter().flatten() {
                    self.expr(expr);
                }
            }
        }
    }

    fn compound_expr(&self, expr: &mut Expr) {
        match expr {
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.expr(cond);
                self.expr(then_expr);
                self.expr(else_expr);
            }
            Expr::Or { left, action, .. } => {
                self.expr(left);
                match action {
                    OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) => {
                        self.expr(e);
                    }
                    _ => {}
                }
            }
            Expr::Index { value, indices, .. } => {
                self.expr(value);
                for it in indices {
                    self.index(it);
                }
            }
            Expr::Lambda { params, body, line } => {
                let mut scope = self.with_params(self.params);
                for (pat, ty) in params {
                    scope.bind(pat);
                    if let Some(ty) = ty {
                        self.ty(ty, *line);
                    }
                }
                match body {
                    LambdaBody::Expr(e) => scope.expr(e),
                    LambdaBody::Block(b) => scope.block(b),
                }
            }
            Expr::For { kind, body, .. } => {
                let mut scope = self.with_params(self.params);
                match kind {
                    ForKind::Each { iter, pat, .. } => {
                        self.expr(iter);
                        scope.bind(pat);
                    }
                    ForKind::While(c) => self.expr(c),
                    ForKind::Forever => {}
                }
                scope.block(body);
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::Ident { .. }
            | Expr::List { .. }
            | Expr::Record { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Field { .. } => {}
        }
    }
}

fn literal_environment_read(expr: &Expr) -> bool {
    matches!(expr, Expr::Call { callee, args, .. }
        if matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "env")
        && matches!(args.as_slice(), [(false, Expr::Str { parts, .. })]
            if parts.iter().all(|part| matches!(part, StrPart::Literal(_)))))
}

/// Protect explicit aliases when merging a sibling into another source file.
/// A dollar sign cannot occur in a user identifier. Within one package a
/// dependency path has one identity, even when two files spell its name differently.
pub fn scope_imports(items: &mut [Item]) {
    let mut aliases = AliasMap::new();
    for item in &mut *items {
        if let Item::Use {
            path,
            alias: Some(alias),
            ..
        } = item
            && !path.starts_with("std/")
        {
            let key = format!("$import:{path}");
            let local = std::mem::replace(&mut alias.name, key);
            aliases.insert(local, ModuleSymbols::receiver(&alias.name));
        }
    }
    if !aliases.is_empty() {
        let local = ModuleSymbols::default();
        let resolver = Rewriter::new(&local, &aliases);
        for item in items {
            resolver.item(item);
        }
    }
}

/// Scope non-exported top-level `let` bindings to their defining file so sibling
/// files in one package can each declare private constants with the same name.
pub fn scope_file_locals(file_label: &str, items: &mut [Item]) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for item in &*items {
        if let Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(name),
            ..
        }) = item
            && name != "_"
        {
            *counts.entry(name.clone()).or_insert(0) += 1;
        }
    }
    let globals: BTreeSet<String> = counts
        .into_iter()
        .filter_map(|(name, count)| (count == 1).then_some(name))
        .collect();
    if globals.is_empty() {
        return;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in file_label.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let local = ModuleSymbols {
        prefix: format!("__prpl_f{hash:016x}__"),
        globals,
        ..ModuleSymbols::default()
    };
    let imports = AliasMap::new();
    let resolver = Rewriter::new(&local, &imports);
    for item in items {
        resolver.item(item);
    }
}

/// Apply the browser policy for unavailable environment lookups.
pub fn environment_defaults(items: &mut [Item]) {
    let symbols = ModuleSymbols::collect(String::new(), items);
    if symbols.functions.contains("env") {
        return;
    }
    let imports = AliasMap::new();
    let mut rewrite = Rewriter::new(&symbols, &imports);
    rewrite.use_environment_defaults = true;
    for item in items {
        rewrite.item(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_shadow_ends_at_the_closing_brace() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-syntax/link_local_shadow_ends_at_the_closing_brace.prpl"
        ));
        let parsed = crate::parse(source, "shadow.prpl");
        assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
        let mut items = parsed.program.items;
        let symbols = ModuleSymbols::collect("__pkg__".to_owned(), &items);
        Rewriter::new(&symbols, &AliasMap::new()).item(&mut items[1]);
        let Item::FnDecl(f) = &items[1] else { panic!() };
        let Stmt::If { then_block, .. } = &f.body.stmts[0] else {
            panic!()
        };
        let Stmt::Expr {
            expr: Expr::For { body, .. },
            ..
        } = &then_block.stmts[1]
        else {
            panic!()
        };
        assert!(
            matches!(&body.stmts[0],Stmt::Assign{target: Expr::Ident{name,..},..} if name=="product")
        );
        let Stmt::Return {
            value: Some(Expr::Call { callee, .. }),
            ..
        } = &f.body.stmts[1]
        else {
            panic!()
        };
        assert!(matches!(callee.as_ref(),Expr::Ident{name,..} if name=="__pkg__product"));
    }

    #[test]
    fn scope_file_locals_isolates_private_top_level_lets_across_siblings() {
        let src_a = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-syntax/link_file_constants_a.prpl"
        ));
        let src_b = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-syntax/link_file_constants_b.prpl"
        ));
        let mut a = crate::parse(src_a, "other.prpl");
        let mut b = crate::parse(src_b, "sizes.prpl");
        assert!(a.diags.is_empty() && b.diags.is_empty());
        scope_file_locals("other.prpl", &mut a.program.items);
        scope_file_locals("sizes.prpl", &mut b.program.items);
        let Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(name_a),
            ..
        }) = &a.program.items[0]
        else {
            panic!("expected let in a");
        };
        let Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(name_b),
            ..
        }) = &b.program.items[0]
        else {
            panic!("expected let in b");
        };
        assert_ne!(name_a, name_b);
        assert!(name_a.ends_with("__SIZE"));
        assert!(name_b.ends_with("__SIZE"));
        assert!(matches!(
            &a.program.items[1],
            Item::Export { item, .. } if matches!(item.as_ref(), Item::FnDecl(f) if f.name == "both")
        ));
    }
}
