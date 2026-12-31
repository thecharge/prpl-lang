//! Expression rendering and `prove` SVA extraction for `prpl-backend-hdl`.

use prpl_syntax::ast::{Block, ElseBranch, Expr, IsTarget, Pattern, Stmt, UnaryOp};
use std::collections::BTreeMap;

/// Shared rendering context for PRPL-to-`SystemVerilog` expression lowering.
pub(crate) struct ExprRenderCtx<'a> {
    pub state_ty: Option<&'a str>,
    pub state_var: Option<&'a str>,
    pub enums: &'a BTreeMap<String, Vec<String>>,
    pub env: &'a BTreeMap<String, (String, Vec<String>)>,
}

impl<'a> ExprRenderCtx<'a> {
    pub(crate) fn new(
        state_ty: Option<&'a str>,
        state_var: Option<&'a str>,
        enums: &'a BTreeMap<String, Vec<String>>,
        env: &'a BTreeMap<String, (String, Vec<String>)>,
    ) -> Self {
        Self {
            state_ty,
            state_var,
            enums,
            env,
        }
    }
}

/// Lower a PRPL expression to a `SystemVerilog` expression string and referenced signal names.
pub(crate) fn render_expr(expr: &Expr, ctx: &ExprRenderCtx<'_>) -> (String, Vec<String>) {
    match expr {
        Expr::Int { value: n, .. } => (format!("{n}"), Vec::new()),
        Expr::Bool { value: b, .. } => (if *b { "1'b1" } else { "1'b0" }.to_owned(), Vec::new()),
        Expr::Ident { name, .. } => render_ident(name, ctx),
        Expr::Field { value, field, .. } => render_field(value, field, ctx),
        Expr::Unary {
            op, expr: inner, ..
        } => render_unary(*op, inner, ctx),
        Expr::Binary {
            op, left, right, ..
        } => {
            let (l, mut dl) = render_expr(left, ctx);
            let (r, dr) = render_expr(right, ctx);
            dl.extend(dr);
            let sv_op = sv_binary_op(&format!("{op:?}"));
            (format!("({l} {sv_op} {r})"), dl)
        }
        Expr::Is {
            expr: inner,
            target,
            ..
        } => render_is(inner, target, ctx),
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            let (c, mut deps) = render_expr(cond, ctx);
            let (t, dt) = render_expr(then_expr, ctx);
            let (e, de) = render_expr(else_expr, ctx);
            deps.extend(dt);
            deps.extend(de);
            (format!("({c} ? {t} : {e})"), deps)
        }
        Expr::Call { callee, args, .. } => render_call(callee, args, ctx),
        _ => ("'0".to_owned(), Vec::new()),
    }
}

fn render_ident(name: &str, ctx: &ExprRenderCtx<'_>) -> (String, Vec<String>) {
    if let Some(bound) = ctx.env.get(name) {
        return bound.clone();
    }
    if name == "state"
        && let Some(sv_state) = ctx.state_var
    {
        return (sv_state.to_owned(), vec![sv_state.to_owned()]);
    }
    if let Some(st) = ctx.state_ty
        && let Some(pos) = enum_variant_index(ctx.enums, st, name)
    {
        return (format!("{pos}"), Vec::new());
    }
    (name.to_owned(), vec![name.to_owned()])
}

fn render_field(value: &Expr, field: &str, ctx: &ExprRenderCtx<'_>) -> (String, Vec<String>) {
    if let Expr::Ident { name, .. } = value
        && let Some(pos) = enum_variant_index(ctx.enums, name, field)
    {
        return (format!("{pos}"), Vec::new());
    }
    let (base, deps) = render_expr(value, ctx);
    (format!("{base}.{field}"), deps)
}

fn render_unary(op: UnaryOp, inner: &Expr, ctx: &ExprRenderCtx<'_>) -> (String, Vec<String>) {
    let (sv, deps) = render_expr(inner, ctx);
    let prefix = match op {
        UnaryOp::Neg => "-",
        UnaryOp::Not => "!",
        UnaryOp::Complement => "~",
    };
    (format!("{prefix}({sv})"), deps)
}

fn render_is(inner: &Expr, target: &IsTarget, ctx: &ExprRenderCtx<'_>) -> (String, Vec<String>) {
    let (lhs, deps) = render_expr(inner, ctx);
    match target {
        IsTarget::Null => (format!("({lhs} == '0)"), deps),
        IsTarget::Named { path, .. } => {
            let resolved = match path.as_slice() {
                [enum_name, variant] => enum_variant_index(ctx.enums, enum_name, variant),
                [variant] => ctx
                    .state_ty
                    .and_then(|st| enum_variant_index(ctx.enums, st, variant)),
                _ => None,
            };
            if let Some(idx) = resolved {
                (format!("({lhs} == {idx})"), deps)
            } else {
                (format!("({lhs} == {})", path.join("_")), deps)
            }
        }
    }
}

