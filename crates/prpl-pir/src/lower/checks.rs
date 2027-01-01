//! Non-coercing `check(...)` predicate lowering and static redundancy elimination.

use super::{LowerCtx, type_expr_to_ty};
use crate::PirExpr;
use prpl_syntax::ast::{
    Expr, Param, RecordFieldDecl, RecordFieldInit, TypeArg, TypeDecl, TypeExpr,
};
use std::collections::BTreeSet;

/// True when `ty` (or any transitively referenced declaration) carries a `check(...)` predicate.
pub(super) fn has_check_predicate<'a>(
    ty: &TypeExpr,
    lookup: &impl Fn(&str) -> Option<&'a TypeDecl>,
) -> bool {
    let mut visited = BTreeSet::new();
    contains_check(ty, lookup, &mut visited)
}

fn contains_check<'a>(
    ty: &TypeExpr,
    lookup: &impl Fn(&str) -> Option<&'a TypeDecl>,
    visited: &mut BTreeSet<&'a str>,
) -> bool {
    match ty {
        TypeExpr::Check { .. } => true,
        TypeExpr::Limits { base, .. }
        | TypeExpr::Optional(base)
        | TypeExpr::List(base)
        | TypeExpr::Array { elem: base, .. } => contains_check(base, lookup, visited),
        TypeExpr::Record(fields) => fields
            .iter()
            .any(|f| contains_check(&f.ty, lookup, visited)),
        TypeExpr::Indexed { fields, index } => {
            fields
                .iter()
                .any(|f| contains_check(&f.ty, lookup, visited))
                || contains_check(&index.value, lookup, visited)
        }
        TypeExpr::Union(items) | TypeExpr::Intersection(items) => {
            items.iter().any(|t| contains_check(t, lookup, visited))
        }
        TypeExpr::Named { path, args } => named_contains_check(path, args, lookup, visited),
        TypeExpr::Mapped(_) | TypeExpr::Literal(_, _) | TypeExpr::Fn { .. } => false,
    }
}

fn named_contains_check<'a>(
    path: &[String],
    args: &[TypeArg],
    lookup: &impl Fn(&str) -> Option<&'a TypeDecl>,
    visited: &mut BTreeSet<&'a str>,
) -> bool {
    let args_have = args
        .iter()
        .any(|a| matches!(a, TypeArg::Type(t) if contains_check(t, lookup, visited)));
    if args_have {
        return true;
    }
    let [name] = path else {
        return false;
    };
    let Some(decl) = lookup(name) else {
        return false;
    };
    if !visited.insert(decl.name.as_str()) {
        return false;
    }
    contains_check(&decl.ty, lookup, visited)
}

/// Effective type expression for a parameter (accounting for `...rest` and `optional`).
pub(super) fn param_type_expr(p: &Param) -> TypeExpr {
    if p.is_rest {
        TypeExpr::List(Box::new(p.ty.clone()))
    } else if p.optional {
        TypeExpr::Optional(Box::new(p.ty.clone()))
    } else {
        p.ty.clone()
    }
}

impl LowerCtx<'_> {
    pub(super) fn has_check(&self, ty: &TypeExpr) -> bool {
        has_check_predicate(ty, &|name| self.declarations.get(name).copied())
    }

    pub(super) fn record_validated_type(&mut self, name: &str, ty: &TypeExpr, is_mut: bool) {
        if name != "_" && self.has_check(ty) {
            self.validated_types
                .insert(name.to_owned(), (ty.clone(), is_mut));
        }
    }

    /// Wrap `expr` in an internal non-coercing contract guard call.
    pub(super) fn check_type_expr(
        &mut self,
        expr: PirExpr,
        ty: &TypeExpr,
        fallible: bool,
        line: usize,
    ) -> PirExpr {
        let schema = self.schema_name(ty);
        let mut args = vec![expr, PirExpr::Text(schema), PirExpr::Bool(fallible)];
        if let TypeExpr::Named { args: targs, .. } = ty {
            for arg in targs {
                match arg {
                    TypeArg::Text(s) => args.push(PirExpr::Text(s.clone())),
                    TypeArg::Int(n) => args.push(PirExpr::Text(n.to_string())),
                    TypeArg::Float(f) => args.push(PirExpr::Text(f.to_string())),
                    _ => {}
                }
            }
        }
        PirExpr::Call {
            callee: crate::CHECK_TYPE_GUARD.to_owned(),
            args,
            ret_ty: type_expr_to_ty(ty),
            line,
        }
    }

    /// True when `expr` is statically known to already satisfy `target` (immutable validated value).
    pub(super) fn expr_already_validated(&self, expr: &Expr, target: &TypeExpr) -> bool {
        match expr {
            Expr::Ident { name, .. } => self
                .validated_types
                .get(name)
                .is_some_and(|(ty, is_mut)| !is_mut && ty == target),
            Expr::Record { fields, .. } => self.record_literal_already_validated(fields, target),
            Expr::Call { callee, .. } => {
                let Expr::Ident { name, .. } = callee.as_ref() else {
                    return false;
                };
                self.function_results
                    .get(name.as_str())
                    .and_then(|r| *r)
                    .is_some_and(|ret| {
                        ret.err_ty.is_none() && !ret.is_yield && ret.ok_ty == *target
                    })
            }
            Expr::Int { .. }
            | Expr::WideInt { .. }
            | Expr::Float { .. }
            | Expr::Decimal { .. }
            | Expr::Bool { .. }
            | Expr::Null { .. }
            | Expr::Str { .. }
            | Expr::List { .. }
            | Expr::Unary { .. }
            | Expr::Binary { .. }
            | Expr::Ternary { .. }
            | Expr::Range { .. }
            | Expr::As { .. }
            | Expr::Is { .. }
            | Expr::Or { .. }
            | Expr::Pipe { .. }
            | Expr::Field { .. }
            | Expr::Index { .. }
            | Expr::Lambda { .. }
            | Expr::For { .. } => false,
        }
    }

    fn record_literal_already_validated(
        &self,
        inits: &[RecordFieldInit],
        target: &TypeExpr,
    ) -> bool {
        if inits
            .iter()
            .any(|f| matches!(f, RecordFieldInit::Spread(_)))
        {
            return false;
        }
        let Some(decls) = self.resolve_unchecked_record(target) else {
            return false;
        };
        decls.iter().all(|decl| {
            if !self.has_check(&decl.ty) {
                return true;
            }
            inits.iter().any(|init| match init {
                RecordFieldInit::Field { name, value } if *name == decl.name => {
                    self.expr_already_validated(value, &decl.ty)
                }
                _ => false,
            })
        })
    }

    fn resolve_unchecked_record<'a>(
        &'a self,
        mut ty: &'a TypeExpr,
    ) -> Option<&'a [RecordFieldDecl]> {
        let mut seen = BTreeSet::new();
        loop {
            match ty {
                TypeExpr::Record(fields) => return Some(fields),
                TypeExpr::Named { path, args } if args.is_empty() => {
                    let [name] = path.as_slice() else { return None };
                    if !seen.insert(name.as_str()) {
                        return None;
                    }
                    ty = &self.declarations.get(name.as_str())?.ty;
                }
                _ => return None,
            }
        }
    }
}
