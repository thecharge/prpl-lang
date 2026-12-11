//! Compliance, taint, security, `@gpu` purity, `@idempotent`, and `prpl ast --json`
//! passes (`E016`–`E019`, `E021`, `E022`, `E035`, `E036`, `S-CMP-1..6`, `S-SEC-1..5`, `S-TOOL-3`).

use prpl_diag::Diagnostic;
use prpl_pkg::ComplianceConfig;
use prpl_syntax::ast::{
    Block, Decorator, ElseBranch, Expr, FnDecl, ForKind, Item, Pattern, Program, Stmt, StrPart,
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
    let mut diags = Vec::new();
    let mut fn_metas = Vec::new();
    let mut types = Vec::new();
    let mut hatches = Vec::new();

    for item in &program.items {
        inspect_item(
            item,
            false,
            cfg,
            file,
            &mut fn_metas,
            &mut types,
            &mut hatches,
            &mut diags,
        );
    }

    if hatches.len() > cfg.max_escape_hatches {
        diags.push(Diagnostic::error(
            "E019",
            file,
            hatches[cfg.max_escape_hatches].line,
            format!(
                "package uses {} escape hatches (limit {})",
                hatches.len(),
                cfg.max_escape_hatches
            ),
            "Escape hatches are strictly budgeted per package.",
            "Remove unnecessary escape hatches or refactor the flagged code.",
        ));
    }

    // Run taint, secret, and weak-crypto checks across top-level statements and functions.
    let mut top_tainted = BTreeSet::new();
    for item in &program.items {
        match item {
            Item::Stmt(s) => check_stmt_security(s, &mut top_tainted, cfg, file, &mut diags),
            Item::FnDecl(f) => check_fn_security(f, cfg, file, &mut diags),
            Item::Export { item: inner, .. } => {
                if let Item::FnDecl(f) = inner.as_ref() {
                    check_fn_security(f, cfg, file, &mut diags);
                } else if let Item::Stmt(s) = inner.as_ref() {
                    check_stmt_security(s, &mut top_tainted, cfg, file, &mut diags);
                }
            }
            Item::TestDecl(t) => {
                let mut local = BTreeSet::new();
                for s in &t.body.stmts {
                    check_stmt_security(s, &mut local, cfg, file, &mut diags);
                }
            }
            _ => {}
        }
    }

    let meta = AstMetadata {
        file: file.to_owned(),
        functions: fn_metas,
        types,
        escape_hatches: hatches,
    };
    (meta, diags)
}

/// Serialize [`AstMetadata`] as canonical pretty JSON (`prpl ast --json`, `S-TOOL-3`).
pub fn ast_metadata_to_json(meta: &AstMetadata) -> String {
    serde_json::to_string_pretty(meta).unwrap_or_else(|_| "{}".to_owned())
}

#[allow(clippy::too_many_arguments)]
fn inspect_item(
    item: &Item,
    exported: bool,
    cfg: &ComplianceConfig,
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
            inspect_item(inner, true, cfg, file, fn_metas, types, hatches, diags);
        }
        Item::TypeDecl(td) => {
            collect_escape_hatches(&td.decorators, file, hatches, diags);
            types.push(td.name.clone());
        }
        Item::EnumDecl(ed) => {
            collect_escape_hatches(&ed.decorators, file, hatches, diags);
            types.push(ed.name.clone());
        }
        Item::FnDecl(fd) => {
            collect_escape_hatches(&fd.decorators, file, hatches, diags);
            let meta = check_fn_metrics_and_decorators(fd, exported, cfg, file, diags);
            fn_metas.push(meta);
        }
        Item::Stmt(Stmt::Let { decorators, .. }) => {
            collect_escape_hatches(decorators, file, hatches, diags);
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

fn check_fn_metrics_and_decorators(
    fd: &FnDecl,
    exported: bool,
    cfg: &ComplianceConfig,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) -> FnMetadata {
    let lines = fd.end_line.saturating_sub(fd.line) + 1;
    let complexity = 1 + count_complexity(&fd.body);
    let max_nesting = measure_nesting(&fd.body, 0);
    let dec_names: Vec<String> = fd.decorators.iter().map(|d| d.name.clone()).collect();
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

    // @gpu purity check (E022, S-L3-5).
    if dec_names.iter().any(|n| n == "gpu") {
        check_gpu_purity(fd, file, diags);
    }

    FnMetadata {
        name: fd.name.clone(),
        line: fd.line,
        lines,
        complexity,
        max_nesting,
        decorators: dec_names,
        exported,
    }
}

fn check_gpu_purity(fd: &FnDecl, file: &str, diags: &mut Vec<Diagnostic>) {
    check_gpu_block(&fd.body, &fd.name, file, diags);
}

fn check_gpu_block(block: &Block, fn_name: &str, file: &str, diags: &mut Vec<Diagnostic>) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Yield { line, .. } => diags.push(e022(file, *line, fn_name, "yield")),
            Stmt::Let { value, .. }
            | Stmt::Expr { expr: value, .. }
            | Stmt::Defer { expr: value, .. } => check_gpu_expr(value, fn_name, file, diags),
            Stmt::Assign { target, value, .. } => {
                check_gpu_expr(target, fn_name, file, diags);
                check_gpu_expr(value, fn_name, file, diags);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                check_gpu_expr(cond, fn_name, file, diags);
                check_gpu_block(then_block, fn_name, file, diags);
                if let Some(eb) = else_branch {
                    match eb {
                        ElseBranch::Block(b) => check_gpu_block(b, fn_name, file, diags),
                        ElseBranch::ElseIf(inner) => {
                            let tmp = Block {
                                stmts: vec![(**inner).clone()],
                                line: block.line,
                                end_line: block.end_line,
                            };
                            check_gpu_block(&tmp, fn_name, file, diags);
                        }
                    }
                }
            }
            Stmt::Return { value: Some(v), .. }
            | Stmt::Exit {
                message: Some(v), ..
            } => {
                check_gpu_expr(v, fn_name, file, diags);
            }
            _ => {}
        }
    }
}

