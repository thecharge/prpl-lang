//! Discriminate a record union only when every alternative has an exact tag.
use super::{LocalBindings, SoundTy};
use prpl_syntax::ast::{BinOp, Expr, IndexItem};

pub(super) fn narrow(cond: &Expr, truth: bool, env: &mut LocalBindings) {
    let Expr::Binary {
        op: op @ (BinOp::Eq | BinOp::Ne),
        left,
        right,
        ..
    } = cond
    else {
        return;
    };
    let Some((name, key, tag)) = comparison(left, right).or_else(|| comparison(right, left)) else {
        return;
    };
    let Some(SoundTy::Union(parts)) = env.get(name) else {
        return;
    };
    let equal = (*op == BinOp::Eq) == truth;
    let mut remaining = Vec::new();
    for part in parts {
        let Some(value) = super::indexed::read(part, Some(key)) else {
            return;
        };
        if !exact(&value) {
            return;
        }
        if (value == tag) == equal {
            remaining.push(part.clone());
        }
    }
    if remaining.is_empty() || remaining.len() == parts.len() {
        return;
    }
    let ty = if remaining.len() == 1 {
        remaining.remove(0)
    } else {
        SoundTy::Union(remaining)
    };
    env.insert(name.to_owned(), ty);
}

fn exact(ty: &SoundTy) -> bool {
    match ty {
        SoundTy::TextValue(_) | SoundTy::BoolValue(_) => true,
        SoundTy::Int(Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn comparison<'a>(field: &'a Expr, tag: &Expr) -> Option<(&'a str, &'a str, SoundTy)> {
    let (base, key) = match field {
        Expr::Field { value, field, .. } => (value, field.as_str()),
        Expr::Index { value, indices, .. } => {
            let [IndexItem::Single(key)] = indices.as_slice() else {
                return None;
            };
            (value, super::indexed::text(key)?)
        }
        _ => return None,
    };
    let Expr::Ident { name, .. } = base.as_ref() else {
        return None;
    };
    let value = match tag {
        Expr::Int {
            value, unit: None, ..
        } => SoundTy::Int(Some(*value), Some(*value)),
        Expr::Bool { value, .. } => SoundTy::BoolValue(*value),
        expr => SoundTy::TextValue(super::indexed::text(expr)?.to_owned()),
    };
    Some((name, key, value))
}
