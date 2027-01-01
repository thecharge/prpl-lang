//! Lowering of PRPL `prove { ... }` blocks into Yosys-0.33-compatible formal assertions
//! bound strictly to emitted RTL net/port names.

use crate::ir::HdlDiagnostic;
use crate::lower_expr::{enum_variant_index, pattern_ident, render_int_literal, sv_binary_op};
use prpl_syntax::ast::{Block, ElseBranch, Expr, IsTarget, Stmt, UnaryOp};
use std::collections::{BTreeMap, BTreeSet};

/// Emitted RTL signature of a lowered PRPL function, used to bind `prove` calls to ports/signals.
#[derive(Debug, Clone)]
pub(crate) struct LoweredFnSig {
    /// Emitted net/port name for each non-clock parameter in positional order.
    pub param_nets: Vec<String>,
    /// Emitted output port name (`<fn>_out` or `<fn>_next`).
    pub out_net: String,
}

/// One formal assertion lowered from a `prove` block, with all identifiers bound to emitted nets.
#[derive(Debug, Clone)]
pub(crate) struct LoweredAssertion {
    pub guard: Option<String>,
    pub expr: String,
}

#[derive(Debug, Clone)]
struct BoundExpr {
    sv: String,
    deps: Vec<String>,
    extra_guards: Vec<String>,
}

#[derive(Clone, Copy)]
enum GuardAst<'a> {
    Pos(&'a Expr),
    Neg(&'a Expr),
}

#[derive(Debug, Clone, Default)]
struct ProveEnv {
    symbolic_vars: BTreeSet<String>,
    sym_bindings: BTreeMap<String, String>,
    let_bindings: BTreeMap<String, BoundExpr>,
}

pub(crate) struct ProveLowerCtx<'a> {
    pub prove_name: &'a str,
    pub enums: &'a BTreeMap<String, Vec<String>>,
    pub fn_sigs: &'a BTreeMap<String, LoweredFnSig>,
    pub declared_nets: &'a BTreeSet<String>,
    pub diags: &'a mut Vec<HdlDiagnostic>,
}

/// Lower all `assert(...)` obligations in `block` to RTL-net-bound formal assertions.
pub(crate) fn lower_prove_block(
    block: &Block,
    ctx: &mut ProveLowerCtx<'_>,
) -> Vec<LoweredAssertion> {
    let mut env = ProveEnv::default();
    let mut guards = Vec::new();
    let mut out = Vec::new();
    collect_block(block, &mut env, &mut guards, &mut out, ctx);
    out
}

fn collect_block<'a>(
    block: &'a Block,
    env: &mut ProveEnv,
    guards: &mut Vec<GuardAst<'a>>,
    out: &mut Vec<LoweredAssertion>,
    ctx: &mut ProveLowerCtx<'_>,
) {
    for stmt in &block.stmts {
        collect_stmt(stmt, env, guards, out, ctx);
    }
}

fn collect_stmt<'a>(
    stmt: &'a Stmt,
    env: &mut ProveEnv,
    guards: &mut Vec<GuardAst<'a>>,
    out: &mut Vec<LoweredAssertion>,
    ctx: &mut ProveLowerCtx<'_>,
) {
    match stmt {
        Stmt::Let { pat, value, .. } => lower_prove_let(pat, value, env, ctx),
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            let mut then_env = env.clone();
            guards.push(GuardAst::Pos(cond));
            collect_block(then_block, &mut then_env, guards, out, ctx);
            guards.pop();
            if let Some(eb) = else_branch {
                let mut else_env = env.clone();
                guards.push(GuardAst::Neg(cond));
                match eb {
                    ElseBranch::Block(b) => collect_block(b, &mut else_env, guards, out, ctx),
                    ElseBranch::ElseIf(next) => collect_stmt(next, &mut else_env, guards, out, ctx),
                }
                guards.pop();
            }
        }
        Stmt::Expr { expr, .. } => {
            if let Expr::Call { callee, args, .. } = expr
                && let Expr::Ident { name, .. } = callee.as_ref()
                && name == "assert"
                && let Some((_, pred)) = args.first()
            {
                emit_prove_assert(pred, env, guards, out, ctx);
            }
        }
        Stmt::Assign { .. }
        | Stmt::Return { .. }
        | Stmt::Yield { .. }
        | Stmt::Defer { .. }
        | Stmt::Exit { .. }
        | Stmt::Skip { .. }
        | Stmt::Stop { .. } => {}
    }
}

fn is_any_call(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { callee, .. }
            if matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "any")
    )
}

