//! Compliance, taint, security, `@gpu` purity, `@idempotent`, and `prpl ast --json`
//! passes (`E016`–`E019`, `E021`, `E022`, `E035`, `E036`, `S-CMP-1..6`, `S-SEC-1..5`, `S-TOOL-3`).

use prpl_diag::Diagnostic;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::{
    Block, Decorator, ElseBranch, Expr, FnDecl, ForKind, IndexItem, Item, LambdaBody, OrAction,
    Pattern, Program, RecordFieldInit, Stmt, StrPart,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Structured metadata emitted for `prpl ast --json` (`S-TOOL-3`).
#[derive(Debug, Clone, Serialize)]
pub struct AstMetadata {
    /// Source filename.
    pub file: String,
    /// Declared functions with metrics and decorators.
    pub functions: Vec<FnMetadata>,
    /// Declared type and enum names.
    pub types: Vec<String>,
    /// Recorded escape-hatch decorators and mandatory reasons.
    pub escape_hatches: Vec<EscapeHatchRecord>,
}

/// A single mutation site inside a function for `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct MutationRecord {
    /// 1-based source line.
    pub line: usize,
    /// Mutation kind (`"declare"`, `"assign"`, `"mut input"`).
    pub kind: String,
    /// Target variable name.
    pub name: String,
}

/// A taint source or sink call site for `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct TaintCallSite {
    /// 1-based source line.
    pub line: usize,
    /// Dotted call name such as `"http.get"`.
    pub call: String,
}

/// Taint summary for one function in `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct FnTaintMeta {
    /// Taint sources invoked inside this function.
    pub sources: Vec<TaintCallSite>,
    /// Taint sinks invoked inside this function.
    pub sinks: Vec<TaintCallSite>,
}

/// Function metrics and annotations inside `prpl ast --json`.
#[derive(Debug, Clone, Serialize)]
pub struct FnMetadata {
    /// Function name.
    pub name: String,
    /// 1-based start line.
    pub line: usize,
    /// Line count (`end_line - line + 1`).
    pub lines: usize,
    /// Cyclomatic complexity (`1 + decision points`).
    pub complexity: usize,
    /// Maximum control-flow nesting depth.
    pub max_nesting: usize,
    /// True if the function may wait on IO, timers, or board operations (`S-EXE-3`).
    pub waits: bool,
    /// Recorded mutation sites inside the function.
    pub mutations: Vec<MutationRecord>,
    /// Taint sources and sinks invoked inside the function.
    pub taint: FnTaintMeta,
    /// Decorator names attached to the function.
    pub decorators: Vec<String>,
    /// Whether marked `export`.
    pub exported: bool,
}

/// Recorded escape hatch (`@allow_mutation`, `@allow_unsafe`, `@ignore_metric`).
#[derive(Debug, Clone, Serialize)]
pub struct EscapeHatchRecord {
    /// Decorator name.
    pub kind: String,
    /// 1-based source line.
    pub line: usize,
    /// Mandatory plain-English reason string.
    pub reason: String,
}

/// Run all security, taint, compliance, `@gpu` purity, and `@idempotent` checks.
pub fn check_compliance_and_security(
    program: &Program,
    cfg: &ComplianceConfig,
    file: &str,
) -> (AstMetadata, Vec<Diagnostic>) {
    check_compliance_and_security_at_level(program, cfg, 2, file)
}

