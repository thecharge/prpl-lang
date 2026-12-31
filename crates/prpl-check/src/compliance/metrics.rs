use super::security::{is_io_or_wait_call, is_taint_sink, is_taint_source};
use super::{
    EscapeHatchRecord, FnMetadata, FnTaintMeta, MutationRecord, TaintCallSite, callee_dotted_name,
};
use prpl_diag::Diagnostic;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::{
    Block, Decorator, ElseBranch, Expr, FnDecl, Item, Pattern, Program, Stmt, StrPart,
};

struct InspectCtx<'a> {
    cfg: &'a ComplianceConfig,
    level: u8,
    custom_retry: bool,
    file: &'a str,
    fn_metas: Vec<FnMetadata>,
    types: Vec<String>,
    hatches: Vec<EscapeHatchRecord>,
    diags: &'a mut Vec<Diagnostic>,
}

pub(super) fn inspect_program_items(
    program: &Program,
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) -> (Vec<FnMetadata>, Vec<String>, Vec<EscapeHatchRecord>) {
    let mut ctx = InspectCtx {
        custom_retry: prpl_syntax::aliases::custom_decorators(program).contains("retry"),
        cfg,
        level,
        file,
        fn_metas: Vec::new(),
        types: Vec::new(),
        hatches: Vec::new(),
        diags,
    };
    for item in &program.items {
        ctx.inspect_item(item, false, &[]);
    }
    (ctx.fn_metas, ctx.types, ctx.hatches)
}

