use super::security::is_io_or_wait_call;
use super::{callee_dotted_name, unwrap_export};
use prpl_diag::Diagnostic;
use prpl_syntax::ast::{
    Block, ElseBranch, Expr, FnDecl, ForKind, IndexItem, Item, LambdaBody, OrAction, Program,
    RecordFieldInit, Stmt,
};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod providers;

struct GpuCheckCtx<'a> {
    fn_map: BTreeMap<String, &'a FnDecl>,
    gpu_fns: BTreeSet<String>,
    extern_fns: BTreeSet<String>,
    file: &'a str,
}

struct GpuWalker<'a, 'b> {
    root_fn: &'a str,
    ctx: &'b GpuCheckCtx<'a>,
    stack: Vec<String>,
    verified: BTreeSet<String>,
    diags: &'b mut Vec<Diagnostic>,
}

pub(super) fn check_program_gpu_rules(program: &Program, file: &str, diags: &mut Vec<Diagnostic>) {
    let mut fn_map: BTreeMap<String, &FnDecl> = BTreeMap::new();
    let mut gpu_fns: BTreeSet<String> = BTreeSet::new();
    let mut extern_fns: BTreeSet<String> = BTreeSet::new();
    let mut gpu_fn_decls: Vec<&FnDecl> = Vec::new();

    for item in &program.items {
        let (outer_decs, inner) = match item {
            Item::Export {
                decorators, item, ..
            } => (decorators.as_slice(), item.as_ref()),
            other => (&[][..], other),
        };
        match inner {
            Item::FnDecl(fd) => {
                fn_map.insert(fd.name.clone(), fd);
                let is_gpu = outer_decs.iter().any(|d| d.name == "gpu")
                    || fd.decorators.iter().any(|d| d.name == "gpu");
                if is_gpu {
                    gpu_fns.insert(fd.name.clone());
                    gpu_fn_decls.push(fd);
                }
            }
            Item::ExternDecl(ex) => {
                extern_fns.insert(ex.name.clone());
            }
            _ => {}
        }
    }

    let ctx = GpuCheckCtx {
        fn_map,
        gpu_fns,
        extern_fns,
        file,
    };

    for fd in gpu_fn_decls {
        let mut walker = GpuWalker {
            root_fn: &fd.name,
            ctx: &ctx,
            stack: vec![fd.name.clone()],
            verified: BTreeSet::new(),
            diags,
        };
        walker.check_block(&fd.body);
    }

    // Verify gpu.run(kernel, ...) targets are declared @gpu (S-L3-6).
    for item in &program.items {
        match unwrap_export(item) {
            Item::FnDecl(fd) => check_gpu_run_calls_in_block(&fd.body, &ctx, diags),
            Item::TestDecl(td) => check_gpu_run_calls_in_block(&td.body, &ctx, diags),
            Item::Stmt(s) => check_gpu_run_calls_in_stmt(s, &ctx, diags),
            _ => {}
        }
    }
}

impl GpuWalker<'_, '_> {
    fn emit_e022(&mut self, line: usize, forbidden: &str) {
        self.diags
            .push(e022(self.ctx.file, line, self.root_fn, forbidden));
    }