/// Run compliance, level-gate defaults, mutation gate (`E018`), `extern fn` gate (`E015`),
/// escape-hatch budget (`E019`), complexity (`E017`), and interprocedural taint (`E016`).
#[allow(clippy::too_many_lines)]
pub fn check_compliance_and_security_at_level(
    program: &Program,
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
) -> (AstMetadata, Vec<Diagnostic>) {
    let eff = effective_compliance(cfg, level);
    let mut diags = Vec::new();
    let mut fn_metas = Vec::new();
    let mut types = Vec::new();
    let mut hatches = Vec::new();

    for item in &program.items {
        inspect_item(
            item,
            false,
            &[],
            &eff,
            level,
            file,
            &mut fn_metas,
            &mut types,
            &mut hatches,
            &mut diags,
        );
    }

    // Program-wide exhaustive @gpu purity & gpu.run target validation (E022, S-L3-5, S-L3-6).
    check_program_gpu_rules(program, file, &mut diags);

    if hatches.len() > eff.max_escape_hatches {
        diags.push(Diagnostic::error(
            "E019",
            file,
            hatches[eff.max_escape_hatches].line,
            format!(
                "package uses {} escape hatches (limit {})",
                hatches.len(),
                eff.max_escape_hatches
            ),
            "Escape hatches are strictly budgeted per package.",
            "Remove unnecessary escape hatches or refactor the flagged code.",
        ));
    }

    // Collect function declarations for interprocedural taint propagation.
    let mut fn_param_names: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for item in &program.items {
        let inner = match item {
            Item::Export { item, .. } => item.as_ref(),
            other => other,
        };
        if let Item::FnDecl(fd) = inner {
            let names = fd
                .params
                .iter()
                .map(|p| match &p.pat {
                    Pattern::Ident(n) => n.clone(),
                    _ => String::new(),
                })
                .collect();
            fn_param_names.insert(fd.name.clone(), names);
        }
    }

    // Pass 1-2 fixpoint: top-level + functions propagate interprocedural parameter & return taint.
    let mut sec = SecCtx {
        fn_params: &fn_param_names,
        tainted_params: BTreeMap::new(),
        fn_returns: BTreeMap::new(),
        cfg: &eff,
        file,
        diags: Vec::new(),
    };
    // Warm-up pass collects tainted params and return summaries without duplicating diagnostics.
    let mut warm_top = BTreeMap::new();
    for item in &program.items {
        let inner = unwrap_export(item);
        if let Item::Stmt(s) = inner {
            check_stmt_security(s, &mut warm_top, &mut sec, None);
        }
    }
    for item in &program.items {
        if let Item::FnDecl(f) = unwrap_export(item) {
            let mut seed = sec.tainted_params.get(&f.name).cloned().unwrap_or_default();
            let mut ret_taint = 0u8;
            check_fn_security(f, &mut seed, &mut sec, &mut ret_taint);
            if ret_taint != 0 {
                *sec.fn_returns.entry(f.name.clone()).or_insert(0) |= ret_taint;
            }
        }
    }
    // Final pass with complete return-taint and param-taint summaries records exact diagnostics.
    sec.diags.clear();
    let mut top_tainted = BTreeMap::new();
    for item in &program.items {
        let inner = unwrap_export(item);
        if let Item::Stmt(s) = inner {
            check_stmt_security(s, &mut top_tainted, &mut sec, None);
        }
    }
    for item in &program.items {
        match unwrap_export(item) {
            Item::FnDecl(f) => {
                let mut seed = sec.tainted_params.get(&f.name).cloned().unwrap_or_default();
                let mut ret_taint = 0u8;
                check_fn_security(f, &mut seed, &mut sec, &mut ret_taint);
            }
            Item::TestDecl(t) => {
                let mut local = BTreeMap::new();
                for s in &t.body.stmts {
                    check_stmt_security(s, &mut local, &mut sec, None);
                }
            }
            _ => {}
        }
    }
    diags.extend(sec.diags);

    let meta = AstMetadata {
        file: file.to_owned(),
        functions: fn_metas,
        types,
        escape_hatches: hatches,
    };
    (meta, diags)
}

fn effective_compliance(cfg: &ComplianceConfig, level: u8) -> ComplianceConfig {
    let def = ComplianceConfig::default();
    let mut out = cfg.clone();
    match level {
        1 => {
            if out.max_fn_lines == def.max_fn_lines {
                out.max_fn_lines = usize::MAX;
            }
            if out.max_complexity == def.max_complexity {
                out.max_complexity = usize::MAX;
            }
            if out.max_nesting == def.max_nesting {
                out.max_nesting = usize::MAX;
            }
            if out.max_escape_hatches == def.max_escape_hatches {
                out.max_escape_hatches = usize::MAX;
            }
            if out.taint == def.taint {
                "warn".clone_into(&mut out.taint);
            }
        }
        3 => {
            if out.max_fn_lines == def.max_fn_lines {
                out.max_fn_lines = 50;
            }
            if out.max_complexity == def.max_complexity {
                out.max_complexity = 10;
            }
            if out.max_nesting == def.max_nesting {
                out.max_nesting = 3;
            }
            if out.max_escape_hatches == def.max_escape_hatches {
                out.max_escape_hatches = 3;
            }
        }
        _ => {}
    }
    out
}

/// Serialize [`AstMetadata`] as canonical pretty JSON (`prpl ast --json`, `S-TOOL-3`).
pub fn ast_metadata_to_json(meta: &AstMetadata) -> String {
    serde_json::to_string_pretty(meta).unwrap_or_else(|_| "{}".to_owned())
}

#[allow(clippy::too_many_arguments)]
fn inspect_item(
    item: &Item,
    exported: bool,
    outer_decs: &[Decorator],
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
    fn_metas: &mut Vec<FnMetadata>,
    types: &mut Vec<String>,
    hatches: &mut Vec<EscapeHatchRecord>,
    diags: &mut Vec<Diagnostic>,
) {
    match item {
        Item::Export {
            decorators,
            item: inner,
            ..
        } => {
            collect_escape_hatches(decorators, file, hatches, diags);
            inspect_item(
                inner, true, decorators, cfg, level, file, fn_metas, types, hatches, diags,
            );
        }
        Item::TypeDecl(td) => {
            collect_escape_hatches(&td.decorators, file, hatches, diags);
            types.push(td.name.clone());
        }
        Item::EnumDecl(ed) => {
            collect_escape_hatches(&ed.decorators, file, hatches, diags);
            types.push(ed.name.clone());
        }
        Item::ExternDecl(ex) => {
            collect_escape_hatches(&ex.decorators, file, hatches, diags);
            let has_allow = outer_decs.iter().any(|d| d.name == "allow_unsafe")
                || ex.decorators.iter().any(|d| d.name == "allow_unsafe");
            if !has_allow {
                diags.push(Diagnostic::error(
                    "E015",
                    file,
                    ex.line,
                    format!("extern fn {} needs @allow_unsafe", ex.name),
                    "C code is outside the safety rules.",
                    "Add @allow_unsafe(\"reason\") before it.",
                ));
            }
        }
        Item::FnDecl(fd) => {
            collect_escape_hatches(&fd.decorators, file, hatches, diags);
            let meta =
                check_fn_metrics_and_decorators(fd, exported, outer_decs, cfg, level, file, diags);
            fn_metas.push(meta);
        }
        Item::Stmt(Stmt::Let {
            decorators,
            is_mut,
            line,
            ..
        }) => {
            collect_escape_hatches(decorators, file, hatches, diags);
            if level >= 3 && *is_mut && !decorators.iter().any(|d| d.name == "allow_mutation") {
                diags.push(Diagnostic::error(
                    "E018",
                    file,
                    *line,
                    "this value changes without a reason",
                    "The mutation gate is error at this level.",
                    "Add @allow_mutation(\"reason\") on the line before.",
                ));
            }
        }
        _ => {}
    }
}

