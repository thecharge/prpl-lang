use crate::Ty;
use crate::checker::{
    Checker, assign_root_name, block_always_returns, block_ends_with_is_chain, block_has_yield,
    expr_allocates_heap, types_compatible,
};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{AssignOp, Block, ElseBranch, Expr, FnDecl, ForKind, Item, Program, Stmt};

impl Checker<'_> {
    pub(crate) fn check_items(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::FnDecl(fd) => self.check_fn(fd),
                Item::Export { item, .. } => {
                    if let Item::FnDecl(fd) = item.as_ref() {
                        self.check_fn(fd);
                    }
                }
                Item::TestDecl(td) => {
                    let is_unit = !td
                        .decorators
                        .iter()
                        .any(|d| matches!(d.name.as_str(), "integration" | "e2e"));
                    if is_unit {
                        self.check_unit_test_tier(&td.body, &td.name);
                    }
                    self.push_scope();
                    self.check_block(&td.body);
                    self.pop_scope();
                }
                Item::Stmt(stmt) => self.check_stmt(stmt),
                _ => {}
            }
        }
    }

    fn check_fn(&mut self, fd: &FnDecl) {
        let is_yield_gen = fd.ret.as_ref().is_some_and(|r| r.is_yield);
        let prev_gen = self.in_generator;
        self.in_generator = is_yield_gen;
        let ret_ty = fd
            .ret
            .as_ref()
            .map_or(Ty::Void, |r| self.resolve_type(&r.ok_ty));
        let expected = if fd.ret.as_ref().is_some_and(|r| r.err_ty.is_some()) {
            Ty::Result(Box::new(ret_ty.clone()))
        } else {
            ret_ty.clone()
        };
        let prev_ret = self.current_ret.replace(expected);
        self.push_scope();
        for param in &fd.params {
            let ty = self.resolve_type(&param.ty);
            self.bind_pattern(&param.pat, ty, param.is_mut, param.line);
        }
        self.check_block(&fd.body);
        if !is_yield_gen
            && ret_ty != Ty::Void
            && !block_always_returns(&fd.body)
            && !block_ends_with_is_chain(&fd.body)
        {
            self.result.diags.push(Diagnostic::error(
                "E007",
                self.file,
                fd.line,
                format!("function '{}' can end without return", fd.name),
                "Every path in a typed function must return a value.",
                "Add a return statement at the end of the function.",
            ));
        }
        self.pop_scope();
        self.current_ret = prev_ret;
        self.in_generator = prev_gen;
    }

    pub(crate) fn check_block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.check_stmt(stmt);
            // Flow narrowing after early-returning `if x is Error/null { return ... }`
            if let Stmt::If {
                cond: Expr::Is { expr, .. },
                then_block,
                ..
            } = stmt
                && block_always_returns(then_block)
                && let Expr::Ident { name, line } = expr.as_ref()
                && let Some(binding) = self.lookup(name).cloned()
                && let Ty::Result(ok) = binding.ty
            {
                self.bind(name, *ok, binding.is_mut, *line);
            }
        }
    }

    pub(crate) fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let {
                is_mut,
                pat,
                ty,
                value,
                line,
                ..
            } => {
                if let Some(annotation) = ty {
                    self.check_literal_refinements(value, annotation);
                }
                let val_ty = self.check_expr(value);
                let final_ty = ty.as_ref().map_or(val_ty, |t| self.resolve_type(t));
                self.bind_pattern(pat, final_ty, *is_mut, *line);
            }
            Stmt::Assign {
                target,
                value,
                line,
                op,
            } => self.check_assign(target, *op, value, *line),
            Stmt::If {
                cond,
                then_block,
                else_branch,
                line,
            } => self.check_if(cond, then_block, else_branch.as_ref(), *line),
            Stmt::Return { value, line } => self.check_return(value.as_ref(), *line),
            Stmt::Expr {
                expr: Expr::For { kind, body, .. },
                ..
            } => {
                let _ = self.check_for(kind, body, false);
            }
            Stmt::Expr { expr, .. } | Stmt::Defer { expr, .. } => {
                let _ = self.check_expr(expr);
            }
            Stmt::Yield { value, line } => {
                if !self.in_generator && self.value_loop_depth == 0 {
                    self.result.diags.push(Diagnostic::error(
                        "E032",
                        self.file,
                        *line,
                        "yield has no place to go",
                        "yield works in a generator or in a for loop used as a value.",
                        "Use the loop as a value: let xs = for ...",
                    ));
                }
                let _ = self.check_expr(value);
            }
            Stmt::Exit { message, .. } => {
                if let Some(m) = message {
                    let _ = self.check_expr(m);
                }
            }
            Stmt::Skip { line } => self.check_loop_control("skip", *line),
            Stmt::Stop { line } => self.check_loop_control("stop", *line),
        }
    }

    fn check_loop_control(&mut self, kw: &str, line: usize) {
        if self.loop_depth == 0 {
            self.result.diags.push(Diagnostic::error(
                "E031",
                self.file,
                line,
                format!("{kw} is outside a loop"),
                format!("{kw} only works inside for."),
                "Remove it, or use return.",
            ));
        }
    }

    fn check_assign(&mut self, target: &Expr, op: AssignOp, value: &Expr, line: usize) {
        if let Some(root_name) = assign_root_name(target)
            && let Some(binding) = self.lookup(root_name).cloned()
        {
            if self.lambda_depth > binding.lambda_depth {
                self.result.diags.push(Diagnostic::error(
                    "E003",
                    self.file,
                    line,
                    format!("{root_name} cannot change inside a short function"),
                    "A short function copies the values it uses.",
                    "Return the new value instead of changing it.",
                ));
            } else if !binding.is_mut {
                let diag = Diagnostic::error(
                    "E003",
                    self.file,
                    line,
                    format!("{root_name} cannot change"),
                    format!("You made {root_name} with let. A let value stays the same."),
                    format!("on line {}, write let mut {root_name}", binding.decl_line),
                )
                .with_patch(
                    binding.decl_line,
                    format!("let {root_name}"),
                    format!("let mut {root_name}"),
                );
                self.result.diags.push(diag);
            } else if self.loop_depth > binding.loop_depth && expr_allocates_heap(value) {
                self.result.diags.push(Diagnostic::warning(
                    "W003",
                    self.file,
                    line,
                    format!("each round of this loop keeps a new value of {root_name} in memory"),
                    "A loop assigning a new record, list, or text to an outer let mut keeps older copies alive.",
                    "Update fields in place or limit memory with mem.limit.",
                ));
            }
        }
        if let Some(bin) = crate::checker::assign_op_to_binop(op) {
            self.check_binary(bin, target, value, line);
        } else {
            self.check_expr(target);
            self.check_expr(value);
        }
    }

    fn check_if(
        &mut self,
        cond: &Expr,
        then_block: &Block,
        else_branch: Option<&ElseBranch>,
        line: usize,
    ) {
        let cond_ty = self.check_expr(cond);
        if cond_ty != Ty::Bool && cond_ty != Ty::Unknown {
            self.result.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "if condition must be bool",
                "PRPL requires an explicit true or false condition.",
                "Write a comparison like x > 0.",
            ));
        }
        self.push_scope();
        self.bind_is_cond(cond, line);
        self.check_block(then_block);
        self.pop_scope();
        if let Some(eb) = else_branch {
            match eb {
                ElseBranch::ElseIf(inner) => self.check_stmt(inner),
                ElseBranch::Block(blk) => {
                    self.push_scope();
                    self.check_block(blk);
                    self.pop_scope();
                }
            }
        }
    }

    fn check_return(&mut self, value: Option<&Expr>, line: usize) {
        let got = value.map_or(Ty::Void, |e| self.check_expr(e));
        if let Some(expected) = &self.current_ret
            && !types_compatible(&got, expected)
        {
            self.result.diags.push(Diagnostic::error(
                "E005",
                self.file,
                line,
                "return value has wrong type",
                "The returned value does not match the function return type.",
                "Return a value of the declared type.",
            ));
        }
    }

    pub(crate) fn check_for(&mut self, kind: &ForKind, body: &Block, as_value: bool) -> Ty {
        self.push_scope();
        self.loop_depth += 1;
        if as_value {
            self.value_loop_depth += 1;
        }
        match kind {
            ForKind::Each { pat, iter, .. } => {
                let iter_ty = self.check_expr(iter);
                let elem_ty = match iter_ty {
                    Ty::List(inner) => *inner,
                    Ty::Text => Ty::Text,
                    _ => Ty::Unknown,
                };
                self.bind_pattern(pat, elem_ty, false, body.line);
            }
            ForKind::While(cond) => {
                let _ = self.check_expr(cond);
            }
            ForKind::Forever => {}
        }
        self.check_block(body);
        if as_value {
            self.value_loop_depth -= 1;
        }
        self.loop_depth -= 1;
        self.pop_scope();
        if block_has_yield(body) {
            Ty::List(Box::new(Ty::Unknown))
        } else {
            Ty::Void
        }
    }
}
