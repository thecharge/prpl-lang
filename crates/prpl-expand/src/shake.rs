//! Reachability tree shaker (`prpl shake`, `S-TOOL-6`).

use prpl_syntax::ast::{
    Block, ElseBranch, Expr, ForKind, Item, LambdaBody, Pattern, Program, Stmt, StrPart, TypeArg,
    TypeExpr,
};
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
    let mut all_named: BTreeSet<String> = BTreeSet::new();

    for item in &program.items {
        match item {
            Item::Export { item: inner, .. } => {
                if let Some(name) = item_name(inner) {
                    roots.insert(name.clone());
                    all_named.insert(name.clone());
                    collect_item_refs(inner, deps.entry(name).or_default());
                }
            }
            Item::FnDecl(fd) => {
                all_named.insert(fd.name.clone());
                if fd.name == "main" || !fd.decorators.is_empty() {
                    roots.insert(fd.name.clone());
                }
                collect_item_refs(item, deps.entry(fd.name.clone()).or_default());
            }
            Item::ExternDecl(ex) => {
                all_named.insert(ex.name.clone());
                collect_item_refs(item, deps.entry(ex.name.clone()).or_default());
            }
            Item::TypeDecl(td) => {
                all_named.insert(td.name.clone());
                collect_item_refs(item, deps.entry(td.name.clone()).or_default());
            }
            Item::EnumDecl(ed) => {
                all_named.insert(ed.name.clone());
                collect_item_refs(item, deps.entry(ed.name.clone()).or_default());
            }
            Item::TestDecl(_) | Item::ProveDecl(_) if keep_tests => {
                let mut refs = BTreeSet::new();
                collect_item_refs(item, &mut refs);
                roots.extend(refs);
            }
            Item::Stmt(s) => {
                let mut refs = BTreeSet::new();
                collect_stmt_refs(s, &mut refs);
                roots.extend(refs);
            }
            _ => {}
        }
    }

    let mut reachable = BTreeSet::new();
    let mut queue: VecDeque<String> = roots.into_iter().collect();
    while let Some(cur) = queue.pop_front() {
        if reachable.insert(cur.clone())
            && let Some(children) = deps.get(&cur)
        {
            for ch in children {
                if !reachable.contains(ch) {
                    queue.push_back(ch.clone());
                }
            }
        }
    }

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

fn collect_item_refs(item: &Item, out: &mut BTreeSet<String>) {
    match item {
        Item::FnDecl(f) => {
            for p in &f.params {
                collect_type_refs(&p.ty, out);
                if let Some(default) = &p.default {
                    collect_expr_refs(default, out);
                }
            }
            if let Some(r) = &f.ret {
                collect_type_refs(&r.ok_ty, out);
                if let Some(e) = &r.err_ty {
                    collect_type_refs(e, out);
                }
            }
            for decorator in &f.decorators {
                out.insert(decorator.name.clone());
                for arg in &decorator.args {
                    collect_expr_refs(arg, out);
                }
            }
            collect_block_refs(&f.body, out);
        }
        Item::ExternDecl(e) => {
            for p in &e.params {
                collect_type_refs(&p.ty, out);
                if let Some(default) = &p.default {
                    collect_expr_refs(default, out);
                }
            }
            if let Some(r) = &e.ret {
                collect_type_refs(&r.ok_ty, out);
            }
        }
        Item::TypeDecl(t) => collect_type_refs(&t.ty, out),
        Item::EnumDecl(e) => {
            for v in &e.variants {
                for f in &v.fields {
                    collect_type_refs(f, out);
                }
            }
        }
        Item::TestDecl(t) => collect_block_refs(&t.body, out),
        Item::ProveDecl(p) => collect_block_refs(&p.body, out),
        Item::Stmt(s) => collect_stmt_refs(s, out),
        _ => {}
    }
}

fn collect_block_refs(block: &Block, out: &mut BTreeSet<String>) {
    for stmt in &block.stmts {
        collect_stmt_refs(stmt, out);
    }
}

fn collect_stmt_refs(stmt: &Stmt, out: &mut BTreeSet<String>) {
    match stmt {
        Stmt::Let { ty, value, .. } => {
            if let Some(t) = ty {
                collect_type_refs(t, out);
            }
            collect_expr_refs(value, out);
        }
        Stmt::Assign { target, value, .. } => {
            collect_expr_refs(target, out);
            collect_expr_refs(value, out);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            collect_expr_refs(cond, out);
            collect_block_refs(then_block, out);
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::Block(b) => collect_block_refs(b, out),
                    ElseBranch::ElseIf(inner) => collect_stmt_refs(inner, out),
                }
            }
        }
        Stmt::Expr { expr, .. } | Stmt::Yield { value: expr, .. } | Stmt::Defer { expr, .. } => {
            collect_expr_refs(expr, out);
        }
        Stmt::Return { value: Some(v), .. }
        | Stmt::Exit {
            message: Some(v), ..
        } => collect_expr_refs(v, out),
        _ => {}
    }
}