    fn check_block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            match stmt {
                Stmt::Yield { line, .. } => self.emit_e022(*line, "yield"),
                Stmt::Defer { line, .. } => self.emit_e022(*line, "defer"),
                Stmt::Exit { line, .. } => self.emit_e022(*line, "exit"),
                Stmt::Skip { .. } | Stmt::Stop { .. } | Stmt::Return { value: None, .. } => {}
                Stmt::Let { value, .. }
                | Stmt::Expr { expr: value, .. }
                | Stmt::Return {
                    value: Some(value), ..
                } => self.check_expr(value),
                Stmt::Assign { target, value, .. } => {
                    self.check_expr(target);
                    self.check_expr(value);
                }
                Stmt::If {
                    cond,
                    then_block,
                    else_branch,
                    ..
                } => {
                    self.check_expr(cond);
                    self.check_block(then_block);
                    if let Some(eb) = else_branch {
                        match eb {
                            ElseBranch::Block(b) => self.check_block(b),
                            ElseBranch::ElseIf(inner) => {
                                let tmp = Block {
                                    stmts: vec![(**inner).clone()],
                                    line: block.line,
                                    end_line: block.end_line,
                                };
                                self.check_block(&tmp);
                            }
                        }
                    }
                }
            }
        }
    }

    fn check_expr(&mut self, expr: &Expr) {
        match expr {
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Ident { .. } => {}
            Expr::Str { line, .. } => self.emit_e022(*line, "heap string allocation"),
            Expr::List { line, .. } => self.emit_e022(*line, "heap list allocation"),
            Expr::Lambda { line, .. } => self.emit_e022(*line, "closure allocation"),
            Expr::Record { fields, line } => self.check_record_fields(fields, *line),
            Expr::Unary { expr: inner, .. }
            | Expr::As { expr: inner, .. }
            | Expr::Is { expr: inner, .. }
            | Expr::Field { value: inner, .. } => self.check_expr(inner),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
                ..
            } => {
                self.check_expr(cond);
                self.check_expr(then_expr);
                self.check_expr(else_expr);
            }
            Expr::Binary { left, right, .. }
            | Expr::Range {
                start: left,
                end: right,
                ..
            }
            | Expr::Pipe { left, right, .. } => {
                self.check_expr(left);
                self.check_expr(right);
            }
            Expr::Or {
                left, action, line, ..
            } => self.check_or(left, action, *line),
            Expr::Index {
                value,
                indices,
                line,
            } => self.check_index(value, indices, *line),
            Expr::For { kind, body, line } => self.check_for(kind, body, *line),
            Expr::Call { callee, args, line } => self.check_call(callee, args, *line),
        }
    }

    fn check_record_fields(&mut self, fields: &[RecordFieldInit], line: usize) {
        for f in fields {
            match f {
                RecordFieldInit::Spread(_) => self.emit_e022(line, "record spread"),
                RecordFieldInit::Field { value, .. } => self.check_expr(value),
            }
        }
    }

    fn check_index(&mut self, value: &Expr, indices: &[IndexItem], line: usize) {
        self.check_expr(value);
        for item in indices {
            match item {
                IndexItem::Single(idx) => self.check_expr(idx),
                IndexItem::Slice { .. } => self.emit_e022(line, "slice allocation"),
            }
        }
    }

    fn check_or(&mut self, left: &Expr, action: &OrAction, line: usize) {
        self.check_expr(left);
        match action {
            OrAction::Default(e) | OrAction::Return(Some(e)) => self.check_expr(e),
            OrAction::Exit(_) => self.emit_e022(line, "exit"),
            OrAction::Return(None) | OrAction::Skip | OrAction::Stop => {}
        }
    }

    fn check_for(&mut self, kind: &ForKind, body: &Block, line: usize) {
        match kind {
            ForKind::Each { iter, cap, .. } => {
                if cap.is_some() {
                    self.emit_e022(line, "cap loop");
                }
                self.check_expr(iter);
            }
            ForKind::While(cond) => self.check_expr(cond),
            ForKind::Forever => self.emit_e022(line, "infinite loop"),
        }
        self.check_block(body);
    }

    fn check_call(&mut self, callee: &Expr, args: &[(bool, Expr)], line: usize) {
        for (is_spread, a) in args {
            if *is_spread {
                self.emit_e022(line, "variadic spread");
            }
            self.check_expr(a);
        }
        let Some(call_name) = callee_dotted_name(callee) else {
            self.emit_e022(line, "indirect call");
            return;
        };
        if self.ctx.extern_fns.contains(&call_name) {
            self.emit_e022(line, &format!("extern fn '{call_name}'"));
            return;
        }
        if is_gpu_forbidden_call(&call_name) {
            self.emit_e022(line, &format!("IO, wait, or heap call '{call_name}'"));
            return;
        }
        if let Some(target_fd) = self.ctx.fn_map.get(&call_name) {
            if self.stack.iter().any(|s| s == &call_name) {
                self.emit_e022(line, "recursion");
                return;
            }
            if self.verified.insert(call_name.clone()) {
                self.stack.push(call_name);
                self.check_block(&target_fd.body);
                self.stack.pop();
            }
        } else if let Some(method) = call_name.strip_prefix("math.") {
            self.check_gpu_math(method, args, line);
        } else if !is_gpu_allowed_builtin(&call_name) {
            // Check receiver expression for method calls on non-stdlib values.
            if let Expr::Field { value, field, .. } = callee {
                self.check_expr(value);
                if !matches!(field.as_str(), "abs" | "floor" | "ceil" | "round" | "sqrt") {
                    self.emit_e022(line, &format!("unsupported method '.{field}'"));
                }
            }
        }
    }
    fn check_gpu_math(&mut self, method: &str, args: &[(bool, Expr)], line: usize) {
        let operation = prpl_stdlib::math::lookup(method);
        if operation
            .is_some_and(|(op, single)| op.arity() == args.len() && op.gpu_supported(single))
            && args
                .iter()
                .all(|(spread, e)| !spread && matches!(e, Expr::Index { .. }))
        {
            return;
        }
        let precision = operation.map(|(_, single)| if single { "f32" } else { "f64" });
        self.diags.push(prpl_diag::compliance::gpu_math(
            self.ctx.file,
            line,
            self.root_fn,
            method,
            precision,
        ));
    }
}

