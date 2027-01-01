//! Reachability tree shaker (`prpl shake`, `S-TOOL-6`).

use prpl_syntax::ast::{
    Expr, IsTarget, Item, Param, Pattern, Program, RetType, Stmt, TypeArg, TypeExpr,
};
use prpl_syntax::visitor::{self, AstVisitor};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Output of reachability tree shaking (`prpl shake`).
#[derive(Debug, Clone)]
pub struct ShakeResult {
    /// Pruned program containing only reachable items.
    pub program: Program,
    /// Names of kept declarations.
    pub kept: BTreeSet<String>,
    /// Names of unreachable declarations pruned from the build.
    pub removed: BTreeSet<String>,
}

/// Remove unreachable declarations from `program`, keeping roots (`main`, `export`,
/// top-level statements, and `test`/`prove` when `keep_tests == true`) (`S-TOOL-6`).
pub fn shake_program(program: &Program, keep_tests: bool) -> ShakeResult {
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut roots: BTreeSet<String> = BTreeSet::new();
    for item in &program.items {
        let declaration = match item {
            Item::Stmt(_) => {
                References(&mut roots).visit_item(item);
                continue;
            }
            Item::TestDecl(_) | Item::ProveDecl(_) => {
                if keep_tests {
                    References(&mut roots).visit_item(item);
                }
                continue;
            }
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        if let Some(name) = item_name(declaration) {
            if matches!(item, Item::Export { .. })
                || matches!(item, Item::FnDecl(f) if f.name == "main" || !f.decorators.is_empty())
            {
                roots.insert(name.clone());
            }
            References(deps.entry(name).or_default()).visit_item(declaration);
        }
    }
    let all_named: BTreeSet<_> = deps.keys().cloned().collect();
    let reachable = reachable_names(&deps, roots);
    let mut kept_items = Vec::new();
    for item in &program.items {
        let keep = match item {
            Item::Use { .. } | Item::Export { .. } | Item::Stmt(_) => true,
            Item::TestDecl(_) | Item::ProveDecl(_) => keep_tests,
            other => item_name(other).is_some_and(|n| reachable.contains(&n)),
        };
        if keep {
            kept_items.push(item.clone());
        }
    }

    let kept: BTreeSet<String> = all_named.intersection(&reachable).cloned().collect();
    let removed: BTreeSet<String> = all_named.difference(&reachable).cloned().collect();
    ShakeResult {
        program: Program { items: kept_items },
        kept,
        removed,
    }
}

fn reachable_names(
    deps: &BTreeMap<String, BTreeSet<String>>,
    roots: BTreeSet<String>,
) -> BTreeSet<String> {
    let mut reachable = BTreeSet::new();
    let mut queue: VecDeque<String> = roots.into_iter().collect();
    while let Some(name) = queue.pop_front() {
        if reachable.insert(name.clone())
            && let Some(children) = deps.get(&name)
        {
            queue.extend(
                children
                    .iter()
                    .filter(|child| !reachable.contains(*child))
                    .cloned(),
            );
        }
    }
    reachable
}

fn item_name(item: &Item) -> Option<String> {
    match item {
        Item::FnDecl(f) => Some(f.name.clone()),
        Item::ExternDecl(e) => Some(e.name.clone()),
        Item::TypeDecl(t) => Some(t.name.clone()),
        Item::EnumDecl(e) => Some(e.name.clone()),
        Item::Stmt(Stmt::Let {
            pat: Pattern::Ident(n),
            ..
        }) => Some(n.clone()),
        _ => None,
    }
}

struct References<'a>(&'a mut BTreeSet<String>);

impl References<'_> {
    fn signature(&mut self, params: &[Param], ret: Option<&RetType>) {
        for p in params {
            collect_type_refs(&p.ty, self.0);
            if let Some(default) = &p.default {
                self.visit_expr(default);
            }
        }
        if let Some(ret) = ret {
            collect_type_refs(&ret.ok_ty, self.0);
            if let Some(error) = &ret.err_ty {
                collect_type_refs(error, self.0);
            }
        }
    }
}

impl AstVisitor for References<'_> {
    fn visit_item(&mut self, item: &Item) {
        match item {
            Item::FnDecl(f) => {
                self.signature(&f.params, f.ret.as_ref());
                for decorator in &f.decorators {
                    self.0.insert(decorator.name.clone());
                    for arg in &decorator.args {
                        self.visit_expr(arg);
                    }
                }
                self.visit_block(&f.body);
            }
            Item::ExternDecl(e) => self.signature(&e.params, e.ret.as_ref()),
            Item::TypeDecl(t) => collect_type_refs(&t.ty, self.0),
            Item::EnumDecl(e) => {
                for field in e.variants.iter().flat_map(|v| &v.fields) {
                    collect_type_refs(field, self.0);
                }
            }
            _ => visitor::walk_item(self, item),
        }
    }

    fn visit_stmt(&mut self, stmt: &Stmt) {
        if let Stmt::Let { ty: Some(ty), .. } = stmt {
            collect_type_refs(ty, self.0);
        }
        visitor::walk_stmt(self, stmt);
    }

    fn visit_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Ident { name, .. } => {
                self.0.insert(name.clone());
            }
            Expr::Is {
                target: IsTarget::Named { path, .. },
                ..
            } => {
                self.0.extend(path.first().cloned());
            }
            Expr::As { ty, .. } => collect_type_refs(ty, self.0),
            Expr::Lambda { params, .. } => {
                for ty in params.iter().filter_map(|(_, ty)| ty.as_ref()) {
                    collect_type_refs(ty, self.0);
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
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::For { .. } => {}
        }
        visitor::walk_expr(self, expr);
    }
}

fn collect_type_refs(ty: &TypeExpr, out: &mut BTreeSet<String>) {
    match ty {
        TypeExpr::Named { path, args } => collect_named_refs(path, args, out),
        TypeExpr::List(i) | TypeExpr::Optional(i) | TypeExpr::Array { elem: i, .. } => {
            collect_type_refs(i, out);
        }
        TypeExpr::Check { base, cond, .. } => {
            References(out).visit_expr(cond);
            collect_type_refs(base, out);
        }
        TypeExpr::Limits { base, .. } => {
            collect_type_refs(base, out);
        }
        TypeExpr::Union(v) | TypeExpr::Intersection(v) => {
            for t in v {
                collect_type_refs(t, out);
            }
        }
        TypeExpr::Mapped(map) => {
            collect_type_refs(&map.domain, out);
            collect_type_refs(&map.value, out);
        }
        TypeExpr::Literal(..) => {}
        TypeExpr::Record(fields) | TypeExpr::Indexed { fields, .. } => {
            if let TypeExpr::Indexed { index, .. } = ty {
                collect_type_refs(&index.value, out);
            }
            for f in fields {
                collect_type_refs(&f.ty, out);
                if let Some(default) = &f.default {
                    References(out).visit_expr(default);
                }
            }
        }
        TypeExpr::Fn { params, ret } => {
            for p in params {
                collect_type_refs(p, out);
            }
            References(out).signature(&[], ret.as_deref());
        }
    }
}

fn collect_named_refs(
    path: &[String],
    args: &[prpl_syntax::ast::TypeArg],
    out: &mut BTreeSet<String>,
) {
    if let Some(last) = path.last() {
        out.insert(last.clone());
    }
    for a in args {
        if let TypeArg::Type(t) = a {
            collect_type_refs(t, out);
        }
    }
}
