//! Bind source names to their defining package before flattening the module graph.

use prpl_syntax::ast::{
    Block, ElseBranch, EnumDecl, Expr, ForKind, IndexItem, IsTarget, Item, LambdaBody, OrAction,
    Param, Pattern, RecordFieldInit, RetType, Stmt, StrPart, TypeArg, TypeExpr, TypeParam,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type AliasMap = BTreeMap<String, ModuleSymbols>;

#[derive(Clone, Default)]
pub(super) struct ModuleSymbols {
    prefix: String,
    functions: BTreeSet<String>,
    globals: BTreeSet<String>,
    types: BTreeSet<String>,
    exported_types: BTreeSet<String>,
}

impl ModuleSymbols {
    pub(super) fn collect(prefix: String, items: &[Item]) -> Self {
        let mut symbols = Self {
            prefix,
            ..Self::default()
        };
        for item in items {
            let (inner, exported) = match item {
                Item::Export { item, .. } => (item.as_ref(), true),
                item => (item, false),
            };
            match inner {
                Item::TypeDecl(decl) => {
                    symbols.types.insert(decl.name.clone());
                    if exported {
                        symbols.exported_types.insert(decl.name.clone());
                    }
                }
                Item::FnDecl(decl) => {
                    symbols.functions.insert(decl.name.clone());
                }
                Item::Stmt(Stmt::Let {
                    pat: Pattern::Ident(name),
                    ..
                }) => {
                    symbols.globals.insert(name.clone());
                }
                _ => {}
            }
        }
        symbols
    }

    fn qualified(&self, name: &str) -> String {
        format!("{}{name}", self.prefix)
    }
}

pub(super) struct Rewriter<'a> {
    bindings: BTreeSet<String>,
    local: &'a ModuleSymbols,
    imports: &'a AliasMap,
    params: &'a [TypeParam],
    use_environment_defaults: bool,
}