fn is_gpu_forbidden_call(name: &str) -> bool {
    is_io_or_wait_call(name)
        || matches!(
            name,
            "env"
                | "read_line"
                | "read_lines"
                | "read_chunks"
                | "write_csv"
                | "str"
                | "text"
                | "format"
                | "range"
                | "len"
                | "byte_len"
                | "assert"
                | "print"
        )
        || [
            "gpu.", "board.", "testing.", "mem.", "pool.", "queue.", "json.", "csv.", "html.",
            "text.", "stats.", "map.", "set.", "buf.", "meta.", "once.", "probe.", "time.",
        ]
        .iter()
        .any(|p| name.starts_with(p))
}

fn is_gpu_allowed_builtin(name: &str) -> bool {
    matches!(
        name,
        "abs"
            | "min"
            | "max"
            | "sqrt"
            | "sin"
            | "cos"
            | "tan"
            | "exp"
            | "log"
            | "pow"
            | "floor"
            | "ceil"
            | "round"
            | "clamp"
            | "int"
            | "float"
            | "bool"
    ) || name
        .strip_prefix("bits.")
        .is_some_and(|field| prpl_stdlib::std_module_has_member("bits", field))
}

fn check_gpu_run_calls_in_block(block: &Block, ctx: &GpuCheckCtx<'_>, diags: &mut Vec<Diagnostic>) {
    for stmt in &block.stmts {
        check_gpu_run_calls_in_stmt(stmt, ctx, diags);
    }
}

fn check_gpu_run_calls_in_stmt(stmt: &Stmt, ctx: &GpuCheckCtx<'_>, diags: &mut Vec<Diagnostic>) {
    match stmt {
        Stmt::Let { value, .. }
        | Stmt::Expr { expr: value, .. }
        | Stmt::Yield { value, .. }
        | Stmt::Defer { expr: value, .. }
        | Stmt::Return {
            value: Some(value), ..
        }
        | Stmt::Exit {
            message: Some(value),
            ..
        } => check_gpu_run_calls_in_expr(value, ctx, diags),
        Stmt::Assign { target, value, .. } => {
            check_gpu_run_calls_in_expr(target, ctx, diags);
            check_gpu_run_calls_in_expr(value, ctx, diags);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            check_gpu_run_calls_in_expr(cond, ctx, diags);
            check_gpu_run_calls_in_block(then_block, ctx, diags);
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::Block(b) => check_gpu_run_calls_in_block(b, ctx, diags),
                    ElseBranch::ElseIf(inner) => check_gpu_run_calls_in_stmt(inner, ctx, diags),
                }
            }
        }
        Stmt::Return { value: None, .. }
        | Stmt::Exit { message: None, .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. } => {}
    }
}

fn check_gpu_run_calls_in_expr(expr: &Expr, ctx: &GpuCheckCtx<'_>, diags: &mut Vec<Diagnostic>) {
    match expr {
        Expr::Call { callee, args, line } => {
            let kernel = match callee_dotted_name(callee).as_deref() {
                Some("gpu.run") => args.first(),
                Some("gpu.dispatch") => args.get(1),
                _ => None,
            };
            if let Some((_, Expr::Ident { name, .. })) = kernel
                && ctx.fn_map.contains_key(name)
                && !ctx.gpu_fns.contains(name)
            {
                diags.push(prpl_diag::compliance::missing_gpu_annotation(
                    ctx.file, *line, name,
                ));
            }
            for (_, a) in args {
                check_gpu_run_calls_in_expr(a, ctx, diags);
            }
        }
        Expr::For { body, .. } => check_gpu_run_calls_in_block(body, ctx, diags),
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            check_gpu_run_calls_in_expr(left, ctx, diags);
            check_gpu_run_calls_in_expr(right, ctx, diags);
        }
        Expr::Or { left, action, .. } => {
            check_gpu_run_calls_in_expr(left, ctx, diags);
            if let OrAction::Default(e) | OrAction::Return(Some(e)) | OrAction::Exit(Some(e)) =
                action
            {
                check_gpu_run_calls_in_expr(e, ctx, diags);
            }
        }
        Expr::Lambda { body, .. } => match body {
            LambdaBody::Expr(e) => check_gpu_run_calls_in_expr(e, ctx, diags),
            LambdaBody::Block(b) => check_gpu_run_calls_in_block(b, ctx, diags),
        },
        _ => {}
    }
}

fn e022(file: &str, line: usize, fn_name: &str, forbidden: &str) -> Diagnostic {
    prpl_diag::compliance::forbidden_gpu_operation(file, line, fn_name, forbidden)
}