fn check_gpu_expr(expr: &Expr, fn_name: &str, file: &str, diags: &mut Vec<Diagnostic>) {
    match expr {
        Expr::List { line, .. } => diags.push(e022(file, *line, fn_name, "heap list allocation")),
        Expr::Call { callee, args, line } => {
            if let Some(call_name) = callee_dotted_name(callee) {
                if call_name == fn_name {
                    diags.push(e022(file, *line, fn_name, "recursion"));
                } else if is_io_or_wait_call(&call_name) {
                    diags.push(e022(
                        file,
                        *line,
                        fn_name,
                        &format!("IO or wait '{call_name}'"),
                    ));
                }
            }
            for (_, a) in args {
                check_gpu_expr(a, fn_name, file, diags);
            }
        }
        Expr::For { kind, body, line } => {
            if let ForKind::Each { cap: Some(_), .. } = kind {
                diags.push(e022(file, *line, fn_name, "cap loop"));
            }
            check_gpu_block(body, fn_name, file, diags);
        }
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            check_gpu_expr(left, fn_name, file, diags);
            check_gpu_expr(right, fn_name, file, diags);
        }
        _ => {}
    }
}

fn check_fn_security(fd: &FnDecl, cfg: &ComplianceConfig, file: &str, diags: &mut Vec<Diagnostic>) {
    let mut tainted = BTreeSet::new();
    for s in &fd.body.stmts {
        check_stmt_security(s, &mut tainted, cfg, file, diags);
    }
}

fn check_stmt_security(
    stmt: &Stmt,
    tainted: &mut BTreeSet<String>,
    cfg: &ComplianceConfig,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    match stmt {
        Stmt::Let {
            pat, value, line, ..
        } => {
            let is_tainted = eval_expr_security(value, tainted, cfg, file, diags);
            if let Pattern::Ident(name) = pat {
                check_secret_binding(name, value, *line, file, diags);
                if is_tainted {
                    tainted.insert(name.clone());
                } else {
                    tainted.remove(name);
                }
            }
        }
        Stmt::Assign { target, value, .. } => {
            let is_tainted = eval_expr_security(value, tainted, cfg, file, diags);
            if let Expr::Ident { name, .. } = target {
                if is_tainted {
                    tainted.insert(name.clone());
                } else {
                    tainted.remove(name);
                }
            }
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            let _ = eval_expr_security(cond, tainted, cfg, file, diags);
            let mut then_t = tainted.clone();
            for s in &then_block.stmts {
                check_stmt_security(s, &mut then_t, cfg, file, diags);
            }
            if let Some(eb) = else_branch {
                let mut else_t = tainted.clone();
                match eb {
                    ElseBranch::Block(b) => {
                        for s in &b.stmts {
                            check_stmt_security(s, &mut else_t, cfg, file, diags);
                        }
                    }
                    ElseBranch::ElseIf(inner) => {
                        check_stmt_security(inner, &mut else_t, cfg, file, diags);
                    }
                }
                tainted.extend(else_t);
            }
            tainted.extend(then_t);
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
        } => {
            let _ = eval_expr_security(expr, tainted, cfg, file, diags);
        }
        _ => {}
    }
}