fn lower_prove_let(
    pat: &prpl_syntax::ast::Pattern,
    value: &Expr,
    env: &mut ProveEnv,
    ctx: &mut ProveLowerCtx<'_>,
) {
    let name = pattern_ident(pat);
    if is_any_call(value) {
        env.symbolic_vars.insert(name.clone());
        if ctx.declared_nets.contains(&name) {
            env.sym_bindings.insert(name.clone(), name);
        }
        return;
    }
    let mut extra_guards = Vec::new();
    let Some((sv, deps)) = render_prove_expr(value, env, &mut extra_guards, ctx) else {
        return;
    };
    env.let_bindings.insert(
        name,
        BoundExpr {
            sv,
            deps,
            extra_guards,
        },
    );
}

fn emit_prove_assert(
    pred: &Expr,
    env: &mut ProveEnv,
    guards: &[GuardAst<'_>],
    out: &mut Vec<LoweredAssertion>,
    ctx: &mut ProveLowerCtx<'_>,
) {
    let mut extra_guards = Vec::new();
    let Some((pred_sv, mut all_deps)) = render_prove_expr(pred, env, &mut extra_guards, ctx) else {
        return;
    };
    let mut guard_parts = Vec::new();
    for g in guards {
        let mut g_extra = Vec::new();
        let ast = match g {
            GuardAst::Pos(e) | GuardAst::Neg(e) => *e,
        };
        let Some((g_sv, g_deps)) = render_prove_expr(ast, env, &mut g_extra, ctx) else {
            return;
        };
        all_deps.extend(g_deps);
        guard_parts.extend(g_extra);
        match g {
            GuardAst::Pos(_) => guard_parts.push(g_sv),
            GuardAst::Neg(_) => guard_parts.push(format!("!({g_sv})")),
        }
    }
    guard_parts.extend(extra_guards);

    if !validate_bound_nets(&all_deps, ctx) {
        return;
    }
    let guard = if guard_parts.is_empty() {
        None
    } else {
        Some(join_conjunction(&guard_parts))
    };
    out.push(LoweredAssertion {
        guard,
        expr: pred_sv,
    });
}

fn join_conjunction(parts: &[String]) -> String {
    let mut iter = parts.iter();
    let Some(first) = iter.next() else {
        return String::new();
    };
    iter.fold(first.clone(), |acc, item| format!("({acc} && {item})"))
}

fn validate_bound_nets(deps: &[String], ctx: &mut ProveLowerCtx<'_>) -> bool {
    let mut ok = true;
    let mut reported = BTreeSet::new();
    for dep in deps {
        if !ctx.declared_nets.contains(dep) && reported.insert(dep.clone()) {
            ctx.diags.push(HdlDiagnostic {
                code: "HDL007".to_owned(),
                message: format!(
                    "prove block `{}` references unbound identifier `{dep}` not present in emitted RTL ports/signals",
                    ctx.prove_name
                ),
            });
            ok = false;
        }
    }
    ok
}

fn render_prove_unary(
    op: UnaryOp,
    inner: &Expr,
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<(String, Vec<String>)> {
    let (sv, deps) = render_prove_expr(inner, env, extra_guards, ctx)?;
    let prefix = match op {
        UnaryOp::Neg => "-",
        UnaryOp::Not => "!",
        UnaryOp::Complement => "~",
    };
    Some((format!("{prefix}({sv})"), deps))
}

fn render_prove_binary(
    op: prpl_syntax::ast::BinOp,
    left: &Expr,
    right: &Expr,
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<(String, Vec<String>)> {
    let (l, mut dl) = render_prove_expr(left, env, extra_guards, ctx)?;
    let (r, dr) = render_prove_expr(right, env, extra_guards, ctx)?;
    dl.extend(dr);
    let sv_op = sv_binary_op(op);
    Some((format!("({l} {sv_op} {r})"), dl))
}

fn render_prove_ternary(
    cond: &Expr,
    then_expr: &Expr,
    else_expr: &Expr,
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<(String, Vec<String>)> {
    let (c, mut deps) = render_prove_expr(cond, env, extra_guards, ctx)?;
    let (t, dt) = render_prove_expr(then_expr, env, extra_guards, ctx)?;
    let (e, de) = render_prove_expr(else_expr, env, extra_guards, ctx)?;
    deps.extend(dt);
    deps.extend(de);
    Some((format!("({c} ? {t} : {e})"), deps))
}

fn render_prove_expr(
    expr: &Expr,
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<(String, Vec<String>)> {
    match expr {
        Expr::Int { value: n, .. } => Some((render_int_literal(*n), Vec::new())),
        Expr::Bool { value: b, .. } => {
            Some((if *b { "1'b1" } else { "1'b0" }.to_owned(), Vec::new()))
        }
        Expr::Ident { name, .. } => Some(render_prove_ident(name, env, extra_guards)),
        Expr::Field { value, field, .. } => {
            render_prove_field(value, field, env, extra_guards, ctx)
        }
        Expr::Unary {
            op, expr: inner, ..
        } => render_prove_unary(*op, inner, env, extra_guards, ctx),
        Expr::Binary {
            op, left, right, ..
        } => render_prove_binary(*op, left, right, env, extra_guards, ctx),
        Expr::Is {
            expr: inner,
            target,
            ..
        } => render_prove_is(inner, target, env, extra_guards, ctx),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => render_prove_ternary(cond, then_expr, else_expr, env, extra_guards, ctx),
        Expr::Call { callee, args, .. } => render_prove_call(callee, args, env, extra_guards, ctx),
        _ => {
            ctx.diags.push(HdlDiagnostic {
                code: "HDL007".to_owned(),
                message: format!(
                    "prove block `{}` contains unsupported expression for formal RTL lowering",
                    ctx.prove_name
                ),
            });
            None
        }
    }
}

fn render_prove_ident(
    name: &str,
    env: &ProveEnv,
    extra_guards: &mut Vec<String>,
) -> (String, Vec<String>) {
    if let Some(bound) = env.let_bindings.get(name) {
        extra_guards.extend(bound.extra_guards.iter().cloned());
        return (bound.sv.clone(), bound.deps.clone());
    }
    if let Some(port) = env.sym_bindings.get(name) {
        return (port.clone(), vec![port.clone()]);
    }
    (name.to_owned(), vec![name.to_owned()])
}

fn render_prove_field(
    value: &Expr,
    field: &str,
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<(String, Vec<String>)> {
    if let Expr::Ident { name, .. } = value
        && let Some(pos) = enum_variant_index(ctx.enums, name, field)
    {
        return Some((format!("{pos}"), Vec::new()));
    }
    let (base, deps) = render_prove_expr(value, env, extra_guards, ctx)?;
    Some((format!("{base}.{field}"), deps))
}

fn render_prove_is(
    inner: &Expr,
    target: &IsTarget,
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<(String, Vec<String>)> {
    let (lhs, deps) = render_prove_expr(inner, env, extra_guards, ctx)?;
    match target {
        IsTarget::Null => Some((format!("({lhs} == '0)"), deps)),
        IsTarget::Named { path, .. } => {
            let resolved = match path.as_slice() {
                [enum_name, variant] => enum_variant_index(ctx.enums, enum_name, variant),
                _ => None,
            };
            if let Some(idx) = resolved {
                Some((format!("({lhs} == {idx})"), deps))
            } else {
                Some((format!("({lhs} == {})", path.join("_")), deps))
            }
        }
    }
}

fn render_prove_call(
    callee: &Expr,
    args: &[(bool, Expr)],
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<(String, Vec<String>)> {
    let Expr::Ident { name, .. } = callee else {
        ctx.diags.push(HdlDiagnostic {
            code: "HDL007".to_owned(),
            message: format!(
                "prove block `{}` contains non-identifier function call not representable in formal RTL",
                ctx.prove_name
            ),
        });
        return None;
    };
    let Some(sig) = ctx.fn_sigs.get(name).cloned() else {
        ctx.diags.push(HdlDiagnostic {
            code: "HDL007".to_owned(),
            message: format!(
                "prove block `{}` calls unlowered PRPL function `{name}`; formal assertions must bind to emitted RTL ports/signals",
                ctx.prove_name
            ),
        });
        return None;
    };
    if args.len() != sig.param_nets.len() {
        ctx.diags.push(HdlDiagnostic {
            code: "HDL007".to_owned(),
            message: format!(
                "prove block `{}` calls `{name}` with {} args, expected {}",
                ctx.prove_name,
                args.len(),
                sig.param_nets.len()
            ),
        });
        return None;
    }

    let mut deps = vec![sig.out_net.clone()];
    for ((_, arg), port_net) in args.iter().zip(&sig.param_nets) {
        bind_call_arg(arg, port_net, env, extra_guards, &mut deps, ctx)?;
    }
    Some((sig.out_net, deps))
}

fn bind_call_arg(
    arg: &Expr,
    port_net: &str,
    env: &mut ProveEnv,
    extra_guards: &mut Vec<String>,
    deps: &mut Vec<String>,
    ctx: &mut ProveLowerCtx<'_>,
) -> Option<()> {
    if let Expr::Ident { name, .. } = arg
        && env.symbolic_vars.contains(name)
    {
        if let Some(existing) = env.sym_bindings.get(name) {
            if existing != port_net {
                extra_guards.push(format!("({port_net} == {existing})"));
                deps.push(port_net.to_owned());
                deps.push(existing.clone());
            }
        } else {
            env.sym_bindings.insert(name.clone(), port_net.to_owned());
        }
        return Some(());
    }
    let (arg_sv, arg_deps) = render_prove_expr(arg, env, extra_guards, ctx)?;
    if arg_sv != port_net {
        extra_guards.push(format!("({port_net} == {arg_sv})"));
        deps.push(port_net.to_owned());
        deps.extend(arg_deps);
    }
    Some(())
}

#[cfg(test)]
#[path = "lower_prove_tests.rs"]
mod tests;
