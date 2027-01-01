//! Visit type uses in executable code so every engine sees the same specialization.
use crate::ast::{
    Block, ElseBranch, Expr, ForKind, IndexItem, Item, LambdaBody, OrAction, Param,
    RecordFieldInit, RetType, Stmt, StrPart, TypeExpr,
};

pub(crate) struct Annotations<F, G>(pub F, pub G);

impl<F: FnMut(&mut TypeExpr), G: FnMut(&mut Expr)> Annotations<F, G> {
    pub fn item(&mut self, item: &mut Item) {
        match item {
            Item::Export { item, .. } => self.item(item),
            Item::TypeDecl(td) if td.tparams.is_empty() => (self.0)(&mut td.ty),
            Item::TypeDecl(_) | Item::Use { .. } => {}
            Item::Stmt(s) => self.stmt(s),
            Item::FnDecl(fd) => {
                self.signature(&mut fd.params, fd.ret.as_mut());
                self.block(&mut fd.body);
            }
            Item::ExternDecl(fd) => self.signature(&mut fd.params, fd.ret.as_mut()),
            Item::TestDecl(td) => {
                if let Some((_, iter)) = &mut td.for_each {
                    self.expr(iter);
                }
                self.block(&mut td.body);
            }
            Item::ProveDecl(pd) => self.block(&mut pd.body),
            Item::EnumDecl(ed) => {
                for ty in ed.variants.iter_mut().flat_map(|v| &mut v.fields) {
                    (self.0)(ty);
                }
            }
        }
    }

    fn signature(&mut self, params: &mut [Param], ret: Option<&mut RetType>) {
        for p in params {
            (self.0)(&mut p.ty);
            if let Some(e) = &mut p.default {
                self.expr(e);
            }
        }
        if let Some(r) = ret {
            (self.0)(&mut r.ok_ty);
            if let Some(e) = &mut r.err_ty {
                (self.0)(e);
            }
        }
    }

    fn block(&mut self, block: &mut Block) {
        for stmt in &mut block.stmts {
            self.stmt(stmt);
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match s {
            Stmt::Let { ty, value, .. } => {
                if let Some(t) = ty {
                    (self.0)(t);
                }
                self.expr(value);
            }
            Stmt::Assign { target, value, .. } => {
                self.expr(target);
                self.expr(value);
            }
            Stmt::Yield { value, .. }
            | Stmt::Defer { expr: value, .. }
            | Stmt::Expr { expr: value, .. }
            | Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Exit {
                message: Some(value),
                ..
            } => self.expr(value),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.expr(cond);
                self.block(then_block);
                match else_branch {
                    Some(ElseBranch::Block(b)) => self.block(b),
                    Some(ElseBranch::ElseIf(s)) => self.stmt(s),
                    None => {}
                }
            }
            Stmt::Return { value: None, .. }
            | Stmt::Exit { message: None, .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        match &mut *e {
            Expr::As { expr, ty, .. } => {
                (self.0)(ty);
                self.expr(expr);
            }
            Expr::Unary { expr, .. } | Expr::Is { expr, .. } | Expr::Field { value: expr, .. } => {
                self.expr(expr);
            }
            Expr::Binary { left, right, .. }
            | Expr::Pipe { left, right, .. }
            | Expr::Range {
                start: left,
                end: right,
                ..
            } => {
                self.expr(left);
                self.expr(right);
            }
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
                if let OrAction::Default(v) | OrAction::Return(Some(v)) | OrAction::Exit(Some(v)) =
                    action
                {
                    self.expr(v);
                }
            }
            Expr::For { kind, body, .. } => {
                if let ForKind::Each { iter, .. } | ForKind::While(iter) = kind {
                    self.expr(iter);
                }
                self.block(body);
            }
            Expr::Lambda { params, body, .. } => {
                for t in params.iter_mut().filter_map(|(_, ty)| ty.as_mut()) {
                    (self.0)(t);
                }
                match body {
                    LambdaBody::Expr(value) => self.expr(value),
                    LambdaBody::Block(b) => self.block(b),
                }
            }
            other => self.children(other),
        }
        (self.1)(e);
    }

    fn children(&mut self, e: &mut Expr) {
        match e {
            Expr::Index { value, indices, .. } => {
                self.expr(value);
                for i in indices {
                    match i {
                        IndexItem::Single(x) => self.expr(x),
                        IndexItem::Slice {
                            start, end, step, ..
                        } => {
                            for x in [start, end, step].into_iter().flatten() {
                                self.expr(x);
                            }
                        }
                    }
                }
            }
            Expr::List { items, .. } => {
                for (_, v) in items {
                    self.expr(v);
                }
            }
            Expr::Call { callee, args, .. } => {
                self.expr(callee);
                for (_, v) in args {
                    self.expr(v);
                }
            }
            Expr::Record { fields, .. } => {
                for entry in fields {
                    let (RecordFieldInit::Field { value, .. } | RecordFieldInit::Spread(value)) =
                        entry;
                    self.expr(value);
                }
            }
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let StrPart::Interp(x) = part {
                        self.expr(x);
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
            | Expr::Field { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
    }
}