fn eval_expr_security(
    expr: &Expr,
    tainted: &BTreeSet<String>,
    cfg: &ComplianceConfig,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) -> bool {
    match expr {
        Expr::Ident { name, .. } => tainted.contains(name),
        Expr::Str { parts, line, .. } => {
            let mut any_tainted = false;
            for p in parts {
                match p {
                    StrPart::Literal(lit) => check_secret_literal(lit, *line, file, diags),
                    StrPart::Interp(inner) => {
                        if eval_expr_security(inner, tainted, cfg, file, diags) {
                            any_tainted = true;
                        }
                    }
                }
            }
            any_tainted
        }
        // Taint persists across `as T` validation (S-TYP-27)!
        Expr::As { expr: inner, .. }
        | Expr::Unary { expr: inner, .. }
        | Expr::Field { value: inner, .. }
        | Expr::Or { left: inner, .. } => eval_expr_security(inner, tainted, cfg, file, diags),
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            let lt = eval_expr_security(left, tainted, cfg, file, diags);
            let rt = eval_expr_security(right, tainted, cfg, file, diags);
            lt || rt
        }
        Expr::Call { callee, args, line } => {
            let arg_tainted: Vec<bool> = args
                .iter()
                .map(|(_, a)| eval_expr_security(a, tainted, cfg, file, diags))
                .collect();
            let any_arg_tainted = arg_tainted.iter().any(|&b| b);
            if let Some(name) = callee_dotted_name(callee) {
                if is_weak_crypto_call(&name) {
                    diags.push(Diagnostic::error(
                        "E036",
                        file,
                        *line,
                        format!("weak cryptography '{name}' is forbidden"),
                        "MD5, SHA-1, DES, RC4, and ECB are broken algorithms.",
                        "Use SHA-256, BLAKE3, or AES-GCM instead.",
                    ));
                }
                if is_taint_source(&name) {
                    return true;
                }
                if is_taint_sanitizer(&name) {
                    return false;
                }
                if is_taint_sink(&name) && any_arg_tainted && cfg.taint != "off" {
                    let diag = Diagnostic::error(
                        "E016",
                        file,
                        *line,
                        format!("tainted data reaches sensitive sink '{name}'"),
                        "External data stays tainted across as validation until sanitized.",
                        "Use a sanitizer like db.query_with, os.run, fs.safe_path, or html.escape.",
                    );
                    diags.push(if cfg.taint == "warn" {
                        Diagnostic::warning("W001", file, *line, diag.message, diag.why, diag.fix)
                    } else {
                        diag
                    });
                }
            }
            any_arg_tainted
        }
        Expr::For { body, .. } => {
            let mut local = tainted.clone();
            for s in &body.stmts {
                check_stmt_security(s, &mut local, cfg, file, diags);
            }
            false
        }
        _ => false,
    }
}

fn check_secret_literal(lit: &str, line: usize, file: &str, diags: &mut Vec<Diagnostic>) {
    let prefixes = [
        "sk_live_",
        "AKIA",
        "ghp_",
        "-----BEGIN PRIVATE KEY-----",
        "-----BEGIN RSA PRIVATE KEY-----",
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
        && let Expr::Str { parts, .. } = value
        && let [StrPart::Literal(lit)] = parts.as_slice()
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
        "http.get" | "http.post" | "read" | "read_line" | "env"
    )
}

fn is_taint_sanitizer(name: &str) -> bool {
    matches!(
        name,
        "db.query_with" | "os.run" | "fs.safe_path" | "html.escape"
    )
}

fn is_taint_sink(name: &str) -> bool {
    matches!(
        name,
        "db.query" | "os.exec" | "write" | "fs.write" | "html.raw"
    )
}

fn is_weak_crypto_call(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["md5", "sha1", "des", "rc4", "ecb"]
        .iter()
        .any(|w| lower == *w || lower.ends_with(&format!(".{w}")))
}

fn is_io_or_wait_call(name: &str) -> bool {
    matches!(
        name,
        "print" | "read" | "write" | "sleep" | "open" | "create"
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
                then_block,
                else_branch,
                ..
            } => {
                c += 1 + count_complexity(then_block);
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
            Stmt::Expr {
                expr: Expr::For { body, .. },
                ..
            } => c += 1 + count_complexity(body),
            _ => {}
        }
    }
    c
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
