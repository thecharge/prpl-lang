//! Bounded `for`-loop unrolling and recursive combinational `if`-branch lowering
//! for `prpl-backend-hdl`.

use crate::ir::{HdlCombBranch, HdlDiagnostic, HdlSignal};
use crate::lower_expr::{ExprRenderCtx, pattern_ident, render_expr};
use prpl_syntax::ast::{Block, ElseBranch, Expr, Stmt};
use std::collections::BTreeMap;

/// Lower one unrolled iteration `lane` of a bounded `for <var> in lo..hi { body }`.
///
/// Fails closed with `HDL004` if `body` is empty or contains an unsupported statement.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_for_body_iter(
    var: &str,
    lane: i64,
    body: &Block,
    state_ty: Option<&str>,
    state_var: Option<&str>,
    enums: &BTreeMap<String, Vec<String>>,
    outer_env: &BTreeMap<String, (String, Vec<String>)>,
    signals: &mut Vec<HdlSignal>,
    default_assigns: &mut BTreeMap<String, (String, Vec<String>)>,
) -> Result<(), HdlDiagnostic> {
    if body.stmts.is_empty() {
        return Err(HdlDiagnostic {
            code: "HDL004".to_owned(),
            message: "bounded hardware `for` loop body cannot be empty".to_owned(),
        });
    }
    let mut iter_env = outer_env.clone();
    iter_env.insert(var.to_owned(), (format!("8'd{lane}"), Vec::new()));
    for stmt in &body.stmts {
        match stmt {
            Stmt::Let { pat, value, .. } => {
                let raw_name = pattern_ident(pat);
                let clean = raw_name.trim_start_matches('_');
                let stem = if clean.is_empty() { "lane" } else { clean };
                let sig_name = format!("{stem}_{var}_{lane}");
                let rctx = ExprRenderCtx::new(state_ty, state_var, enums, &iter_env);
                let (rhs_sv, deps) = render_expr(value, &rctx);
                if !signals.iter().any(|s| s.name == sig_name) {
                    signals.push(HdlSignal {
                        name: sig_name.clone(),
                        width: 8,
                        signed: false,
                        clock_domain: None,
                        is_reg: false,
                    });
                }
                default_assigns.insert(sig_name.clone(), (rhs_sv.clone(), deps.clone()));
                iter_env.insert(raw_name, (rhs_sv, deps));
            }
            Stmt::Assign { target, value, .. } => {
                let Expr::Ident { name, .. } = target else {
                    return Err(HdlDiagnostic {
                        code: "HDL004".to_owned(),
                        message:
                            "bounded hardware `for` loop assignment target must be an identifier"
                                .to_owned(),
                    });
                };
                let rctx = ExprRenderCtx::new(state_ty, state_var, enums, &iter_env);
                let (rhs_sv, deps) = render_expr(value, &rctx);
                default_assigns.insert(name.clone(), (rhs_sv.clone(), deps.clone()));
                iter_env.insert(name.clone(), (rhs_sv, deps));
            }
            _ => {
                return Err(HdlDiagnostic {
                    code: "HDL004".to_owned(),
                    message: "unsupported statement inside bounded hardware `for` loop body"
                        .to_owned(),
                });
            }
        }
    }
    Ok(())
}

/// Context for recursive combinational `if`/block lowering without dropping nested branches.
pub(crate) struct CombLowerCtx<'a> {
    pub out_name: &'a str,
    pub state_ty: Option<&'a str>,
    pub state_var: Option<&'a str>,
    pub enums: &'a BTreeMap<String, Vec<String>>,
    pub branches: &'a mut Vec<HdlCombBranch>,
}

/// Combine an optional outer path guard with a nested branch condition.
pub(crate) fn combine_guard(outer: Option<&str>, cond: &str) -> String {
    match outer {
        Some(g) => format!("({g} && {cond})"),
        None => cond.to_owned(),
    }
}