fn collect_escape_hatches(
    decs: &[Decorator],
    file: &str,
    hatches: &mut Vec<EscapeHatchRecord>,
    diags: &mut Vec<Diagnostic>,
) {
    for d in decs {
        if matches!(
            d.name.as_str(),
            "allow_mutation" | "allow_unsafe" | "ignore_metric"
        ) {
            let reason = extract_first_string_arg(&d.args).unwrap_or_default();
            if reason.trim().is_empty() {
                diags.push(Diagnostic::error(
                    "E018",
                    file,
                    d.line,
                    format!("@{} requires a non-empty reason", d.name),
                    "Every escape hatch must explain why it is necessary.",
                    format!("Write @{}(\"brief reason\") on line {}.", d.name, d.line),
                ));
            }
            hatches.push(EscapeHatchRecord {
                kind: d.name.clone(),
                line: d.line,
                reason,
            });
        }
    }
}

#[allow(clippy::too_many_lines)]
fn check_fn_metrics_and_decorators(
    fd: &FnDecl,
    exported: bool,
    outer_decs: &[Decorator],
    cfg: &ComplianceConfig,
    level: u8,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) -> FnMetadata {
    let lines = fd.end_line.saturating_sub(fd.line) + 1;
    let complexity = 1 + count_complexity(&fd.body);
    let max_nesting = measure_nesting(&fd.body, 0);
    let mut dec_names: Vec<String> = outer_decs.iter().map(|d| d.name.clone()).collect();
    dec_names.extend(fd.decorators.iter().map(|d| d.name.clone()));
    let ignores_metric = dec_names.iter().any(|n| n == "ignore_metric");

    if !ignores_metric {
        if lines > cfg.max_fn_lines {
            diags.push(Diagnostic::error(
                "E017",
                file,
                fd.line,
                format!(
                    "function '{}' has {lines} lines (max {})",
                    fd.name, cfg.max_fn_lines
                ),
                "Functions must stay short and readable.",
                "Split this function into smaller helper functions.",
            ));
        }
        if complexity > cfg.max_complexity {
            diags.push(Diagnostic::error(
                "E017",
                file,
                fd.line,
                format!(
                    "function '{}' has complexity {complexity} (max {})",
                    fd.name, cfg.max_complexity
                ),
                "High branching complexity makes code hard to verify.",
                "Extract helper functions to reduce branches.",
            ));
        }
        if max_nesting > cfg.max_nesting {
            diags.push(Diagnostic::error(
                "E017",
                file,
                fd.line,
                format!(
                    "function '{}' reaches nesting depth {max_nesting} (max {})",
                    fd.name, cfg.max_nesting
                ),
                "Deeply nested blocks hide control flow.",
                "Use early returns to flatten nested branches.",
            ));
        }
    }

    // @retry requires @idempotent (E021, S-DEC-7).
    if dec_names.iter().any(|n| n == "retry") && !dec_names.iter().any(|n| n == "idempotent") {
        diags.push(Diagnostic::error(
            "E021",
            file,
            fd.line,
            format!("retrying decorator on '{}' requires @idempotent", fd.name),
            "Only idempotent functions can safely retry on failure.",
            "Add @idempotent above the function declaration.",
        ));
    }

    // Level 3 mutation gate (E018, S-CMP-4).
    if level >= 3
        && !dec_names.iter().any(|n| n == "allow_mutation")
        && let Some(mut_line) = first_mutation_line(fd)
    {
        diags.push(Diagnostic::error(
            "E018",
            file,
            mut_line,
            format!("{} changes data without a reason", fd.name),
            "The mutation gate is error at this level.",
            format!("Add @allow_mutation(\"reason\") before fn {}.", fd.name),
        ));
    }

    // Note: @gpu purity is checked program-wide in `check_program_gpu_rules`
    // so transitive helper calls, mutual recursion, and extern fn calls are verified.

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
            _ => {}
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
                if is_io_or_wait_call(&name) || name == "board.get_or_make" || name == "gpu.run" {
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
        _ => {}
    }
}

struct GpuCheckCtx<'a> {
    fn_map: BTreeMap<String, &'a FnDecl>,
    gpu_fns: BTreeSet<String>,
    extern_fns: BTreeSet<String>,
    file: &'a str,
}