impl<'a> Rewriter<'a> {
    pub(super) fn new(local: &'a ModuleSymbols, imports: &'a AliasMap) -> Self {
        Self {
            bindings: BTreeSet::new(),
            local,
            imports,
            params: &[],
            use_environment_defaults: false,
        }
    }
    fn with_params<'b>(&'b self, params: &'b [TypeParam]) -> Rewriter<'b> {
        Rewriter {
            bindings: self.bindings.clone(),
            local: self.local,
            imports: self.imports,
            params,
            use_environment_defaults: self.use_environment_defaults,
        }
    }
    fn path(&self, path: &mut Vec<String>) {
        let qualified = match path.as_slice() {
            [name]
                if self.local.types.contains(name)
                    && !self.params.iter().any(|p| p.name == *name) =>
            {
                self.local.qualified(name)
            }
            [alias, name] => {
                let Some(module) = self.imports.get(alias) else {
                    return;
                };
                if !module.exported_types.contains(name) {
                    return;
                }
                module.qualified(name)
            }
            _ => return,
        };
        *path = vec![qualified];
    }
    fn signature(&self, params: &mut [Param], ret: Option<&mut RetType>) {
        for p in params {
            self.ty(&mut p.ty);
            if let Some(default) = &mut p.default {
                self.expr(default);
            }
        }
        if let Some(ret) = ret {
            self.ret(ret);
        }
    }
    fn ret(&self, ret: &mut RetType) {
        self.ty(&mut ret.ok_ty);
        if let Some(err) = &mut ret.err_ty {
            self.ty(err);
        }
    }
    fn ty(&self, ty: &mut TypeExpr) {
        match ty {
            TypeExpr::Named { path, args } => {
                self.path(path);
                for arg in args {
                    if let TypeArg::Type(inner) = arg {
                        self.ty(inner);
                    }
                }
            }
            TypeExpr::Record(fields) => {
                for field in fields {
                    self.ty(&mut field.ty);
                    if let Some(expr) = &mut field.default {
                        self.expr(expr);
                    }
                }
            }
            TypeExpr::Fn { params, ret } => {
                for param in params {
                    self.ty(param);
                }
                if let Some(ret) = ret {
                    self.ret(ret);
                }
            }
            TypeExpr::Optional(base)
            | TypeExpr::List(base)
            | TypeExpr::Array { elem: base, .. }
            | TypeExpr::Limits { base, .. } => self.ty(base),
            TypeExpr::Check { base, cond, .. } => {
                self.ty(base);
                self.expr(cond);
            }
            TypeExpr::Union(parts) | TypeExpr::Intersection(parts) => {
                for part in parts {
                    self.ty(part);
                }
            }
        }
    }
    pub(super) fn item(&self, item: &mut Item) {
        match item {
            Item::Export { item: inner, .. } => {
                self.item(inner);
            }
            Item::TypeDecl(td) => {
                if self.local.types.contains(&td.name) {
                    td.name = self.local.qualified(&td.name);
                }
                self.with_params(&td.tparams).ty(&mut td.ty);
            }
            Item::EnumDecl(ed) => self.enum_payloads(ed),
            Item::ProveDecl(proof) => self.block(&mut proof.body),
            Item::ExternDecl(fd) => self.signature(&mut fd.params, fd.ret.as_mut()),
            Item::FnDecl(fd) => {
                if !self.local.prefix.is_empty() {
                    fd.name = self.local.qualified(&fd.name);
                }
                let mut scope = self.with_params(&fd.tparams);
                scope.signature(&mut fd.params, fd.ret.as_mut());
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
            Item::Stmt(s) => {
                if !self.local.prefix.is_empty()
                    && let Stmt::Let {
                        pat: Pattern::Ident(n),
                        ..
                    } = s
                {
                    *n = self.local.qualified(n);
                }
                self.stmt(s);
            }
            Item::Use { .. } => {}
        }
    }

    fn enum_payloads(&self, ed: &mut EnumDecl) {
        let scope = self.with_params(&ed.tparams);
        for ty in ed
            .variants
            .iter_mut()
            .flat_map(|variant| &mut variant.fields)
        {
            scope.ty(ty);
        }
    }

    fn bind(&mut self, pattern: &Pattern) {
        use prpl_syntax::ast::{ListPatItem, RecPatField};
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
            Stmt::Let { ty, value, .. } => {
                if let Some(ty) = ty {
                    self.ty(ty);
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
            _ => {}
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
            Expr::As { expr, ty, .. } => {
                self.ty(ty);
                self.expr(expr);
            }
            Expr::Is { expr, target, .. } => {
                if let IsTarget::Named { path, .. } = target {
                    self.path(path);
                }
                self.expr(expr);
            }
            Expr::Unary { expr: inner, .. } => {
                self.expr(inner);
            }
            other => self.compound_expr(other),
        }
    }

    fn value_reference(&self, expr: &mut Expr) {
        match expr {
            Expr::Ident { name, .. } => {
                if !self.local.prefix.is_empty()
                    && !self.bindings.contains(name)
                    && (self.local.functions.contains(name) || self.local.globals.contains(name))
                {
                    *name = self.local.qualified(name);
                }
            }
            Expr::Field {
                value,
                field,
                line,
                span,
            } => {
                if let Expr::Ident { name: alias, .. } = value.as_ref()
                    && !self.bindings.contains(alias)
                    && let Some(module) = self.imports.get(alias)
                    && (module.functions.contains(field) || module.globals.contains(field))
                {
                    let line_v = *line;
                    let qualified = module.qualified(field);
                    *expr = Expr::Ident {
                        name: qualified,
                        span: *span,
                        line: line_v,
                    };
                    return;
                }
                self.expr(value);
            }
            _ => {}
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
            _ => {}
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
            Expr::Lambda { params, body, .. } => {
                let mut scope = self.with_params(self.params);
                for (pat, ty) in params {
                    scope.bind(pat);
                    if let Some(ty) = ty {
                        self.ty(ty);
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
            _ => {}
        }
    }
}

fn literal_environment_read(expr: &Expr) -> bool {
    matches!(expr, Expr::Call { callee, args, .. }
        if matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "env")
        && matches!(args.as_slice(), [(false, Expr::Str { parts, .. })]
            if parts.iter().all(|part| matches!(part, StrPart::Literal(_)))))
}

pub(super) fn environment_defaults(items: &mut [Item]) {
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
        let source = r"
fn product(): int { return 7 }
fn example(): int {
    if true {
        let mut product = 1
        for i in 0..4 { product += i }
        assert(product == 7)
    }
    return product()
}";
        let parsed = prpl_syntax::parse(source, "shadow.prpl");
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
}
