//! Branch-local facts for bindings, record fields and dictionary reads tested against null.
use super::{LocalBindings, SoundTy, indexed};
use prpl_syntax::ast::{BinOp, Expr, IndexItem, IsTarget, UnaryOp};
use std::cell::RefCell;
use std::collections::BTreeSet;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Literal(String),
    Variable(String),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Access(String, Vec<Key>);

fn access(expr: &Expr) -> Option<Access> {
    let (base, key) = match expr {
        Expr::Ident { name, .. } => return Some(Access(name.clone(), Vec::new())),
        Expr::Field { value, field, .. } => (value, Key::Literal(field.clone())),
        Expr::Index { value, indices, .. } => {
            let [IndexItem::Single(index)] = indices.as_slice() else {
                return None;
            };
            let key = match index {
                Expr::Ident { name, .. } => Key::Variable(name.clone()),
                _ => Key::Literal(indexed::text(index)?.to_owned()),
            };
            (value, key)
        }
        _ => return None,
    };
    let mut path = access(base)?;
    path.1.push(key);
    Some(path)
}

fn non_null(cond: &Expr, truth: bool) -> Option<Access> {
    match cond {
        Expr::Is {
            expr,
            target: IsTarget::Null,
            ..
        } if !truth => access(expr),
        Expr::Binary {
            op, left, right, ..
        } if matches!((op, truth), (BinOp::Eq, false) | (BinOp::Ne, true)) => {
            match (left.as_ref(), right.as_ref()) {
                (Expr::Null { .. }, e) | (e, Expr::Null { .. }) => access(e),
                _ => None,
            }
        }
        _ => None,
    }
}

// Expression inference borrows lexical declarations. Calls may still expire
// a fact before another argument or the right operand is checked.
#[derive(Clone, Default)]
pub(super) struct Facts(RefCell<BTreeSet<Access>>);

impl Facts {
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn forget(&self, name: &str) {
        self.0.borrow_mut().retain(|Access(root, keys)| {
            root != name
                && !keys
                    .iter()
                    .any(|key| matches!(key, Key::Variable(k) if k == name))
        });
    }

    pub fn write(&self, target: &Expr) {
        match target {
            Expr::Ident { name, .. } => self.forget(name),
            Expr::Index { value, .. } | Expr::Field { value, .. } => self.write(value),
            _ => self.clear(),
        }
    }

    pub fn intersect(&self, other: &Self) {
        self.0
            .borrow_mut()
            .retain(|fact| other.0.borrow().contains(fact));
    }

    pub fn binding(&self, name: &str, ty: Option<&SoundTy>) -> SoundTy {
        if let Some(SoundTy::Optional(inner)) = ty
            && !self.0.borrow().is_empty()
            && self
                .0
                .borrow()
                .contains(&Access(name.to_owned(), Vec::new()))
        {
            return *inner.clone();
        }
        ty.cloned().unwrap_or(SoundTy::Unknown)
    }

    pub fn read(&self, expr: &Expr, ty: SoundTy) -> SoundTy {
        if let SoundTy::Optional(inner) = &ty
            && !self.0.borrow().is_empty()
            && let Some(place) = access(expr)
            && self.0.borrow().contains(&place)
        {
            return *inner.clone();
        }
        ty
    }
}

impl LocalBindings {
    pub(super) fn assuming(&self, cond: &Expr, truth: bool) -> Self {
        let mut branch = self.clone();
        branch.assume(cond, truth);
        branch
    }

    pub(super) fn assume(&mut self, cond: &Expr, truth: bool) {
        match cond {
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
                ..
            } => return self.assume(expr, !truth),
            Expr::Binary {
                op, left, right, ..
            } if matches!((op, truth), (BinOp::And, true) | (BinOp::Or, false)) => {
                self.assume(left, truth);
                self.assume(right, truth);
                return;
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
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Call { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => {}
        }
        super::tags::narrow(cond, truth, self);
        if let Some(place) = non_null(cond, truth)
            && self.contains_key(&place.0)
        {
            self.present.0.get_mut().insert(place);
        }
    }
}