fn check_program_gpu_rules(program: &Program, file: &str, diags: &mut Vec<Diagnostic>) {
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
        let mut stack = vec![fd.name.clone()];
        let mut verified = BTreeSet::new();
        check_gpu_block(&fd.body, &fd.name, &ctx, &mut stack, &mut verified, diags);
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

fn check_gpu_block(
    block: &Block,
    root_fn: &str,
    ctx: &GpuCheckCtx<'_>,
    stack: &mut Vec<String>,
    verified: &mut BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Yield { line, .. } => diags.push(e022(ctx.file, *line, root_fn, "yield")),
            Stmt::Defer { line, .. } => diags.push(e022(ctx.file, *line, root_fn, "defer")),
            Stmt::Exit { line, .. } => diags.push(e022(ctx.file, *line, root_fn, "exit")),
            Stmt::Skip { .. } | Stmt::Stop { .. } | Stmt::Return { value: None, .. } => {}
            Stmt::Let { value, .. }
            | Stmt::Expr { expr: value, .. }
            | Stmt::Return {
                value: Some(value), ..
            } => check_gpu_expr(value, root_fn, ctx, stack, verified, diags),
            Stmt::Assign { target, value, .. } => {
                check_gpu_expr(target, root_fn, ctx, stack, verified, diags);
                check_gpu_expr(value, root_fn, ctx, stack, verified, diags);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                check_gpu_expr(cond, root_fn, ctx, stack, verified, diags);
                check_gpu_block(then_block, root_fn, ctx, stack, verified, diags);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => {
                            check_gpu_block(b, root_fn, ctx, stack, verified, diags);
                        }
                        ElseBranch::ElseIf(inner) => {
                            let tmp = Block {
                                stmts: vec![(**inner).clone()],
                                line: block.line,
                                end_line: block.end_line,
                            };
                            check_gpu_block(&tmp, root_fn, ctx, stack, verified, diags);
                        }
                    }
                }
            }
        }
    }
}

