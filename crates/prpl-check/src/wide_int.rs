//! Static range checking for wide integer literals (> 64-bit signed, up to 512 bits).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    Block, ElseBranch, Expr, FnDecl, ForKind, Item, OrAction, Pattern, Program, Stmt, TypeDecl,
};
use prpl_syntax::bitwise::IntFormat;
use prpl_syntax::origins::Sources;
use std::collections::BTreeMap;

/// Validate every wide integer literal against its expected fixed-width integer type.
pub(crate) fn check_program(program: &Program, sources: Sources<'_>) -> Vec<Diagnostic> {
    let mut checker = WideIntChecker::new(program, sources);
    checker.run(program);
    checker.diags
}

struct WideIntChecker<'a> {
    sources: Sources<'a>,
    file: &'a str,
    decls: BTreeMap<&'a str, &'a TypeDecl>,
    fn_sigs: BTreeMap<&'a str, (Vec<Option<IntFormat>>, Option<IntFormat>)>,
    scopes: Vec<BTreeMap<String, IntFormat>>,
    current_ret: Option<IntFormat>,
    diags: Vec<Diagnostic>,
}

impl<'a> WideIntChecker<'a> {
    fn new(program: &'a Program, sources: Sources<'a>) -> Self {
        let mut decls = BTreeMap::new();
        for item in &program.items {
            if let Item::TypeDecl(td) = unwrap_export(item) {
                decls.insert(td.name.as_str(), td);
            }
        }
        let mut fn_sigs = BTreeMap::new();
        for item in &program.items {
            if let Item::FnDecl(fd) = unwrap_export(item) {
                let params = fd
                    .params
                    .iter()
                    .map(|p| IntFormat::declared(&p.ty, |n| decls.get(n).copied()))
                    .collect();
                let ret = IntFormat::result(fd, |n| decls.get(n).copied());
                fn_sigs.insert(fd.name.as_str(), (params, ret));
            }
        }
        Self {
            file: sources.entry,
            sources,
            decls,
            fn_sigs,
            scopes: vec![BTreeMap::new()],
            current_ret: None,
            diags: Vec::new(),
        }
    }

    fn declared(&self, ty: &prpl_syntax::ast::TypeExpr) -> Option<IntFormat> {
        IntFormat::declared(ty, |n| self.decls.get(n).copied())
    }