fn render_call(
    callee: &Expr,
    args: &[(bool, Expr)],
    ctx: &ExprRenderCtx<'_>,
) -> (String, Vec<String>) {
    if let Expr::Ident { name, .. } = callee
        && name == "assert"
        && let Some((_, arg)) = args.first()
    {
        return render_expr(arg, ctx);
    }
    let (fn_name, _) = render_expr(callee, ctx);
    let mut rendered_args = Vec::with_capacity(args.len());
    let mut deps = Vec::new();
    for (_, arg) in args {
        let (a_sv, a_deps) = render_expr(arg, ctx);
        rendered_args.push(a_sv);
        deps.extend(a_deps);
    }
    (format!("{fn_name}({})", rendered_args.join(", ")), deps)
}

fn enum_variant_index(
    enums: &BTreeMap<String, Vec<String>>,
    enum_name: &str,
    variant: &str,
) -> Option<usize> {
    enums
        .get(enum_name)
        .and_then(|vs| vs.iter().position(|v| v == variant))
}

fn sv_binary_op(op_debug: &str) -> &'static str {
    const TABLE: &[(&str, &str)] = &[
        ("Add", "+"),
        ("Sub", "-"),
        ("Mul", "*"),
        ("Div", "/"),
        ("Mod", "%"),
        ("BitAnd", "&"),
        ("BitOr", "|"),
        ("BitXor", "^"),
        ("Shl", "<<"),
        ("Shr", ">>"),
        ("Eq", "=="),
        ("Ne", "!="),
        ("Lt", "<"),
        ("Le", "<="),
        ("Gt", ">"),
        ("Ge", ">="),
        ("And", "&&"),
        ("Or", "||"),
    ];
    TABLE
        .iter()
        .find(|&&(k, _)| k == op_debug)
        .map_or("+", |&(_, v)| v)
}

pub(crate) fn pattern_ident(pat: &Pattern) -> String {
    match pat {
        Pattern::Ident(s) => s.clone(),
        Pattern::Record(_) | Pattern::List(_) => "arg".to_owned(),
    }
}

fn is_any_call(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Call { callee, .. }
            if matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "any")
    )
}

/// Extract real SVA property expressions from a `prove { ... }` block.
///
/// Handles `let` bindings (substituting expressions or preserving `any()` symbolic names),
/// `if cond { ... } else { ... }` guards (lowered to `cond |-> prop`), and `assert(pred, ...)`.
pub(crate) fn collect_prove_assertions(
    block: &Block,
    enums: &BTreeMap<String, Vec<String>>,
    env: &mut BTreeMap<String, (String, Vec<String>)>,
    guards: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    for stmt in &block.stmts {
        collect_prove_stmt(stmt, enums, env, guards, out);
    }
}

fn collect_prove_stmt(
    stmt: &Stmt,
    enums: &BTreeMap<String, Vec<String>>,
    env: &mut BTreeMap<String, (String, Vec<String>)>,
    guards: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    match stmt {
        Stmt::Let { pat, value, .. } => {
            let name = pattern_ident(pat);
            if is_any_call(value) {
                env.insert(name.clone(), (name.clone(), vec![name]));
            } else {
                let rendered = render_expr(value, &ExprRenderCtx::new(None, None, enums, env));
                env.insert(name, rendered);
            }
        }
        Stmt::If {
            cond,
            then_block,
            else_branch,
            ..
        } => {
            let (cond_sv, _) = render_expr(cond, &ExprRenderCtx::new(None, None, enums, env));
            let mut then_env = env.clone();
            guards.push(cond_sv.clone());
            collect_prove_assertions(then_block, enums, &mut then_env, guards, out);
            guards.pop();
            if let Some(eb) = else_branch {
                let mut else_env = env.clone();
                guards.push(format!("!({cond_sv})"));
                match eb {
                    ElseBranch::Block(b) => {
                        collect_prove_assertions(b, enums, &mut else_env, guards, out);
                    }
                    ElseBranch::ElseIf(next) => {
                        collect_prove_stmt(next, enums, &mut else_env, guards, out);
                    }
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
                let (pred_sv, _) = render_expr(pred, &ExprRenderCtx::new(None, None, enums, env));
                let sva = if guards.is_empty() {
                    pred_sv
                } else {
                    format!("{} |-> {pred_sv}", guards.join(" && "))
                };
                out.push(sva);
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