/// Recursively lower a `then_block` or `else` block under `guard`, preserving all nested
/// `Stmt::If`, `Stmt::Let`, `Stmt::Assign`, and `Stmt::Return` statements.
pub(crate) fn lower_branch_block(
    block: &Block,
    guard: Option<&str>,
    env: &BTreeMap<String, (String, Vec<String>)>,
    ctx: &mut CombLowerCtx<'_>,
) {
    let mut local_env = env.clone();
    let mut pending_assigns: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    let mut emitted_terminal = false;

    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { pat, value, .. } => {
                let rctx = ExprRenderCtx::new(ctx.state_ty, ctx.state_var, ctx.enums, &local_env);
                local_env.insert(pattern_ident(pat), render_expr(value, &rctx));
            }
            Stmt::Assign {
                target: Expr::Ident { name, .. },
                value,
                ..
            } => {
                let rctx = ExprRenderCtx::new(ctx.state_ty, ctx.state_var, ctx.enums, &local_env);
                let rendered = render_expr(value, &rctx);
                local_env.insert(name.clone(), rendered.clone());
                pending_assigns.insert(name.clone(), rendered);
            }
            Stmt::If {
                cond,
                then_block,
                else_branch,
                ..
            } => {
                lower_nested_if_chain(
                    cond,
                    then_block,
                    else_branch.as_ref(),
                    guard,
                    &local_env,
                    &pending_assigns,
                    ctx,
                );
            }
            Stmt::Return {
                value: Some(expr), ..
            } => {
                let rctx = ExprRenderCtx::new(ctx.state_ty, ctx.state_var, ctx.enums, &local_env);
                let mut assigns = pending_assigns.clone();
                assigns.insert(ctx.out_name.to_owned(), render_expr(expr, &rctx));
                ctx.branches.push(HdlCombBranch {
                    cond: guard.map(str::to_owned),
                    assigns,
                });
                emitted_terminal = true;
            }
            Stmt::Assign { .. }
            | Stmt::Return { value: None, .. }
            | Stmt::Yield { .. }
            | Stmt::Defer { .. }
            | Stmt::Exit { .. }
            | Stmt::Skip { .. }
            | Stmt::Stop { .. }
            | Stmt::Expr { .. } => {}
        }
    }

    if !emitted_terminal && !pending_assigns.is_empty() {
        ctx.branches.push(HdlCombBranch {
            cond: guard.map(str::to_owned),
            assigns: pending_assigns,
        });
    }
}

/// Recursively lower an `if / else if / else` chain under an optional outer `guard`.
pub(crate) fn lower_nested_if_chain(
    cond: &Expr,
    then_block: &Block,
    else_branch: Option<&ElseBranch>,
    outer_guard: Option<&str>,
    env: &BTreeMap<String, (String, Vec<String>)>,
    inherited_assigns: &BTreeMap<String, (String, Vec<String>)>,
    ctx: &mut CombLowerCtx<'_>,
) {
    let (cond_sv, _) = render_expr(
        cond,
        &ExprRenderCtx::new(ctx.state_ty, ctx.state_var, ctx.enums, env),
    );
    let then_guard = combine_guard(outer_guard, &cond_sv);
    let start_len = ctx.branches.len();
    lower_branch_block(then_block, Some(&then_guard), env, ctx);
    for br in &mut ctx.branches[start_len..] {
        for (k, v) in inherited_assigns {
            br.assigns.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }

    match else_branch {
        Some(ElseBranch::ElseIf(next)) => {
            if let Stmt::If {
                cond: c2,
                then_block: tb2,
                else_branch: eb2,
                ..
            } = next.as_ref()
            {
                let neg_guard = combine_guard(outer_guard, &format!("!({cond_sv})"));
                let next_outer = outer_guard.map(|_| neg_guard.as_str());
                lower_nested_if_chain(
                    c2,
                    tb2,
                    eb2.as_ref(),
                    next_outer,
                    env,
                    inherited_assigns,
                    ctx,
                );
            }
        }
        Some(ElseBranch::Block(b)) => {
            let has_nested_if = b.stmts.iter().any(|s| matches!(s, Stmt::If { .. }));
            let else_start = ctx.branches.len();
            if outer_guard.is_none() && !has_nested_if {
                lower_branch_block(b, None, env, ctx);
            } else {
                let else_guard = combine_guard(outer_guard, &format!("!({cond_sv})"));
                lower_branch_block(b, Some(&else_guard), env, ctx);
            }
            for br in &mut ctx.branches[else_start..] {
                for (k, v) in inherited_assigns {
                    br.assigns.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
        }
        None => {}
    }
}