impl InspectCtx<'_> {
    fn inspect_item(&mut self, item: &Item, exported: bool, outer_decs: &[Decorator]) {
        match item {
            Item::Export {
                decorators,
                item: inner,
                ..
            } => {
                self.collect_escape_hatches(decorators);
                self.inspect_item(inner, true, decorators);
            }
            Item::TypeDecl(td) => {
                self.collect_escape_hatches(&td.decorators);
                self.types.push(td.name.clone());
            }
            Item::EnumDecl(ed) => {
                self.collect_escape_hatches(&ed.decorators);
                self.types.push(ed.name.clone());
            }
            Item::ExternDecl(ex) => {
                self.collect_escape_hatches(&ex.decorators);
                let has_allow = outer_decs.iter().any(|d| d.name == "allow_unsafe")
                    || ex.decorators.iter().any(|d| d.name == "allow_unsafe");
                if !has_allow {
                    self.diags.push(prpl_diag::compliance::unsafe_extern(
                        self.file, ex.line, &ex.name,
                    ));
                }
            }
            Item::FnDecl(fd) => {
                self.collect_escape_hatches(&fd.decorators);
                let meta = self.check_fn_metrics_and_decorators(fd, exported, outer_decs);
                self.fn_metas.push(meta);
            }
            Item::Stmt(Stmt::Let {
                decorators,
                is_mut,
                ty,
                value,
                line,
                ..
            }) => {
                self.collect_escape_hatches(decorators);
                if self.level >= 3
                    && *is_mut
                    && !is_managed_state_let(ty.as_ref(), value)
                    && !decorators.iter().any(|d| d.name == "allow_mutation")
                {
                    self.diags.push(prpl_diag::compliance::unexplained_mutation(
                        self.file, *line,
                    ));
                }
            }
            Item::Use { .. }
            | Item::TestDecl(_)
            | Item::ProveDecl(_)
            | Item::Stmt(
                Stmt::Assign { .. }
                | Stmt::If { .. }
                | Stmt::Return { .. }
                | Stmt::Yield { .. }
                | Stmt::Defer { .. }
                | Stmt::Exit { .. }
                | Stmt::Skip { .. }
                | Stmt::Stop { .. }
                | Stmt::Expr { .. },
            ) => {}
        }
    }

    fn collect_escape_hatches(&mut self, decs: &[Decorator]) {
        for d in decs {
            if prpl_constants::ESCAPE_HATCH_DECORATORS.contains(&d.name.as_str()) {
                let reason = extract_first_string_arg(&d.args).unwrap_or_default();
                if reason.trim().is_empty() {
                    self.diags
                        .push(prpl_diag::compliance::empty_annotation_reason(
                            self.file, d.line, &d.name, d.line,
                        ));
                }
                self.hatches.push(EscapeHatchRecord {
                    kind: d.name.clone(),
                    line: d.line,
                    reason,
                });
            }
        }
    }

    fn check_fn_metrics_and_decorators(
        &mut self,
        fd: &FnDecl,
        exported: bool,
        outer_decs: &[Decorator],
    ) -> FnMetadata {
        let lines = fd.end_line.saturating_sub(fd.line) + 1;
        let complexity = 1 + count_complexity(&fd.body);
        let max_nesting = measure_nesting(&fd.body, 0);
        let mut dec_names: Vec<String> = outer_decs.iter().map(|d| d.name.clone()).collect();
        dec_names.extend(fd.decorators.iter().map(|d| d.name.clone()));

        let is_synthesized =
            fd.name == "__prpl_http_app_dispatch" || fd.name.starts_with("__prpl_retry_");
        if !is_synthesized && !dec_names.iter().any(|n| n == "ignore_metric") {
            self.check_fn_metric_thresholds(fd, lines, complexity, max_nesting);
        }
        self.check_fn_decorators_and_mutation(fd, &dec_names);

        let (mutations, sources, sinks, waits) = gather_fn_ast_meta(fd);

        FnMetadata {
            name: fd.name.clone(),
            line: fd.line,
            lines,
            complexity,
            max_nesting,
            waits,
            mutations,
            taint: FnTaintMeta { sources, sinks },
            decorators: dec_names,
            exported,
        }
    }

    fn check_fn_metric_thresholds(
        &mut self,
        fd: &FnDecl,
        lines: usize,
        complexity: usize,
        max_nesting: usize,
    ) {
        if fd.params.len() > self.cfg.max_params {
            self.diags.push(prpl_diag::compliance::parameter_limit(
                self.file,
                fd.line,
                &fd.name,
                fd.params.len(),
                self.cfg.max_params,
            ));
        }
        if lines > self.cfg.max_fn_lines {
            self.diags.push(prpl_diag::compliance::function_length(
                self.file,
                fd.line,
                &fd.name,
                lines,
                self.cfg.max_fn_lines,
            ));
        }
        if complexity > self.cfg.max_complexity {
            self.diags.push(prpl_diag::compliance::complexity_limit(
                self.file,
                fd.line,
                &fd.name,
                complexity,
                self.cfg.max_complexity,
            ));
        }
        if max_nesting > self.cfg.max_nesting {
            self.diags.push(prpl_diag::compliance::nesting_limit(
                self.file,
                fd.line,
                &fd.name,
                max_nesting,
                self.cfg.max_nesting,
            ));
        }
    }

    fn check_fn_decorators_and_mutation(&mut self, fd: &FnDecl, dec_names: &[String]) {
        // @retry requires @idempotent (E021, S-DEC-7).
        if !self.custom_retry
            && dec_names.iter().any(|n| n == "retry")
            && !dec_names.iter().any(|n| n == "idempotent")
        {
            self.diags
                .push(prpl_diag::compliance::retry_requires_idempotence(
                    self.file, fd.line, &fd.name,
                ));
        }

        // Level 3 mutation gate (E018, S-CMP-4).
        if self.level >= 3
            && !dec_names.iter().any(|n| n == "allow_mutation")
            && let Some(mut_line) = first_mutation_line(fd)
        {
            self.diags.push(prpl_diag::compliance::mutable_function(
                self.file, mut_line, &fd.name,
            ));
        }
    }
}

fn gather_fn_ast_meta(
    fd: &FnDecl,
) -> (
    Vec<MutationRecord>,
    Vec<TaintCallSite>,
    Vec<TaintCallSite>,
    bool,
) {
    let mut mutations = Vec::new();
    let mut sources = Vec::new();
    let mut sinks = Vec::new();
    let mut waits = false;
    for p in &fd.params {
        if p.is_mut {
            let pname = match &p.pat {
                Pattern::Ident(n) => n.clone(),
                _ => "pattern".to_owned(),
            };
            mutations.push(MutationRecord {
                line: p.line,
                kind: "mut input".to_owned(),
                name: pname,
            });
        }
    }
    collect_fn_ast_meta(
        &fd.body,
        &mut mutations,
        &mut sources,
        &mut sinks,
        &mut waits,
    );
    (mutations, sources, sinks, waits)
}