    fn lookup_var(&self, name: &str) -> Option<IntFormat> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
    }

    fn run(&mut self, program: &'a Program) {
        for (item, file) in self.sources.items(program) {
            self.file = file;
            match unwrap_export(item) {
                Item::FnDecl(fd) => self.check_fn(fd),
                Item::Stmt(stmt) => self.check_stmt(stmt),
                Item::TestDecl(td) => self.check_block(&td.body),
                Item::ProveDecl(pd) => self.check_block(&pd.body),
                _ => {}
            }
        }
    }

    fn check_fn(&mut self, fd: &'a FnDecl) {
        let saved_ret = self.current_ret;
        self.current_ret = IntFormat::result(fd, |n| self.decls.get(n).copied());
        let mut scope = BTreeMap::new();
        for param in &fd.params {
            if let (Pattern::Ident(name), Some(fmt)) = (&param.pat, self.declared(&param.ty)) {
                scope.insert(name.clone(), fmt);
            }
        }
        self.scopes.push(scope);
        self.check_block(&fd.body);
        self.scopes.pop();
        self.current_ret = saved_ret;
    }

    fn check_block(&mut self, block: &Block) {
        self.scopes.push(BTreeMap::new());
        for stmt in &block.stmts {
            self.check_stmt(stmt);
        }
        self.scopes.pop();
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let { pat, ty, value, .. } => {
                let fmt = ty.as_ref().and_then(|t| self.declared(t));
                self.check_expr(value, fmt);
                if let (Pattern::Ident(name), Some(fmt)) = (pat, fmt)
                    && let Some(scope) = self.scopes.last_mut()
                {
                    scope.insert(name.clone(), fmt);
                }
            }
            Stmt::Assign { target, value, .. } => {
                let fmt = match target {
                    Expr::Ident { name, .. } => self.lookup_var(name),
                    _ => None,
                };
                self.check_expr(target, None);
                self.check_expr(value, fmt);
            }
            Stmt::Return { value: Some(v), .. } => self.check_expr(v, self.current_ret),
            Stmt::Yield { value, .. } | Stmt::Expr { expr: value, .. } => {
                self.check_expr(value, None);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                self.check_expr(cond, None);
                self.check_block(then_block);
                if let Some(branch) = else_branch {
                    match branch {
                        ElseBranch::Block(b) => self.check_block(b),
                        ElseBranch::ElseIf(s) => self.check_stmt(s),
                    }
                }
            }
            Stmt::Defer { expr, .. } => self.check_expr(expr, None),
            Stmt::Exit {
                message: Some(e), ..
            } => self.check_expr(e, None),
            Stmt::Return { value: None, .. }
            | Stmt::Exit { message: None, .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }

    fn check_for(&mut self, kind: &ForKind, body: &Block) {
        match kind {
            ForKind::Each { iter, .. } | ForKind::While(iter) => self.check_expr(iter, None),
            ForKind::Forever => {}
        }
        self.check_block(body);
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<IntFormat>) {
        if let Some((limbs, negative, line)) = IntFormat::wide_literal(expr) {
            self.validate_wide_literal(limbs, negative, expected, line);
            return;
        }
        match expr {
            Expr::WideInt { line, .. } => {
                self.diags
                    .push(prpl_diag::range::integer_literal_overflow(self.file, *line));
            }
            Expr::Unary { expr: inner, .. } => self.check_expr(inner, expected),
            Expr::Binary { left, right, .. } => self.check_binary(left, right, expected),
            Expr::As {
                expr: inner, ty, ..
            } => self.check_expr(inner, self.declared(ty)),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.check_expr(cond, None);
                self.check_expr(then_expr, expected);
                self.check_expr(else_expr, expected);
            }
            Expr::Call { callee, args, .. } => self.check_call(callee, args),
            _ => self.check_expr_children(expr),
        }
    }

    fn validate_wide_literal(
        &mut self,
        limbs: [u64; 8],
        negative: bool,
        expected: Option<IntFormat>,
        line: usize,
    ) {
        let Some(fmt) = expected else {
            self.diags
                .push(prpl_diag::range::integer_literal_overflow(self.file, line));
            return;
        };
        if !fmt.fits_wide(limbs, negative) {
            self.diags.push(prpl_diag::range::wide_literal_out_of_range(
                self.file,
                line,
                fmt.type_name(),
            ));
        }
    }

    fn check_binary(&mut self, left: &Expr, right: &Expr, expected: Option<IntFormat>) {
        let inferred = expected
            .or_else(|| self.expr_format(left))
            .or_else(|| self.expr_format(right));
        self.check_expr(left, inferred);
        self.check_expr(right, inferred);
    }

    fn expr_format(&self, expr: &Expr) -> Option<IntFormat> {
        match expr {
            Expr::Ident { name, .. } => self.lookup_var(name),
            Expr::As { ty, .. } => self.declared(ty),
            Expr::Call { callee, .. } => {
                let Expr::Ident { name, .. } = callee.as_ref() else {
                    return None;
                };
                self.fn_sigs.get(name.as_str()).and_then(|(_, ret)| *ret)
            }
            _ => None,
        }
    }

    fn check_call(&mut self, callee: &Expr, args: &[(bool, Expr)]) {
        self.check_expr(callee, None);
        let param_fmts: Option<Vec<Option<IntFormat>>> = match callee {
            Expr::Ident { name, .. } => self.fn_sigs.get(name.as_str()).map(|(p, _)| p.clone()),
            _ => None,
        };
        for (idx, (_, arg)) in args.iter().enumerate() {
            let fmt = param_fmts
                .as_ref()
                .and_then(|p| p.get(idx).copied().flatten());
            self.check_expr(arg, fmt);
        }
    }

    fn check_expr_children(&mut self, expr: &Expr) {
        match expr {
            Expr::List { .. } | Expr::Record { .. } | Expr::Str { .. } => {
                self.check_literal_children(expr);
            }
            Expr::Range { start, end, .. }
            | Expr::Pipe {
                left: start,
                right: end,
                ..
            } => {
                self.check_expr(start, None);
                self.check_expr(end, None);
            }
            Expr::Or { left, action, .. } => self.check_or_children(left, action),
            Expr::Is { expr: inner, .. } | Expr::Field { value: inner, .. } => {
                self.check_expr(inner, None);
            }
            Expr::Index { value, indices, .. } => {
                self.check_expr(value, None);
                for idx in indices {
                    self.check_index_item(idx);
                }
            }
            Expr::Lambda { body, .. } => match body {
                prpl_syntax::ast::LambdaBody::Expr(e) => self.check_expr(e, None),
                prpl_syntax::ast::LambdaBody::Block(b) => self.check_block(b),
            },
            Expr::For { kind, body, .. } => self.check_for(kind, body),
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
            | Expr::As { .. }
            | Expr::Call { .. } => {}
        }
    }

    fn check_literal_children(&mut self, expr: &Expr) {
        match expr {
            Expr::List { items, .. } => {
                for (_, item) in items {
                    self.check_expr(item, None);
                }
            }
            Expr::Record { fields, .. } => {
                for field in fields {
                    match field {
                        prpl_syntax::ast::RecordFieldInit::Spread(e)
                        | prpl_syntax::ast::RecordFieldInit::Field { value: e, .. } => {
                            self.check_expr(e, None);
                        }
                    }
                }
            }
            Expr::Str { parts, .. } => {
                for part in parts {
                    if let prpl_syntax::ast::StrPart::Interp(e) = part {
                        self.check_expr(e, None);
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

    fn check_or_children(&mut self, left: &Expr, action: &OrAction) {
        self.check_expr(left, None);
        if let OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) = action {
            self.check_expr(e, None);
        }
    }

    fn check_index_item(&mut self, item: &prpl_syntax::ast::IndexItem) {
        for expr in item.expressions() {
            self.check_expr(expr, None);
        }
    }
}

fn unwrap_export(item: &Item) -> &Item {
    match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    }
}