fn check_gpu_expr(
    expr: &Expr,
    root_fn: &str,
    ctx: &GpuCheckCtx<'_>,
    stack: &mut Vec<String>,
    verified: &mut BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    match expr {
        Expr::Int { .. }
        | Expr::Float { .. }
        | Expr::Bool { .. }
        | Expr::Null { .. }
        | Expr::Ident { .. } => {}
        Expr::Str { line, .. } => {
            diags.push(e022(ctx.file, *line, root_fn, "heap string allocation"));
        }
        Expr::List { line, .. } => {
            diags.push(e022(ctx.file, *line, root_fn, "heap list allocation"));
        }
        Expr::Lambda { line, .. } => {
            diags.push(e022(ctx.file, *line, root_fn, "closure allocation"));
        }
        Expr::Record { fields, line } => {
            for f in fields {
                match f {
                    RecordFieldInit::Spread(_) => {
                        diags.push(e022(ctx.file, *line, root_fn, "record spread"));
                    }
                    RecordFieldInit::Field { value, .. } => {
                        check_gpu_expr(value, root_fn, ctx, stack, verified, diags);
                    }
                }
            }
        }
        Expr::Unary { expr: inner, .. }
        | Expr::As { expr: inner, .. }
        | Expr::Is { expr: inner, .. }
        | Expr::Field { value: inner, .. } => {
            check_gpu_expr(inner, root_fn, ctx, stack, verified, diags);
        }
        Expr::Binary { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::Pipe { left, right, .. } => {
            check_gpu_expr(left, root_fn, ctx, stack, verified, diags);
            check_gpu_expr(right, root_fn, ctx, stack, verified, diags);
        }
        Expr::Or { left, action, line } => {
            check_gpu_or(left, action, *line, root_fn, ctx, stack, verified, diags);
        }
        Expr::Index {
            value,
            indices,
            line,
        } => {
            check_gpu_expr(value, root_fn, ctx, stack, verified, diags);
            for item in indices {
                match item {
                    IndexItem::Single(idx) => {
                        check_gpu_expr(idx, root_fn, ctx, stack, verified, diags);
                    }
                    IndexItem::Slice { .. } => {
                        diags.push(e022(ctx.file, *line, root_fn, "slice allocation"));
                    }
                }
            }
        }
        Expr::For { kind, body, line } => {
            check_gpu_for(kind, body, *line, root_fn, ctx, stack, verified, diags);
        }
        Expr::Call { callee, args, line } => {
            check_gpu_call(callee, args, *line, root_fn, ctx, stack, verified, diags);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_gpu_or(
    left: &Expr,
    action: &OrAction,
    line: usize,
    root_fn: &str,
    ctx: &GpuCheckCtx<'_>,
    stack: &mut Vec<String>,
    verified: &mut BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    check_gpu_expr(left, root_fn, ctx, stack, verified, diags);
    match action {
        OrAction::Default(e) | OrAction::Return(Some(e)) => {
            check_gpu_expr(e, root_fn, ctx, stack, verified, diags);
        }
        OrAction::Exit(_) => diags.push(e022(ctx.file, line, root_fn, "exit")),
        OrAction::Return(None) | OrAction::Skip | OrAction::Stop => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn check_gpu_for(
    kind: &ForKind,
    body: &Block,
    line: usize,
    root_fn: &str,
    ctx: &GpuCheckCtx<'_>,
    stack: &mut Vec<String>,
    verified: &mut BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    match kind {
        ForKind::Each { iter, cap, .. } => {
            if cap.is_some() {
                diags.push(e022(ctx.file, line, root_fn, "cap loop"));
            }
            check_gpu_expr(iter, root_fn, ctx, stack, verified, diags);
        }
        ForKind::While(cond) => check_gpu_expr(cond, root_fn, ctx, stack, verified, diags),
        ForKind::Forever => {}
    }
    check_gpu_block(body, root_fn, ctx, stack, verified, diags);
}

#[allow(clippy::too_many_arguments)]
fn check_gpu_call(
    callee: &Expr,
    args: &[(bool, Expr)],
    line: usize,
    root_fn: &str,
    ctx: &GpuCheckCtx<'_>,
    stack: &mut Vec<String>,
    verified: &mut BTreeSet<String>,
    diags: &mut Vec<Diagnostic>,
) {
    for (is_spread, a) in args {
        if *is_spread {
            diags.push(e022(ctx.file, line, root_fn, "variadic spread"));
        }
        check_gpu_expr(a, root_fn, ctx, stack, verified, diags);
    }
    let Some(call_name) = callee_dotted_name(callee) else {
        diags.push(e022(ctx.file, line, root_fn, "indirect call"));
        return;
    };
    if ctx.extern_fns.contains(&call_name) {
        diags.push(e022(
            ctx.file,
            line,
            root_fn,
            &format!("extern fn '{call_name}'"),
        ));
        return;
    }
    if is_gpu_forbidden_call(&call_name) {
        diags.push(e022(
            ctx.file,
            line,
            root_fn,
            &format!("IO, wait, or heap call '{call_name}'"),
        ));
        return;
    }
    if let Some(target_fd) = ctx.fn_map.get(&call_name) {
        if stack.iter().any(|s| s == &call_name) {
            diags.push(e022(ctx.file, line, root_fn, "recursion"));
            return;
        }
        if verified.insert(call_name.clone()) {
            stack.push(call_name);
            check_gpu_block(&target_fd.body, root_fn, ctx, stack, verified, diags);
            stack.pop();
        }
    } else if !is_gpu_allowed_builtin(&call_name) {
        // Check receiver expression for method calls on non-stdlib values.
        if let Expr::Field { value, field, .. } = callee {
            check_gpu_expr(value, root_fn, ctx, stack, verified, diags);
            if !matches!(field.as_str(), "abs" | "floor" | "ceil" | "round" | "sqrt") {
                diags.push(e022(
                    ctx.file,
                    line,
                    root_fn,
                    &format!("unsupported method '.{field}'"),
                ));
            }
        }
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
    ) || name.starts_with("math.")
        || name.starts_with("bits.")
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
            if callee_dotted_name(callee).as_deref() == Some("gpu.run")
                && let Some((_, Expr::Ident { name, .. })) = args.first()
                && ctx.fn_map.contains_key(name)
                && !ctx.gpu_fns.contains(name)
            {
                diags.push(Diagnostic::error(
                    "E022",
                    ctx.file,
                    *line,
                    format!("gpu.run needs a function marked @gpu (got '{name}')"),
                    "Only pure @gpu functions can run on the GPU.",
                    format!("Add @gpu above fn {name}."),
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

const TAINT_SQL: u8 = 0x01;
const TAINT_SHELL: u8 = 0x02;
const TAINT_FS: u8 = 0x04;
const TAINT_HTML: u8 = 0x08;
const TAINT_ALL: u8 = TAINT_SQL | TAINT_SHELL | TAINT_FS | TAINT_HTML;

struct SecCtx<'a> {
    fn_params: &'a BTreeMap<String, Vec<String>>,
    tainted_params: BTreeMap<String, BTreeMap<String, u8>>,
    fn_returns: BTreeMap<String, u8>,
    cfg: &'a ComplianceConfig,
    file: &'a str,
    diags: Vec<Diagnostic>,
}

fn unwrap_export(item: &Item) -> &Item {
    match item {
        Item::Export { item, .. } => item.as_ref(),
        other => other,
    }
}

fn bind_pattern_taint(pat: &Pattern, mask: u8, tainted: &mut BTreeMap<String, u8>) {
    match pat {
        Pattern::Ident(name) => {
            if mask != 0 {
                tainted.insert(name.clone(), mask);
            } else {
                tainted.remove(name);
            }
        }
        Pattern::List(items) => {
            for item in items {
                match item {
                    prpl_syntax::ast::ListPatItem::Item { pat, .. } => {
                        bind_pattern_taint(pat, mask, tainted);
                    }
                    prpl_syntax::ast::ListPatItem::Rest(name) => {
                        if mask != 0 {
                            tainted.insert(name.clone(), mask);
                        } else {
                            tainted.remove(name);
                        }
                    }
                }
            }
        }
        Pattern::Record(fields) => {
            for f in fields {
                match f {
                    prpl_syntax::ast::RecPatField::Field { pat, .. } => {
                        bind_pattern_taint(pat, mask, tainted);
                    }
                    prpl_syntax::ast::RecPatField::Rest(name) => {
                        if mask != 0 {
                            tainted.insert(name.clone(), mask);
                        } else {
                            tainted.remove(name);
                        }
                    }
                }
            }
        }
    }
}

fn target_root_ident(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Ident { name, .. } => Some(name.as_str()),
        Expr::Field { value, .. } | Expr::Index { value, .. } => target_root_ident(value),
        _ => None,
    }
}

fn merge_taint_maps(dst: &mut BTreeMap<String, u8>, src: &BTreeMap<String, u8>) {
    for (k, &v) in src {
        if v != 0 {
            *dst.entry(k.clone()).or_insert(0) |= v;
        }
    }
}

fn check_fn_security(
    fd: &FnDecl,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
    ret_taint: &mut u8,
) {
    for s in &fd.body.stmts {
        check_stmt_security(s, tainted, sec, Some(ret_taint));
    }
}

fn check_stmt_security(
    stmt: &Stmt,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
    mut ret_taint: Option<&mut u8>,
) {
    match stmt {
        Stmt::Let {
            pat, value, line, ..
        } => {
            let mask = eval_expr_security(value, tainted, sec);
            if let Pattern::Ident(name) = pat {
                check_secret_binding(name, value, *line, sec.file, &mut sec.diags);
            }
            bind_pattern_taint(pat, mask, tainted);
        }
        Stmt::Assign { target, value, .. } => {
            let mask = eval_expr_security(value, tainted, sec);
            if let Expr::Ident { name, .. } = target {
                if mask != 0 {
                    tainted.insert(name.clone(), mask);
                } else {
                    tainted.remove(name);
                }
            } else if let Some(root) = target_root_ident(target)
                && mask != 0
            {
                *tainted.entry(root.to_owned()).or_insert(0) |= mask;
            }
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            let _ = eval_expr_security(cond, tainted, sec);
            let mut then_t = tainted.clone();
            for s in &then_block.stmts {
                check_stmt_security(s, &mut then_t, sec, ret_taint.as_deref_mut());
            }
            if let Some(eb) = else_branch {
                let mut else_t = tainted.clone();
                match eb {
                    ElseBranch::Block(b) => {
                        for s in &b.stmts {
                            check_stmt_security(s, &mut else_t, sec, ret_taint.as_deref_mut());
                        }
                    }
                    ElseBranch::ElseIf(inner) => {
                        check_stmt_security(inner, &mut else_t, sec, ret_taint.as_deref_mut());
                    }
                }
                merge_taint_maps(tainted, &else_t);
            }
            merge_taint_maps(tainted, &then_t);
        }
        Stmt::Return {
            value: Some(expr), ..
        } => {
            let mask = eval_expr_security(expr, tainted, sec);
            if let Some(rt) = ret_taint {
                *rt |= mask;
            }
        }
        Stmt::Expr { expr, .. }
        | Stmt::Yield { value: expr, .. }
        | Stmt::Defer { expr, .. }
        | Stmt::Exit {
            message: Some(expr),
            ..
        } => {
            let _ = eval_expr_security(expr, tainted, sec);
        }
        _ => {}
    }
}

fn const_str_concat(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Str { parts, .. } => {
            let mut out = String::new();
            for p in parts {
                match p {
                    StrPart::Literal(s) => out.push_str(s),
                    StrPart::Interp(_) => return None,
                }
            }
            Some(out)
        }
        Expr::Binary {
            op: prpl_syntax::ast::BinOp::Add,
            left,
            right,
            ..
        } => Some(format!(
            "{}{}",
            const_str_concat(left)?,
            const_str_concat(right)?
        )),
        _ => None,
    }
}

fn eval_call_security(
    callee: &Expr,
    args: &[(bool, Expr)],
    line: usize,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
) -> u8 {
    let arg_masks: Vec<u8> = args
        .iter()
        .map(|(_, a)| eval_expr_security(a, tainted, sec))
        .collect();
    let combined_mask = arg_masks.iter().fold(0u8, |acc, &m| acc | m);
    if let Some(name) = callee_dotted_name(callee) {
        if let Some(pnames) = sec.fn_params.get(&name) {
            for (pname, &m) in pnames.iter().zip(arg_masks.iter()) {
                if m != 0 && !pname.is_empty() {
                    *sec.tainted_params
                        .entry(name.clone())
                        .or_default()
                        .entry(pname.clone())
                        .or_insert(0) |= m;
                }
            }
        }
        if is_weak_crypto_call(&name) || has_weak_crypto_arg(&name, args) {
            sec.diags.push(Diagnostic::error(
                "E036",
                sec.file,
                line,
                format!("weak cryptography '{name}' is forbidden"),
                "MD5, SHA-1, DES, RC4, and ECB are broken algorithms.",
                "Use SHA-256, BLAKE3, or AES-GCM instead.",
            ));
        }
        if is_taint_source(&name) {
            return TAINT_ALL;
        }
        let cleared = sanitizer_clear_mask(&name);
        if cleared != 0 {
            return combined_mask & !cleared;
        }
        let sink_req = taint_sink_mask(&name);
        if sink_req != 0 && (combined_mask & sink_req) != 0 && sec.cfg.taint != "off" {
            let diag = Diagnostic::error(
                "E016",
                sec.file,
                line,
                format!("tainted data reaches sensitive sink '{name}'"),
                "External data stays tainted across as validation until sanitized.",
                "Use a sink-specific sanitizer like db.query_with, os.run, fs.safe_path, or html.escape.",
            );
            sec.diags.push(if sec.cfg.taint == "warn" {
                Diagnostic::warning("W001", sec.file, line, diag.message, diag.why, diag.fix)
            } else {
                diag
            });
        }
        let fn_ret = sec.fn_returns.get(&name).copied().unwrap_or(0);
        return combined_mask | fn_ret;
    }
    let callee_mask = eval_expr_security(callee, tainted, sec);
    combined_mask | callee_mask
}

fn eval_expr_security(expr: &Expr, tainted: &mut BTreeMap<String, u8>, sec: &mut SecCtx<'_>) -> u8 {
    match expr {
        Expr::Ident { name, .. } => tainted.get(name).copied().unwrap_or(0),
        Expr::Str { parts, line, .. } => {
            let mut mask = 0u8;
            for p in parts {
                match p {
                    StrPart::Literal(lit) => {
                        check_secret_literal(lit, *line, sec.file, &mut sec.diags);
                    }
                    StrPart::Interp(inner) => mask |= eval_expr_security(inner, tainted, sec),
                }
            }
            mask
        }
        Expr::As { expr: inner, .. }
        | Expr::Is { expr: inner, .. }
        | Expr::Unary { expr: inner, .. }
        | Expr::Field { value: inner, .. } => eval_expr_security(inner, tainted, sec),
        Expr::Or { left, action, .. } => {
            let mut mask = eval_expr_security(left, tainted, sec);
            if let prpl_syntax::ast::OrAction::Default(fb)
            | prpl_syntax::ast::OrAction::Return(Some(fb))
            | prpl_syntax::ast::OrAction::Exit(Some(fb)) = action
            {
                mask |= eval_expr_security(fb, tainted, sec);
            }
            mask
        }
        Expr::Binary {
            left, right, line, ..
        } => {
            if let Some(joined) = const_str_concat(expr) {
                check_secret_literal(&joined, *line, sec.file, &mut sec.diags);
            }
            eval_expr_security(left, tainted, sec) | eval_expr_security(right, tainted, sec)
        }
        Expr::Pipe { left, right, .. }
        | Expr::Range {
            start: left,
            end: right,
            ..
        } => eval_expr_security(left, tainted, sec) | eval_expr_security(right, tainted, sec),
        Expr::Call { callee, args, line } => eval_call_security(callee, args, *line, tainted, sec),
        Expr::Int { .. } | Expr::Float { .. } | Expr::Bool { .. } | Expr::Null { .. } => 0,
        other => eval_compound_expr_security(other, tainted, sec),
    }
}

fn eval_compound_expr_security(
    expr: &Expr,
    tainted: &mut BTreeMap<String, u8>,
    sec: &mut SecCtx<'_>,
) -> u8 {
    match expr {
        Expr::List { items, .. } => items.iter().fold(0u8, |acc, (_, it)| {
            acc | eval_expr_security(it, tainted, sec)
        }),
        Expr::Record { fields, .. } => fields.iter().fold(0u8, |acc, f| match f {
            prpl_syntax::ast::RecordFieldInit::Spread(e)
            | prpl_syntax::ast::RecordFieldInit::Field { value: e, .. } => {
                acc | eval_expr_security(e, tainted, sec)
            }
        }),
        Expr::Index { value, indices, .. } => {
            let mut mask = eval_expr_security(value, tainted, sec);
            for idx in indices {
                match idx {
                    prpl_syntax::ast::IndexItem::Single(e) => {
                        mask |= eval_expr_security(e, tainted, sec);
                    }
                    prpl_syntax::ast::IndexItem::Slice { start, end, .. } => {
                        if let Some(s) = start {
                            mask |= eval_expr_security(s, tainted, sec);
                        }
                        if let Some(e) = end {
                            mask |= eval_expr_security(e, tainted, sec);
                        }
                    }
                }
            }
            mask
        }
        Expr::Lambda { body, .. } => match body {
            prpl_syntax::ast::LambdaBody::Expr(e) => eval_expr_security(e, tainted, sec),
            prpl_syntax::ast::LambdaBody::Block(b) => {
                let mut local = tainted.clone();
                let mut ret = 0u8;
                for s in &b.stmts {
                    check_stmt_security(s, &mut local, sec, Some(&mut ret));
                }
                ret
            }
        },
        Expr::For { kind, body, .. } => {
            let mut local = tainted.clone();
            match kind {
                prpl_syntax::ast::ForKind::Each { pat, iter, .. } => {
                    let it_mask = eval_expr_security(iter, &mut local, sec);
                    bind_pattern_taint(pat, it_mask, &mut local);
                }
                prpl_syntax::ast::ForKind::While(cond) => {
                    let _ = eval_expr_security(cond, &mut local, sec);
                }
                prpl_syntax::ast::ForKind::Forever => {}
            }
            for s in &body.stmts {
                check_stmt_security(s, &mut local, sec, None);
            }
            merge_taint_maps(tainted, &local);
            0
        }
        _ => 0,
    }
}

fn check_secret_literal(lit: &str, line: usize, file: &str, diags: &mut Vec<Diagnostic>) {
    let prefixes = [
        "sk_live_",
        "sk_test_",
        "AKIA",
        "ASIA",
        "ghp_",
        "gho_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "AIza",
        "-----BEGIN PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----BEGIN EC PRIVATE KEY-----",
        "-----BEGIN OPENSSH PRIVATE KEY-----",
    ];
    if prefixes.iter().any(|p| lit.contains(p)) {
        diags.push(Diagnostic::error(
            "E035",
            file,
            line,
            "hardcoded secret detected in source",
            "Secrets cannot appear in code and have no escape hatch.",
            "Load the secret at runtime using env(\"...\").",
        ));
    }
}

fn check_secret_binding(
    name: &str,
    value: &Expr,
    line: usize,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let lower = name.to_ascii_lowercase();
    let looks_secret = ["api_key", "secret", "password", "private_key", "auth_token"]
        .iter()
        .any(|k| lower.contains(k));
    if looks_secret
        && let Some(lit) = const_str_concat(value)
        && lit.len() >= 12
    {
        diags.push(Diagnostic::error(
            "E035",
            file,
            line,
            format!("hardcoded secret assigned to '{name}'"),
            "Secret literals are banned with zero escape hatches.",
            format!("Read '{name}' from env() instead of hardcoding it."),
        ));
    }
}

/// Extract a dotted call path like `"db.query"` or `"read"` from a callee expression.
pub fn callee_dotted_name(callee: &Expr) -> Option<String> {
    match callee {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::Field { value, field, .. } => {
            callee_dotted_name(value).map(|base| format!("{base}.{field}"))
        }
        _ => None,
    }
}

fn is_taint_source(name: &str) -> bool {
    matches!(
        name,
        "http.get" | "http.post" | "read" | "read_line" | "read_lines" | "read_chunks" | "env"
    )
}

fn sanitizer_clear_mask(name: &str) -> u8 {
    match name {
        "db.query_with" => TAINT_SQL,
        "os.run" => TAINT_SHELL,
        "fs.safe_path" => TAINT_FS,
        "html.escape" => TAINT_HTML,
        _ => 0,
    }
}

fn is_taint_sink(name: &str) -> bool {
    taint_sink_mask(name) != 0
}

fn taint_sink_mask(name: &str) -> u8 {
    match name {
        "db.query" => TAINT_SQL,
        "os.exec" | "testing.run" => TAINT_SHELL,
        "write" | "fs.write" | "write_csv" | "open" | "create" => TAINT_FS,
        "html.raw" => TAINT_HTML,
        _ => 0,
    }
}

fn is_weak_crypto_call(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "md4",
        "md5",
        "sha1",
        "des",
        "3des",
        "rc4",
        "ecb",
        "aes128ecb",
    ]
    .iter()
    .any(|w| lower == *w || lower.ends_with(&format!(".{w}")))
}

fn has_weak_crypto_arg(name: &str, args: &[(bool, Expr)]) -> bool {
    let lower = name.to_ascii_lowercase();
    if !(lower.contains("crypto") || lower.contains("hash") || lower.contains("cipher")) {
        return false;
    }
    args.iter().any(|(_, a)| {
        const_str_concat(a).is_some_and(|s| {
            let sl = s.to_ascii_lowercase();
            matches!(
                sl.as_str(),
                "md4" | "md5" | "sha1" | "sha-1" | "des" | "3des" | "rc4" | "ecb" | "aes128ecb"
            )
        })
    })
}

fn is_io_or_wait_call(name: &str) -> bool {
    matches!(
        name,
        "print" | "read" | "read_lines" | "read_chunks" | "write" | "sleep" | "open" | "create"
    ) || name.starts_with("http.")
        || name.starts_with("db.")
        || name.starts_with("fs.")
        || name.starts_with("os.")
}

fn count_complexity(block: &Block) -> usize {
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
            _ => {}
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

fn first_mutation_in_block(block: &Block) -> Option<usize> {
    for s in &block.stmts {
        match s {
            Stmt::Let {
                is_mut: true, line, ..
            }
            | Stmt::Assign { line, .. } => return Some(*line),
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
            _ => {}
        }
    }
    None
}

fn measure_nesting(block: &Block, depth: usize) -> usize {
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
            _ => {}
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

fn e022(file: &str, line: usize, fn_name: &str, forbidden: &str) -> Diagnostic {
    Diagnostic::error(
        "E022",
        file,
        line,
        format!("@gpu function '{fn_name}' cannot use {forbidden}"),
        "GPU kernels must stay pure with fixed buffers and zero IO.",
        "Move IO, allocation, or recursion outside the @gpu kernel.",
    )
}

/// Map of function name -> metrics, useful for callers inspecting complexity.
pub fn summarize_metrics(meta: &AstMetadata) -> BTreeMap<String, (usize, usize, usize)> {
    meta.functions
        .iter()
        .map(|f| (f.name.clone(), (f.lines, f.complexity, f.max_nesting)))
        .collect()
}
