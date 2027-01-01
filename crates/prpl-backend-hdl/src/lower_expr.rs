//! Expression rendering for `prpl-backend-hdl`.

use prpl_syntax::ast::{BinOp, Expr, IsTarget, Pattern, UnaryOp};
use prpl_syntax::bitwise::BitOp;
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
        Expr::Int { value: n, .. } => (render_int_literal(*n), Vec::new()),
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
            let sv_op = sv_binary_op(*op);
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

pub(crate) fn render_int_literal(n: i64) -> String {
    if i32::try_from(n).is_ok() {
        format!("{n}")
    } else if n == i64::MIN {
        "64'sh8000000000000000".to_owned()
    } else if n < 0 {
        format!("-64'sd{}", n.unsigned_abs())
    } else {
        format!("64'sd{n}")
    }
}

pub(crate) fn enum_variant_index(
    enums: &BTreeMap<String, Vec<String>>,
    enum_name: &str,
    variant: &str,
) -> Option<usize> {
    enums
        .get(enum_name)
        .and_then(|vs| vs.iter().position(|v| v == variant))
}

pub(crate) const fn sv_binary_op(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Rem => "%",
        BinOp::Pow => "**",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Bit(bit) => sv_bit_op(bit),
    }
}

const fn sv_bit_op(op: BitOp) -> &'static str {
    match op {
        BitOp::And => "&",
        BitOp::Or => "|",
        BitOp::Xor => "^",
        BitOp::Shl | BitOp::LimitedLeft(_) => "<<",
        BitOp::Shr | BitOp::LimitedRight(_) => ">>>",
        BitOp::Ushr | BitOp::LimitedLogical(_) => ">>",
    }
}

pub(crate) fn pattern_ident(pat: &Pattern) -> String {
    match pat {
        Pattern::Ident(s) => s.clone(),
        Pattern::Record(_) | Pattern::List(_) => "arg".to_owned(),
    }
}
