//! Read-only and mutable AST visitors cover the same expressions in the same order.
//! Keeping one match per enum makes new variants a compile error in both passes.

macro_rules! visitor {
    ($visitor:ident, $($borrow:ident)?) => {
        use crate::ast::{
            Block, ElseBranch, Expr, FnDecl, ForKind, IndexItem, Item, LambdaBody, OrAction, Program,
            RecordFieldInit, Stmt, StrPart,
        };

        /// Override the hooks needed for this pass. Delegate to the matching walker to descend.
        pub trait $visitor {
            /// Visit a top-level item.
            fn visit_item(&mut self, item: &$($borrow)? Item) {
                walk_item(self, item);
            }

            /// Visit a statement block.
            fn visit_block(&mut self, block: &$($borrow)? Block) {
                walk_block(self, block);
            }

            /// Visit one statement.
            fn visit_stmt(&mut self, stmt: &$($borrow)? Stmt) {
                walk_stmt(self, stmt);
            }

            /// Visit one expression.
            fn visit_expr(&mut self, expr: &$($borrow)? Expr) {
                walk_expr(self, expr);
            }
        }

        /// Walk every item in a parsed [`Program`].
        pub fn walk_program<V: $visitor + ?Sized>(v: &mut V, prog: &$($borrow)? Program) {
            for item in &$($borrow)? prog.items {
                v.visit_item(item);
            }
        }

        /// Default recursive walk for [`Item`].
        pub fn walk_item<V: $visitor + ?Sized>(v: &mut V, item: &$($borrow)? Item) {
            match item {
                Item::Export { item: inner, .. } => v.visit_item(inner),
                Item::FnDecl(fd) => walk_fn(v,fd),
                Item::TestDecl(td) => {
                    if let Some((_, iter)) = &$($borrow)? td.for_each {
                        v.visit_expr(iter);
                    }
                    v.visit_block(&$($borrow)? td.body);
                }
                Item::ProveDecl(pd) => v.visit_block(&$($borrow)? pd.body),
                Item::Stmt(s) => v.visit_stmt(s),
                Item::Use { .. } | Item::TypeDecl(_) | Item::EnumDecl(_) | Item::ExternDecl(_) => {}
            }
        }

        fn walk_fn<V: $visitor + ?Sized>(v: &mut V, fd: &$($borrow)? FnDecl) {
            for p in &$($borrow)? fd.params {
                if let Some(d) = &$($borrow)? p.default {
                    v.visit_expr(d);
                }
            }
            v.visit_block(&$($borrow)? fd.body);
        }

        /// Default recursive walk for [`Block`].
        pub fn walk_block<V: $visitor + ?Sized>(v: &mut V, block: &$($borrow)? Block) {
            for stmt in &$($borrow)? block.stmts {
                v.visit_stmt(stmt);
            }
        }

        /// Default recursive walk for [`Stmt`].
        pub fn walk_stmt<V: $visitor + ?Sized>(v: &mut V, stmt: &$($borrow)? Stmt) {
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

        fn walk_arguments<V: $visitor + ?Sized>(v: &mut V, args: &$($borrow)? [(bool, Expr)]) {
            for (_, expr) in args {
                v.visit_expr(expr);
            }
        }

        fn walk_record<V: $visitor + ?Sized>(v: &mut V, fields: &$($borrow)? [RecordFieldInit]) {
            for field in fields {
                let (RecordFieldInit::Field { value, .. } | RecordFieldInit::Spread(value)) = field;
                v.visit_expr(value);
            }
        }

        fn walk_string<V: $visitor + ?Sized>(v: &mut V, parts: &$($borrow)? [StrPart]) {
            for part in parts {
                if let StrPart::Interp(expr) = part {
                    v.visit_expr(expr);
                }
            }
        }

        /// Default recursive walk for [`Expr`].
        pub fn walk_expr<V: $visitor + ?Sized>(v: &mut V, expr: &$($borrow)? Expr) {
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
                | Expr::WideInt { .. }
                | Expr::Float { .. }
                | Expr::Decimal { .. }
                | Expr::Bool { .. }
                | Expr::Null { .. }
                | Expr::Ident { .. } => {}
            }
        }

        fn walk_or<V: $visitor + ?Sized>(v: &mut V, left: &$($borrow)? Expr, action: &$($borrow)? OrAction) {
            v.visit_expr(left);
            if let OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) = action {
                v.visit_expr(e);
            }
        }

        fn walk_lambda_body<V: $visitor + ?Sized>(v: &mut V, body: &$($borrow)? LambdaBody) {
            match body {
                LambdaBody::Expr(e) => v.visit_expr(e),
                LambdaBody::Block(b) => v.visit_block(b),
            }
        }

        fn walk_for<V: $visitor + ?Sized>(v: &mut V, kind: &$($borrow)? ForKind, body: &$($borrow)? Block) {
            if let ForKind::Each { iter, .. } | ForKind::While(iter) = kind {
                v.visit_expr(iter);
            }
            v.visit_block(body);
        }

        fn walk_index_items<V: $visitor + ?Sized>(v: &mut V, indices: &$($borrow)? [IndexItem]) {
            for index in indices {
                match index {
                    IndexItem::Single(expr) => v.visit_expr(expr),
                    IndexItem::Slice { start, end, step, .. } => {
                        for expr in [start, end, step].into_iter().flatten() {
                            v.visit_expr(expr);
                        }
                    }
                }
            }
        }
    };
}

visitor!(AstVisitor,);

/// Rewriting hooks for compiler passes working on an owned syntax tree.
pub mod rewrite {
    visitor!(AstVisitorMut, mut);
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
