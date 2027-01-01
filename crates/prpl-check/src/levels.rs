//! Progressive three-level feature gating (`E030`, `S-LVL-1..4`).

use prpl_diag::Diagnostic;
use prpl_syntax::ast::{Block, Decorator, ElseBranch, Expr, ForKind, Item, Program, Stmt};

/// Enforce PRPL progressive Levels 1 (Script), 2 (App), and 3 (System) (`E030`).
pub fn check_level_gates(program: &Program, level: u8, file: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for item in &program.items {
        check_item(item, level, file, &mut diags);
    }
    diags
}

fn check_item(item: &Item, level: u8, file: &str, diags: &mut Vec<Diagnostic>) {
    match item {
        Item::Use { path, line, .. } => {
            if matches!(path.as_str(), "std/pool" | "std/gpu") {
                require_level(level, 3, &format!("use `{path}`"), *line, file, diags);
            } else if matches!(path.as_str(), "std/board" | "std/queue" | "std/mem") {
                require_level(level, 2, &format!("use `{path}`"), *line, file, diags);
            }
        }
        Item::Export {
            decorators,
            item: inner,
            line,
        } => {
            require_level(level, 2, "export", *line, file, diags);
            check_decorators(decorators, level, file, diags);
            check_item(inner, level, file, diags);
        }
        Item::TypeDecl(td) => {
            check_decorators(&td.decorators, level, file, diags);
            if !td.tparams.is_empty() {
                require_level(level, 2, "generic type parameters", td.line, file, diags);
            }
        }
        Item::EnumDecl(ed) => {
            check_decorators(&ed.decorators, level, file, diags);
        }
        Item::FnDecl(fd) => {
            check_decorators(&fd.decorators, level, file, diags);
            if !fd.tparams.is_empty() {
                require_level(
                    level,
                    2,
                    "generic function parameters",
                    fd.line,
                    file,
                    diags,
                );
            }
            if fd.ret.as_ref().is_some_and(|r| r.is_yield) {
                require_level(level, 2, "yield generator", fd.line, file, diags);
            }
            check_block(&fd.body, level, file, diags);
        }
        Item::ExternDecl(ex) => {
            require_level(level, 3, "extern fn", ex.line, file, diags);
            check_decorators(&ex.decorators, level, file, diags);
        }
        Item::ProveDecl(pd) => {
            require_level(level, 2, "prove", pd.line, file, diags);
            check_decorators(&pd.decorators, level, file, diags);
            check_block(&pd.body, level, file, diags);
        }
        Item::TestDecl(td) => {
            check_decorators(&td.decorators, level, file, diags);
            check_block(&td.body, level, file, diags);
        }
        Item::Stmt(stmt) => check_stmt(stmt, level, file, diags),
    }
}

fn check_decorators(decs: &[Decorator], level: u8, file: &str, diags: &mut Vec<Diagnostic>) {
    for d in decs {
        match d.name.as_str() {
            "pack" | "align" | "pin" | "gpu" | "stage" | "allow_unsafe" | "checkpoint" => {
                require_level(level, 3, &format!("@{}", d.name), d.line, file, diags);
            }
            "idempotent" | "allow_mutation" | "ignore_metric" => {
                require_level(level, 2, &format!("@{}", d.name), d.line, file, diags);
            }
            _ => {}
        }
    }
}

fn check_block(block: &Block, level: u8, file: &str, diags: &mut Vec<Diagnostic>) {
    for stmt in &block.stmts {
        check_stmt(stmt, level, file, diags);
    }
}

fn check_stmt(stmt: &Stmt, level: u8, file: &str, diags: &mut Vec<Diagnostic>) {
    match stmt {
        Stmt::Let {
            decorators, value, ..
        } => {
            check_decorators(decorators, level, file, diags);
            check_expr(value, level, file, diags);
        }
        Stmt::Assign { target, value, .. } => {
            check_expr(target, level, file, diags);
            check_expr(value, level, file, diags);
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            check_expr(cond, level, file, diags);
            check_block(then_block, level, file, diags);
            if let Some(eb) = else_branch {
                match eb {
                    ElseBranch::ElseIf(inner) => check_stmt(inner, level, file, diags),
                    ElseBranch::Block(blk) => check_block(blk, level, file, diags),
                }
            }
        }
        Stmt::Yield { value, line } => {
            require_level(level, 2, "yield", *line, file, diags);
            check_expr(value, level, file, diags);
        }
        Stmt::Defer { expr, line } => {
            require_level(level, 2, "defer", *line, file, diags);
            check_expr(expr, level, file, diags);
        }
        Stmt::Return { value, .. } | Stmt::Exit { message: value, .. } => {
            if let Some(e) = value {
                check_expr(e, level, file, diags);
            }
        }
        Stmt::Expr { expr, .. } => check_expr(expr, level, file, diags),
        Stmt::Skip { .. } | Stmt::Stop { .. } => {}
    }
}

fn check_expr(expr: &Expr, level: u8, file: &str, diags: &mut Vec<Diagnostic>) {
    match expr {
        Expr::For { kind, body, line } => {
            if let ForKind::Each { iter, cap, .. } = kind {
                if cap.is_some() {
                    require_level(level, 2, "cap", *line, file, diags);
                }
                check_expr(iter, level, file, diags);
            } else if let ForKind::While(cond) = kind {
                check_expr(cond, level, file, diags);
            }
            check_block(body, level, file, diags);
        }
        Expr::Binary { left, right, .. } | Expr::Pipe { left, right, .. } => {
            check_expr(left, level, file, diags);
            check_expr(right, level, file, diags);
        }
        Expr::Call { callee, args, .. } => {
            check_expr(callee, level, file, diags);
            for (_, a) in args {
                check_expr(a, level, file, diags);
            }
        }
        Expr::Lambda { body, .. } => match body {
            prpl_syntax::ast::LambdaBody::Expr(e) => check_expr(e, level, file, diags),
            prpl_syntax::ast::LambdaBody::Block(b) => check_block(b, level, file, diags),
        },
        Expr::Or { left, .. } | Expr::Unary { expr: left, .. } | Expr::As { expr: left, .. } => {
            check_expr(left, level, file, diags);
        }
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
        | Expr::Field { .. }
        | Expr::Index { .. } => {}
    }
}

fn require_level(
    current: u8,
    needed: u8,
    feature: &str,
    line: usize,
    file: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if current < needed {
        diags.push(prpl_diag::checking::language_level(
            file, line, feature, needed, current,
        ));
    }
}