fn collect_fn_ast_meta(
    block: &Block,
    mutations: &mut Vec<MutationRecord>,
    sources: &mut Vec<TaintCallSite>,
    sinks: &mut Vec<TaintCallSite>,
    waits: &mut bool,
) {
    for s in &block.stmts {
        match s {
            Stmt::Let {
                is_mut,
                pat,
                value,
                line,
                ..
            } => {
                if *is_mut {
                    let name = match pat {
                        Pattern::Ident(n) => n.clone(),
                        _ => "pattern".to_owned(),
                    };
                    mutations.push(MutationRecord {
                        line: *line,
                        kind: "declare".to_owned(),
                        name,
                    });
                }
                collect_expr_ast_meta(value, mutations, sources, sinks, waits);
            }
            Stmt::Assign {
                target,
                value,
                line,
                ..
            } => {
                let mut root = target;
                while let Expr::Field { value: inner, .. } | Expr::Index { value: inner, .. } = root
                {
                    root = inner;
                }
                let name = match root {
                    Expr::Ident { name, .. } => name.clone(),
                    _ => "?".to_owned(),
                };
                mutations.push(MutationRecord {
                    line: *line,
                    kind: "assign".to_owned(),
                    name,
                });
                collect_expr_ast_meta(value, mutations, sources, sinks, waits);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                collect_expr_ast_meta(cond, mutations, sources, sinks, waits);
                collect_fn_ast_meta(then_block, mutations, sources, sinks, waits);
                if let Some(ElseBranch::Block(b)) = else_branch {
                    collect_fn_ast_meta(b, mutations, sources, sinks, waits);
                } else if let Some(ElseBranch::ElseIf(inner)) = else_branch {
                    let tmp = Block {
                        stmts: vec![(**inner).clone()],
                        line: block.line,
                        end_line: block.end_line,
                    };
                    collect_fn_ast_meta(&tmp, mutations, sources, sinks, waits);
                }
            }
            Stmt::Expr { expr, .. }
            | Stmt::Yield { value: expr, .. }
            | Stmt::Defer { expr, .. }
            | Stmt::Return {
                value: Some(expr), ..
            }
            | Stmt::Exit {
                message: Some(expr),
                ..
            } => collect_expr_ast_meta(expr, mutations, sources, sinks, waits),
            Stmt::Return { value: None, .. }
            | Stmt::Exit { message: None, .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }
}

fn collect_expr_ast_meta(
    expr: &Expr,
    mutations: &mut Vec<MutationRecord>,
    sources: &mut Vec<TaintCallSite>,
    sinks: &mut Vec<TaintCallSite>,
    waits: &mut bool,
) {
    match expr {
        Expr::Call { callee, args, line } => {
            if let Some(name) = callee_dotted_name(callee) {
                if is_io_or_wait_call(&name)
                    || matches!(
                        name.as_str(),
                        "board.get_or_make" | "gpu.run" | "gpu.dispatch"
                    )
                {
                    *waits = true;
                }
                if is_taint_source(&name) {
                    sources.push(TaintCallSite {
                        line: *line,
                        call: name.clone(),
                    });
                }
                if is_taint_sink(&name) {
                    sinks.push(TaintCallSite {
                        line: *line,
                        call: name,
                    });
                }
            }
            for (_, a) in args {
                collect_expr_ast_meta(a, mutations, sources, sinks, waits);
            }
        }
        Expr::Or { left, .. }
        | Expr::Unary { expr: left, .. }
        | Expr::As { expr: left, .. }
        | Expr::Field { value: left, .. } => {
            collect_expr_ast_meta(left, mutations, sources, sinks, waits);
        }
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            collect_expr_ast_meta(left, mutations, sources, sinks, waits);
            collect_expr_ast_meta(right, mutations, sources, sinks, waits);
        }
        Expr::For { body, .. } => collect_fn_ast_meta(body, mutations, sources, sinks, waits),
        Expr::Int { .. }
        | Expr::WideInt { .. }
        | Expr::Float { .. }
        | Expr::Decimal { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Str { .. }
        | Expr::Ident { .. }
        | Expr::List { .. }
        | Expr::Record { .. }
        | Expr::Ternary { .. }
        | Expr::Range { .. }
        | Expr::Is { .. }
        | Expr::Index { .. }
        | Expr::Lambda { .. } => {}
    }
}

pub(super) fn count_complexity(block: &Block) -> usize {
    let mut c = 0usize;
    for s in &block.stmts {
        match s {
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                c += 1 + count_expr_complexity(cond) + count_complexity(then_block);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => c += count_complexity(b),
                        ElseBranch::ElseIf(inner) => {
                            let tmp = Block {
                                stmts: vec![(**inner).clone()],
                                line: block.line,
                                end_line: block.end_line,
                            };
                            c += count_complexity(&tmp);
                        }
                    }
                }
            }
            Stmt::Expr { expr, .. }
            | Stmt::Let { value: expr, .. }
            | Stmt::Assign { value: expr, .. }
            | Stmt::Yield { value: expr, .. }
            | Stmt::Return {
                value: Some(expr), ..
            } => c += count_expr_complexity(expr),
            Stmt::Return { value: None, .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }
    c
}

fn count_expr_complexity(expr: &Expr) -> usize {
    match expr {
        Expr::Binary {
            op, left, right, ..
        } => {
            let add = usize::from(matches!(
                op,
                prpl_syntax::ast::BinOp::And | prpl_syntax::ast::BinOp::Or
            ));
            add + count_expr_complexity(left) + count_expr_complexity(right)
        }
        Expr::For { body, .. } => 1 + count_complexity(body),
        Expr::Or { left, .. } => 1 + count_expr_complexity(left),
        Expr::Unary { expr: inner, .. } => count_expr_complexity(inner),
        _ => 0,
    }
}

fn first_mutation_line(fd: &FnDecl) -> Option<usize> {
    for p in &fd.params {
        if p.is_mut {
            return Some(p.line);
        }
    }
    first_mutation_in_block(&fd.body)
}

fn is_managed_state_let(ty: Option<&prpl_syntax::ast::TypeExpr>, value: &Expr) -> bool {
    if let Some(prpl_syntax::ast::TypeExpr::Named { path, .. }) = ty
        && path
            .last()
            .is_some_and(|name| matches!(name.as_str(), "Ring" | "Board"))
    {
        return true;
    }
    matches!(
        value,
        Expr::Call { callee, .. }
            if matches!(
                callee.as_ref(),
                Expr::Field {
                    value: object,
                    field,
                    ..
                }
                    if matches!(
                        object.as_ref(),
                        Expr::Ident { name, .. }
                            if (name == "queue" && field == "ring")
                                || (name == "board" && field == "open")
                    )
            )
    )
}

fn first_mutation_in_block(block: &Block) -> Option<usize> {
    for s in &block.stmts {
        match s {
            Stmt::Let {
                is_mut: true,
                ty,
                value,
                line,
                ..
            } if !is_managed_state_let(ty.as_ref(), value) => return Some(*line),
            Stmt::Assign { line, .. } => return Some(*line),
            Stmt::If {
                then_block,
                else_branch,
                ..
            } => {
                if let Some(l) = first_mutation_in_block(then_block) {
                    return Some(l);
                }
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => {
                            if let Some(l) = first_mutation_in_block(b) {
                                return Some(l);
                            }
                        }
                        ElseBranch::ElseIf(inner) => {
                            let tmp = Block {
                                stmts: vec![(**inner).clone()],
                                line: block.line,
                                end_line: block.end_line,
                            };
                            if let Some(l) = first_mutation_in_block(&tmp) {
                                return Some(l);
                            }
                        }
                    }
                }
            }
            Stmt::Expr {
                expr: Expr::For { body, .. },
                ..
            }
            | Stmt::Let {
                value: Expr::For { body, .. },
                ..
            } => {
                if let Some(l) = first_mutation_in_block(body) {
                    return Some(l);
                }
            }
            Stmt::Let { .. }
            | Stmt::Expr { .. }
            | Stmt::Return { .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }
    None
}

pub(super) fn measure_nesting(block: &Block, depth: usize) -> usize {
    let mut best = depth;
    for s in &block.stmts {
        match s {
            Stmt::If {
                then_block,
                else_branch,
                ..
            } => {
                best = best.max(measure_nesting(then_block, depth + 1));
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => best = best.max(measure_nesting(b, depth + 1)),
                        ElseBranch::ElseIf(inner) => {
                            let tmp = Block {
                                stmts: vec![(**inner).clone()],
                                line: block.line,
                                end_line: block.end_line,
                            };
                            best = best.max(measure_nesting(&tmp, depth));
                        }
                    }
                }
            }
            Stmt::Expr {
                expr: Expr::For { body, .. },
                ..
            } => best = best.max(measure_nesting(body, depth + 1)),
            Stmt::Let { .. }
            | Stmt::Assign { .. }
            | Stmt::Expr { .. }
            | Stmt::Return { .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. } => {}
        }
    }
    best
}

fn extract_first_string_arg(args: &[Expr]) -> Option<String> {
    if let Some(Expr::Str { parts, .. }) = args.first() {
        let s: String = parts
            .iter()
            .filter_map(|p| match p {
                StrPart::Literal(t) => Some(t.as_str()),
                StrPart::Interp(_) => None,
            })
            .collect();
        return Some(s);
    }
    None
}
