//! Reusable read-only AST visitor (`AstVisitor`) traversing every PRPL item,
//! statement, expression, `else if`, lambda, and comprehension cleanly without cloning.

use crate::ast::{
    Block, ElseBranch, Expr, ForKind, IndexItem, Item, LambdaBody, OrAction, Program,
    RecordFieldInit, Stmt, StrPart,
};

/// Read-only AST visitor trait; override only the hooks you care about.
pub trait AstVisitor {
    /// Visit a top-level item.
    fn visit_item(&mut self, item: &Item) {
        walk_item(self, item);
    }

    /// Visit a statement block.
    fn visit_block(&mut self, block: &Block) {
        walk_block(self, block);
    }

    /// Visit one statement.
    fn visit_stmt(&mut self, stmt: &Stmt) {
        walk_stmt(self, stmt);
    }

    /// Visit one expression.
    fn visit_expr(&mut self, expr: &Expr) {
        walk_expr(self, expr);
    }
}

/// Walk every item in a parsed [`Program`].
pub fn walk_program<V: AstVisitor + ?Sized>(v: &mut V, prog: &Program) {
    for item in &prog.items {
        v.visit_item(item);
    }
}

/// Default recursive walk for [`Item`].
pub fn walk_item<V: AstVisitor + ?Sized>(v: &mut V, item: &Item) {
    match item {
        Item::Export { item: inner, .. } => v.visit_item(inner),
        Item::FnDecl(fd) => {
            for p in &fd.params {
                if let Some(d) = &p.default {
                    v.visit_expr(d);
                }
            }
            v.visit_block(&fd.body);
        }
        Item::TestDecl(td) => {
            if let Some((_, iter)) = &td.for_each {
                v.visit_expr(iter);
            }
            v.visit_block(&td.body);
        }
        Item::ProveDecl(pd) => v.visit_block(&pd.body),
        Item::Stmt(s) => v.visit_stmt(s),
        Item::Use { .. } | Item::TypeDecl(_) | Item::EnumDecl(_) | Item::ExternDecl(_) => {}
    }
}

/// Default recursive walk for [`Block`].
pub fn walk_block<V: AstVisitor + ?Sized>(v: &mut V, block: &Block) {
    for stmt in &block.stmts {
        v.visit_stmt(stmt);
    }
}

/// Default recursive walk for [`Stmt`].
pub fn walk_stmt<V: AstVisitor + ?Sized>(v: &mut V, stmt: &Stmt) {
    match stmt {
        Stmt::Let { value, .. }
        | Stmt::Yield { value, .. }
        | Stmt::Expr { expr: value, .. }
        | Stmt::Defer { expr: value, .. } => v.visit_expr(value),
        Stmt::Assign { target, value, .. } => {
            v.visit_expr(target);
            v.visit_expr(value);
        }
        Stmt::Return { value: Some(e), .. }
        | Stmt::Exit {
            message: Some(e), ..
        } => {
            v.visit_expr(e);
        }
        Stmt::Return { value: None, .. }
        | Stmt::Exit { message: None, .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. } => {}
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            v.visit_expr(cond);
            v.visit_block(then_block);
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::Block(b) => v.visit_block(b),
                    ElseBranch::ElseIf(elif) => v.visit_stmt(elif),
                }
            }
        }
    }
}

/// Default recursive walk for [`Expr`].
pub fn walk_expr<V: AstVisitor + ?Sized>(v: &mut V, expr: &Expr) {
    match expr {
        Expr::Str { parts, .. } => {
            for p in parts {
                if let StrPart::Interp(e) = p {
                    v.visit_expr(e);
                }
            }
        }
        Expr::List { items, .. } => {
            for (_, it) in items {
                v.visit_expr(it);
            }
        }
        Expr::Record { fields, .. } => {
            for f in fields {
                match f {
                    RecordFieldInit::Field { value, .. } | RecordFieldInit::Spread(value) => {
                        v.visit_expr(value);
                    }
                }
            }
        }
        Expr::Unary { expr: inner, .. }
        | Expr::As { expr: inner, .. }
        | Expr::Is { expr: inner, .. }
        | Expr::Field { value: inner, .. } => v.visit_expr(inner),
        Expr::Binary { left, right, .. }
        | Expr::Pipe { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => {
            v.visit_expr(left);
            v.visit_expr(right);
        }
        Expr::Or { left, action, .. } => {
            v.visit_expr(left);
            match action {
                OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) => {
                    v.visit_expr(e);
                }
                OrAction::Return(None) | OrAction::Exit(None) | OrAction::Skip | OrAction::Stop => {
                }
            }
        }
        Expr::Call { callee, args, .. } => {
            v.visit_expr(callee);
            for (_, a) in args {
                v.visit_expr(a);
            }
        }
        Expr::Index { value, indices, .. } => {
            v.visit_expr(value);
            walk_index_items(v, indices);
        }
        Expr::Lambda { body, .. } => match body {
            LambdaBody::Expr(e) => v.visit_expr(e),
            LambdaBody::Block(b) => v.visit_block(b),
        },
        Expr::For { kind, body, .. } => {
            match kind {
                ForKind::Each { iter, .. } | ForKind::While(iter) => v.visit_expr(iter),
                ForKind::Forever => {}
            }
            v.visit_block(body);
        }
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Ident { .. } => {}
    }
}

fn walk_index_items<V: AstVisitor + ?Sized>(v: &mut V, indices: &[IndexItem]) {
    for idx in indices {
        match idx {
            IndexItem::Single(e) => v.visit_expr(e),
            IndexItem::Slice {
                start, end, step, ..
            } => {
                if let Some(s) = start {
                    v.visit_expr(s);
                }
                if let Some(e) = end {
                    v.visit_expr(e);
                }
                if let Some(st) = step {
                    v.visit_expr(st);
                }
            }
        }
    }
}