fn collect_expr_refs(expr: &Expr, out: &mut BTreeSet<String>) {
    match expr {
        Expr::Ident { name, .. } => {
            out.insert(name.clone());
        }
        Expr::Str { parts, .. } => {
            for p in parts {
                if let StrPart::Interp(e) = p {
                    collect_expr_refs(e, out);
                }
            }
        }
        Expr::Call { callee, args, .. } => {
            collect_expr_refs(callee, out);
            for (_, a) in args {
                collect_expr_refs(a, out);
            }
        }
        Expr::Field { value, .. } | Expr::Unary { expr: value, .. } => {
            collect_expr_refs(value, out);
        }
        Expr::Or { left, action, .. } => {
            collect_expr_refs(left, out);
            match action {
                prpl_syntax::ast::OrAction::Default(e)
                | prpl_syntax::ast::OrAction::Return(Some(e))
                | prpl_syntax::ast::OrAction::Exit(Some(e)) => collect_expr_refs(e, out),
                _ => {}
            }
        }
        Expr::Is { expr, target, .. } => {
            collect_expr_refs(expr, out);
            if let prpl_syntax::ast::IsTarget::Named { path, .. } = target
                && let Some(first) = path.first()
            {
                out.insert(first.clone());
            }
        }
        Expr::Record { fields, .. } => collect_record_refs(fields, out),
        Expr::Index { value, indices, .. } => {
            collect_expr_refs(value, out);
            collect_index_refs(indices, out);
        }
        Expr::As { expr, ty, .. } => {
            collect_expr_refs(expr, out);
            collect_type_refs(ty, out);
        }
        Expr::Binary { left, right, .. }
        | Expr::Pipe { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => {
            collect_expr_refs(left, out);
            collect_expr_refs(right, out);
        }
        Expr::For { kind, body, .. } => {
            match kind {
                ForKind::Each { iter, .. } => collect_expr_refs(iter, out),
                ForKind::While(c) => collect_expr_refs(c, out),
                ForKind::Forever => {}
            }
            collect_block_refs(body, out);
        }
        Expr::Lambda { params, body, .. } => {
            for ty in params.iter().filter_map(|(_, ty)| ty.as_ref()) {
                collect_type_refs(ty, out);
            }
            match body {
                LambdaBody::Expr(e) => collect_expr_refs(e, out),
                LambdaBody::Block(b) => collect_block_refs(b, out),
            }
        }
        Expr::List { items, .. } => {
            for (_, e) in items {
                collect_expr_refs(e, out);
            }
        }
        _ => {}
    }
}

fn collect_record_refs(fields: &[prpl_syntax::ast::RecordFieldInit], out: &mut BTreeSet<String>) {
    for f in fields {
        match f {
            prpl_syntax::ast::RecordFieldInit::Field { value, .. }
            | prpl_syntax::ast::RecordFieldInit::Spread(value) => collect_expr_refs(value, out),
        }
    }
}

fn collect_index_refs(indices: &[prpl_syntax::ast::IndexItem], out: &mut BTreeSet<String>) {
    for idx in indices {
        match idx {
            prpl_syntax::ast::IndexItem::Single(e) => collect_expr_refs(e, out),
            prpl_syntax::ast::IndexItem::Slice {
                start, end, step, ..
            } => {
                if let Some(s) = start {
                    collect_expr_refs(s, out);
                }
                if let Some(e) = end {
                    collect_expr_refs(e, out);
                }
                if let Some(st) = step {
                    collect_expr_refs(st, out);
                }
            }
        }
    }
}

fn collect_type_refs(ty: &TypeExpr, out: &mut BTreeSet<String>) {
    match ty {
        TypeExpr::Named { path, args } => {
            if let Some(last) = path.last() {
                out.insert(last.clone());
            }
            for a in args {
                if let TypeArg::Type(t) = a {
                    collect_type_refs(t, out);
                }
            }
        }
        TypeExpr::List(i) | TypeExpr::Optional(i) | TypeExpr::Array { elem: i, .. } => {
            collect_type_refs(i, out);
        }
        TypeExpr::Check { base, cond, .. } => {
            collect_expr_refs(cond, out);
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
        TypeExpr::Record(fields) => {
            for f in fields {
                collect_type_refs(&f.ty, out);
                if let Some(default) = &f.default {
                    collect_expr_refs(default, out);
                }
            }
        }
        TypeExpr::Fn { params, ret } => {
            for p in params {
                collect_type_refs(p, out);
            }
            if let Some(r) = ret {
                collect_type_refs(&r.ok_ty, out);
            }
        }
    }
}
