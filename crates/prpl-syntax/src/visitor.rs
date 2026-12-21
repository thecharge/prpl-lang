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

fn walk_arguments<V: AstVisitor + ?Sized>(v: &mut V, args: &[(bool, Expr)]) {
    for (_, expr) in args {
        v.visit_expr(expr);
    }
}

fn walk_record<V: AstVisitor + ?Sized>(v: &mut V, fields: &[RecordFieldInit]) {
    for field in fields {
        let (RecordFieldInit::Field { value, .. } | RecordFieldInit::Spread(value)) = field;
        v.visit_expr(value);
    }
}

fn walk_string<V: AstVisitor + ?Sized>(v: &mut V, parts: &[StrPart]) {
    for part in parts {
        if let StrPart::Interp(expr) = part {
            v.visit_expr(expr);
        }
    }
}

/// Default recursive walk for [`Expr`].
pub fn walk_expr<V: AstVisitor + ?Sized>(v: &mut V, expr: &Expr) {
    match expr {
        Expr::Str { parts, .. } => walk_string(v, parts),
        Expr::List { items, .. } => walk_arguments(v, items),
        Expr::Record { fields, .. } => walk_record(v, fields),
        Expr::Unary { expr: inner, .. }
        | Expr::As { expr: inner, .. }
        | Expr::Is { expr: inner, .. }
        | Expr::Field { value: inner, .. } => v.visit_expr(inner),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            v.visit_expr(cond);
            v.visit_expr(then_expr);
            v.visit_expr(else_expr);
        }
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
        Expr::Or { left, action, .. } => walk_or(v, left, action),
        Expr::Call { callee, args, .. } => {
            v.visit_expr(callee);
            walk_arguments(v, args);
        }
        Expr::Index { value, indices, .. } => {
            v.visit_expr(value);
            walk_index_items(v, indices);
        }
        Expr::Lambda { body, .. } => walk_lambda_body(v, body),
        Expr::For { kind, body, .. } => walk_for(v, kind, body),
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Ident { .. } => {}
    }
}

fn walk_or<V: AstVisitor + ?Sized>(v: &mut V, left: &Expr, action: &OrAction) {
    v.visit_expr(left);
    if let OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) = action {
        v.visit_expr(e);
    }
}

fn walk_lambda_body<V: AstVisitor + ?Sized>(v: &mut V, body: &LambdaBody) {
    match body {
        LambdaBody::Expr(e) => v.visit_expr(e),
        LambdaBody::Block(b) => v.visit_block(b),
    }
}

fn walk_for<V: AstVisitor + ?Sized>(v: &mut V, kind: &ForKind, body: &Block) {
    if let ForKind::Each { iter, .. } | ForKind::While(iter) = kind {
        v.visit_expr(iter);
    }
    v.visit_block(body);
}

fn walk_index_items<V: AstVisitor + ?Sized>(v: &mut V, indices: &[IndexItem]) {
    for expr in indices.iter().flat_map(IndexItem::expressions) {
        v.visit_expr(expr);
    }
}

#[test]
fn visitor_reaches_decimal_literals_in_fallbacks_lambdas_and_loops() {
    struct Decimals(Vec<String>);
    impl AstVisitor for Decimals {
        fn visit_expr(&mut self, expr: &Expr) {
            if let Some(crate::primary::Primary::Decimal(raw)) = expr.primary() {
                self.0.push(raw.to_owned());
            }
            walk_expr(self, expr);
        }
    }
    let source = "let f = x => x or 1_000.20d\nfor v in [2D] { print(3.0d) }";
    let parsed = crate::parse(source, "decimals.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let mut values = Decimals(vec![]);
    walk_program(&mut values, &parsed.program);
    assert_eq!(values.0, ["1000.20", "2", "3.0"]);
    for src in ["12days", "8D_1", "5d4"] {
        let (tokens, _) = crate::lex(src, "suffix.prpl");
        assert_eq!(tokens[0].kind, crate::SyntaxKind::IntLit);
    }
}
