use crate::Ty;
use crate::checker::{
    Checker, assign_root_name, block_always_returns, block_has_yield, expr_allocates_heap,
    types_compatible,
};
use prpl_syntax::ast::{AssignOp, Block, ElseBranch, Expr, FnDecl, ForKind, Item, Program, Stmt};

impl Checker<'_> {
    pub(crate) fn check_items(&mut self, program: &Program) {
        // Pass 1: top-level statements (`let` constants) so sibling files can reference them.
        for (item, file) in self.sources.items(program) {
            self.file = file;
            match item {
                Item::Stmt(stmt) => self.check_stmt(stmt),
                Item::Export { item, .. } => {
                    if let Item::Stmt(stmt) = item.as_ref() {
                        self.check_stmt(stmt);
                    }
                }
                _ => {}
            }
        }
        // Pass 2: functions and tests with all top-level bindings in scope.
        for (item, file) in self.sources.items(program) {
            self.file = file;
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
                    if let Some((pattern, rows)) = &td.for_each {
                        self.bind_iteration(pattern, rows, td.body.line);
                    }
                    self.check_block(&td.body);
                    self.pop_scope();
                }
                _ => {}
            }
        }
    }

    fn check_duplicate_local(&mut self, pat: &prpl_syntax::ast::Pattern, line: usize) {
        let Some(current) = self.local_lets.last_mut() else {
            return;
        };
        let mut names = Vec::new();
        prpl_syntax::bindings::collect_pattern_names(pat, &mut names);
        for name in names {
            if let Some(&first_line) = current.get(&name) {
                self.result
                    .diags
                    .push(prpl_diag::soundness::repeated_binding(
                        self.file, line, &name, first_line,
                    ));
            } else {
                current.insert(name, line);
            }
        }
    }

    pub(crate) fn check_parameter_names<'p>(
        &mut self,
        params: impl Iterator<Item = (&'p prpl_syntax::ast::Pattern, usize)>,
    ) {
        let mut first = std::collections::BTreeMap::new();
        let mut names = Vec::new();
        for (pat, line) in params {
            prpl_syntax::bindings::collect_pattern_names(pat, &mut names);
            for name in names.drain(..) {
                let first_line = first.entry(name.clone());
                match first_line {
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        slot.insert(line);
                    }
                    std::collections::btree_map::Entry::Occupied(slot) => {
                        self.result
                            .diags
                            .push(prpl_diag::soundness::repeated_binding(
                                self.file,
                                line,
                                &name,
                                *slot.get(),
                            ));
                    }
                }
            }
        }
    }

    fn check_fn(&mut self, fd: &FnDecl) {
        self.check_parameter_names(fd.params.iter().map(|p| (&p.pat, p.line)));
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
            if let Some(default) = &param.default {
                self.check_expr(default);
            }
            let ty = self.resolve_type(&param.ty);
            self.bind_pattern(&param.pat, ty, param.is_mut, param.line);
        }
        self.check_block(&fd.body);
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
                && let Expr::Ident { name, line, .. } = expr.as_ref()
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
                self.check_duplicate_local(pat, *line);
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
                    self.result
                        .diags
                        .push(prpl_diag::statements::misplaced_yield(self.file, *line));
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
            self.result
                .diags
                .push(prpl_diag::statements::outside_loop(self.file, line, kw));
        }
    }

    fn check_assign(&mut self, target: &Expr, op: AssignOp, value: &Expr, line: usize) {
        let Some(root_name) = assign_root_name(target) else {
            self.result
                .diags
                .push(prpl_diag::statements::invalid_assignment_target(
                    self.file, line,
                ));
            self.check_expr(value);
            return;
        };
        if let Some(binding) = self.lookup(root_name).cloned() {
            if self.lambda_depth > binding.lambda_depth {
                self.result
                    .diags
                    .push(prpl_diag::statements::short_function_mutation(
                        self.file, line, root_name,
                    ));
            } else if !binding.is_mut {
                let diag = prpl_diag::statements::immutable_binding(
                    self.file,
                    line,
                    root_name,
                    binding.decl_line,
                );
                self.result.diags.push(diag);
            } else if self.loop_depth > binding.loop_depth && expr_allocates_heap(value) {
                self.result
                    .diags
                    .push(prpl_diag::statements::loop_allocation(
                        self.file, line, root_name,
                    ));
            }
        }
        if let Some(bin) = op.binary() {
            self.check_binary(bin, target, value, line);
        } else {
            self.check_expr(target);
            let val_ty = self.check_expr(value);
            if let Expr::Ident { name, .. } = target
                && let Some(binding) = self.lookup(name).cloned()
                && !types_compatible(&val_ty, &binding.ty)
            {
                self.result
                    .diags
                    .push(prpl_diag::statements::return_type_mismatch(
                        self.file,
                        line,
                        &describe_ty(&binding.ty),
                        &describe_ty(&val_ty),
                    ));
            }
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
            self.result
                .diags
                .push(prpl_diag::statements::condition_type(self.file, line));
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
            self.result
                .diags
                .push(prpl_diag::statements::return_type_mismatch(
                    self.file,
                    line,
                    &describe_ty(expected),
                    &describe_ty(&got),
                ));
        }
    }

    fn bind_iteration(&mut self, pat: &prpl_syntax::ast::Pattern, iter: &Expr, line: usize) {
        let element = match self.check_expr(iter) {
            Ty::List(inner) => *inner,
            Ty::Text => Ty::Text,
            _ => Ty::Unknown,
        };
        self.bind_pattern(pat, element, false, line);
    }

    pub(crate) fn check_for(&mut self, kind: &ForKind, body: &Block, as_value: bool) -> Ty {
        self.push_scope();
        self.loop_depth += 1;
        if as_value {
            self.value_loop_depth += 1;
        }
        match kind {
            ForKind::Each { pat, iter, .. } => {
                self.bind_iteration(pat, iter, body.line);
            }
            ForKind::While(cond) => {
                let cond_ty = self.check_expr(cond);
                if cond_ty != Ty::Bool && cond_ty != Ty::Unknown {
                    self.result
                        .diags
                        .push(prpl_diag::statements::condition_type(self.file, body.line));
                }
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

fn describe_ty(ty: &Ty) -> String {
    match ty {
        Ty::Int => "int".to_owned(),
        Ty::Float => "float".to_owned(),
        Ty::Decimal => "decimal".to_owned(),
        Ty::Text => "text".to_owned(),
        Ty::Bool => "bool".to_owned(),
        Ty::Void => "void".to_owned(),
        Ty::Data => "Data".to_owned(),
        Ty::Record(name) => name.clone(),
        Ty::List(inner) => format!("{}[]", describe_ty(inner)),
        Ty::Result(ok) => format!("{} or Error", describe_ty(ok)),
        Ty::Unknown => "any".to_owned(),
    }
}

#[test]
fn nested_decimal_diagnostic_names_the_element_type() {
    let prices = Ty::Result(Box::new(Ty::List(Box::new(Ty::Decimal))));
    assert_eq!(describe_ty(&prices), "decimal[] or Error");
}
