//! Symbolic execution of the same range checks as concrete stores.
//! Only values representable by the current solver are eligible for proof.
use super::{SmtCtx, SymVal, bv_literal, check_scalar_range, unsupported, words};
use prpl_pir::PirBound;
use prpl_syntax::ast::LimitBound;
use prpl_syntax::bitwise::{IntFormat, Width};
use prpl_syntax::range_guard::{Guard, MAX_DEPTH, Node};
use prpl_syntax::record_contract::Entry;

pub(crate) fn evaluate(ctx: &mut SmtCtx<'_>, guard: &Guard, mut value: SymVal, pc: &str) -> SymVal {
    if visit(ctx, guard.nodes(), guard.root(), &mut value, pc, 0).is_none() {
        return unsupported(ctx);
    }
    value
}

fn visit(
    ctx: &mut SmtCtx<'_>,
    nodes: &[Node],
    id: usize,
    value: &mut SymVal,
    pc: &str,
    depth: usize,
) -> Option<()> {
    if depth >= MAX_DEPTH {
        return None;
    }
    match &nodes[id] {
        Node::Any => Some(()),
        Node::Alias(child) | Node::Optional(child) => {
            visit(ctx, nodes, *child, value, pc, depth + 1)
        }
        Node::Kind(k) => kind(k, value),
        Node::Word(format) => word(ctx, *format, value, pc),
        Node::Items(child) => {
            let SymVal::Array(items) = value else {
                return None;
            };
            items
                .iter_mut()
                .try_for_each(|v| visit(ctx, nodes, *child, v, pc, depth + 1))
        }
        Node::Fields(fields, other) => record(ctx, nodes, value, pc, depth, fields, *other),
        Node::Limits { base, lo, hi, .. } => {
            visit(ctx, nodes, *base, value, pc, depth + 1)?;
            bounds(ctx, value, pc, lo.as_ref(), hi.as_ref())
        }
        Node::Depth | Node::Union(_) => None,
    }
}

pub(super) fn kind(expected: &Entry, value: &SymVal) -> Option<()> {
    match (expected, value) {
        (Entry::Int, SymVal::Bv64 { signed: true, .. })
        | (Entry::Bool, SymVal::Bool(_))
        | (Entry::Float, SymVal::Float64(_))
        | (Entry::Text, SymVal::Text(_)) => Some(()),
        _ => None,
    }
}

fn record(
    ctx: &mut SmtCtx<'_>,
    nodes: &[Node],
    value: &mut SymVal,
    pc: &str,
    depth: usize,
    fields: &[prpl_syntax::range_guard::Field],
    other: Option<usize>,
) -> Option<()> {
    let SymVal::Record(map) = value else {
        return None;
    };
    for f in fields {
        if let Some(v) = map.get_mut(&f.name) {
            visit(ctx, nodes, f.node, v, pc, depth + 1)?;
        } else if !f.may_omit {
            return None;
        }
    }
    if let Some(child) = other {
        for (key, v) in map {
            if !fields.iter().any(|f| f.name == *key) {
                visit(ctx, nodes, child, v, pc, depth + 1)?;
            }
        }
    }
    Some(())
}

fn bounds(
    ctx: &mut SmtCtx<'_>,
    value: &SymVal,
    pc: &str,
    lo: Option<&LimitBound>,
    hi: Option<&LimitBound>,
) -> Option<()> {
    let bound = |v: Option<&LimitBound>| match v {
        Some(LimitBound::Int(n)) => Some(Some(PirBound::Int(*n))),
        Some(LimitBound::Float(n)) => Some(Some(PirBound::Float(*n))),
        Some(LimitBound::Ident(_)) => None,
        None => Some(None),
    };
    let size;
    let number = match value {
        SymVal::Array(items) => {
            size = bv_literal(i64::try_from(items.len()).ok()?);
            &size
        }
        SymVal::Text(s) => {
            size = bv_literal(i64::try_from(s.chars().count()).ok()?);
            &size
        }
        _ => value,
    };
    check_scalar_range(ctx, number, bound(lo)?, bound(hi)?, pc);
    Some(())
}

fn word(ctx: &mut SmtCtx<'_>, format: IntFormat, value: &mut SymVal, pc: &str) -> Option<()> {
    match format.width {
        Width::Double if !format.signed => {
            *value = words::unsigned(ctx, value.clone(), pc);
        }
        Width::Byte | Width::Half | Width::Word => {
            let (lo, hi) = format.narrow_bounds()?;
            check_scalar_range(
                ctx,
                value,
                Some(PirBound::Int(lo)),
                Some(PirBound::Int(hi)),
                pc,
            );
        }
        _ => return None,
    }
    Some(())
}
