//! Non-coercing runtime contract validation for `check(...)` predicates.
//! Runs at typed `let`, assignment, parameter, return, yield, and field/index
//! store boundaries without JSON parsing or primitive coercion.

use super::{limits, matches_entry, member_matches};
use crate::eval::{Control, Vm, words};
use crate::value::{Bindings, Value, VmFault};
use indexmap::IndexMap;
use prpl_diag::{code, native};
use prpl_syntax::ast::{
    Expr, LimitBound, Param, Pattern, RecordFieldDecl, RecordFieldInit, TypeArg, TypeDecl, TypeExpr,
};
use prpl_syntax::range_guard::MAX_DEPTH;
use prpl_syntax::record_contract::Entry;
use std::collections::{BTreeMap, BTreeSet};

/// Recorded refined type contract for a binding in a VM scope.
#[derive(Debug, Clone)]
pub(crate) struct CheckBinding {
    pub(crate) ty: TypeExpr,
    pub(crate) is_mut: bool,
}

/// True when `ty` (or any transitively referenced declaration) carries a `check(...)` predicate.
pub(crate) fn has_check_predicate<'a>(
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

/// Effective type expression of a function parameter (handling `...rest` and `optional`).
pub(crate) fn param_type_expr(param: &Param) -> TypeExpr {
    if param.is_rest {
        TypeExpr::List(Box::new(param.ty.clone()))
    } else if param.optional {
        TypeExpr::Optional(Box::new(param.ty.clone()))
    } else {
        param.ty.clone()
    }
}

enum CheckFailure {
    Message(String),
    Control(Control),
}

impl Vm<'_> {
    pub(crate) fn push_scope(&mut self, env: Bindings<Value>) {
        self.scopes.push(env);
        self.check_types.push(std::collections::BTreeMap::new());
    }

    pub(crate) fn pop_scope(&mut self) -> Option<Bindings<Value>> {
        self.check_types.pop();
        self.scopes.pop()
    }

    /// Enforce `check(...)` contract on a `let` binding, skipping if already statically validated.
    /// Returns `Ok(true)` when a `check(...)` contract owns validation for this binding.
    pub(crate) fn check_let_contract(
        &mut self,
        pat: &Pattern,
        ty: Option<&TypeExpr>,
        value_expr: &Expr,
        value: &Value,
        is_mut: bool,
        line: usize,
    ) -> Result<bool, Control> {
        let Some(annotation) = ty else {
            return Ok(false);
        };
        if !has_check_predicate(annotation, &|n| self.records.get(n)) {
            return Ok(false);
        }
        if !self.expr_already_validated(value_expr, annotation) {
            self.check_type_contract(value, annotation, line)?;
        }
        self.record_check_binding(pat, annotation, is_mut);
        Ok(true)
    }

    /// Enforce `check(...)` contract on an assignment or field/index store to `name`.
    pub(crate) fn check_assign_contract(
        &mut self,
        name: &str,
        candidate: &Value,
        line: usize,
    ) -> Result<(), Control> {
        let Some(binding_ty) = self.lookup_check_binding(name).map(|b| b.ty.clone()) else {
            return Ok(());
        };
        self.check_type_contract(candidate, &binding_ty, line)
    }

    pub(crate) fn check_param_contract(
        &mut self,
        param: &Param,
        val: &Value,
    ) -> Result<Option<TypeExpr>, Control> {
        let pty = param_type_expr(param);
        if !has_check_predicate(&pty, &|n| self.records.get(n)) {
            return Ok(None);
        }
        self.check_type_contract(val, &pty, param.line)?;
        Ok(Some(pty))
    }

    pub(crate) fn check_return_contract(
        &mut self,
        fd: &prpl_syntax::ast::FnDecl,
        value: &Value,
        line: usize,
    ) -> Result<(), Control> {
        let Some(ret) = &fd.ret else {
            return Ok(());
        };
        if ret.is_yield || !has_check_predicate(&ret.ok_ty, &|n| self.records.get(n)) {
            return Ok(());
        }
        self.check_type_contract(value, &ret.ok_ty, line)
    }

    /// Enforce all structural, range, and `check(...)` predicates without coercion.
    pub(crate) fn check_range(
        &mut self,
        value: Value,
        limits: &TypeExpr,
        line: usize,
    ) -> Result<Value, Control> {
        let inner = match limits {
            TypeExpr::Optional(_) if matches!(value, Value::Null) => return Ok(value),
            TypeExpr::Optional(inner) => inner,
            _ => limits,
        };
        if let Some(kind) = prpl_syntax::range_guard::Scalar::from_limits(inner)
            && !matches_entry(&value, &kind.entry())
        {
            return Err(Control::Fault(VmFault::new(
                code::F005,
                line,
                native::TYPED_VALUE,
            )));
        }
        match self.validate_as(value, limits, "") {
            Value::Err { message, .. } => {
                Err(Control::Fault(VmFault::new(code::F005, line, message)))
            }
            checked => Ok(checked),
        }
    }

    /// Enforce all structural, range, and `check(...)` predicates without coercion.
    pub(crate) fn check_type_contract(
        &mut self,
        value: &Value,
        ty: &TypeExpr,
        line: usize,
    ) -> Result<(), Control> {
        let targs = BTreeMap::new();
        match self.check_type_node(value, ty, &targs, 0) {
            Ok(()) => Ok(()),
            Err(CheckFailure::Message(msg)) => {
                Err(Control::Fault(VmFault::new(code::F005, line, msg)))
            }
            Err(CheckFailure::Control(ctrl)) => Err(ctrl),
        }
    }

    pub(crate) fn record_check_binding(&mut self, pat: &Pattern, ty: &TypeExpr, is_mut: bool) {
        if let Pattern::Ident(name) = pat
            && name != "_"
            && let Some(scope) = self.check_types.last_mut()
        {
            scope.insert(
                name.clone(),
                CheckBinding {
                    ty: ty.clone(),
                    is_mut,
                },
            );
        }
    }

    pub(crate) fn lookup_check_binding(&self, name: &str) -> Option<&CheckBinding> {
        let len = self.scopes.len();
        for idx in (self.call_base..len).rev() {
            if self.scopes[idx].contains_key(name) {
                return self.check_types.get(idx).and_then(|m| m.get(name));
            }
        }
        if self.call_base > 0 && self.scopes[0].contains_key(name) {
            return self.check_types.first().and_then(|m| m.get(name));
        }
        None
    }

    /// True when `expr` is statically known to already satisfy `target` (immutable validated value).
    pub(crate) fn expr_already_validated(&self, expr: &Expr, target: &TypeExpr) -> bool {
        match expr {
            Expr::Ident { name, .. } => self
                .lookup_check_binding(name)
                .is_some_and(|b| !b.is_mut && b.ty == *target),
            Expr::Record { fields, .. } => self.record_literal_already_validated(fields, target),
            Expr::Call { callee, .. } => {
                let Expr::Ident { name, .. } = callee.as_ref() else {
                    return false;
                };
                self.result_type(name)
                    .is_some_and(|ret| ret.err_ty.is_none() && ret.ok_ty == *target)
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
        let lookup = |n: &str| self.records.get(n);
        decls.iter().all(|decl| {
            if !has_check_predicate(&decl.ty, &lookup) {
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
                    ty = &self.records.get(name)?.ty;
                }
                _ => return None,
            }
        }
    }

    fn check_type_node(
        &mut self,
        value: &Value,
        ty: &TypeExpr,
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        if depth >= MAX_DEPTH {
            return Err(CheckFailure::Message(native::RANGE_DEPTH.to_owned()));
        }
        match ty {
            TypeExpr::Check {
                base,
                param,
                cond,
                message,
            } => self.check_predicate_node(value, base, param, cond, message, targs, depth + 1),
            TypeExpr::Limits {
                base,
                lo,
                hi,
                message,
            } => self.check_limits_node(
                value,
                base,
                lo.as_ref(),
                hi.as_ref(),
                message.as_deref(),
                targs,
                depth + 1,
            ),
            TypeExpr::Optional(_) if matches!(value, Value::Null) => Ok(()),
            TypeExpr::Optional(inner) => self.check_type_node(value, inner, targs, depth + 1),
            TypeExpr::List(elem) => self.check_list_node(value, elem, targs, depth + 1),
            TypeExpr::Array { elem, dims } => {
                self.check_array_node(value, elem, dims, targs, depth + 1)
            }
            TypeExpr::Record(fields) => {
                self.check_record_node(value, fields, None, targs, depth + 1)
            }
            TypeExpr::Indexed { fields, index } => {
                self.check_record_node(value, fields, Some(&index.value), targs, depth + 1)
            }
            TypeExpr::Union(branches) => self.check_union_node(value, branches, targs, depth + 1),
            TypeExpr::Literal(lit, _) => {
                if matches_entry(value, &Entry::Literal(lit.clone())) {
                    Ok(())
                } else {
                    Err(CheckFailure::Message(native::EXPECTED_LITERAL.to_owned()))
                }
            }
            TypeExpr::Named { path, args } => {
                self.check_named_node(value, path, args, targs, depth + 1)
            }
            TypeExpr::Mapped(_) | TypeExpr::Fn { .. } | TypeExpr::Intersection(_) => Ok(()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_predicate_node(
        &mut self,
        value: &Value,
        base: &TypeExpr,
        param: &str,
        cond: &Expr,
        message: &str,
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        self.check_type_node(value, base, targs, depth)?;
        let mut scope = Bindings::default();
        scope.insert(param.to_owned(), value.clone());
        self.push_scope(scope);
        let eval_res = self.eval_expr(cond);
        self.pop_scope();
        match eval_res {
            Ok(Value::Bool(true)) => Ok(()),
            Ok(_) => Err(CheckFailure::Message(message.to_owned())),
            Err(ctrl) => Err(CheckFailure::Control(ctrl)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_limits_node(
        &mut self,
        value: &Value,
        base: &TypeExpr,
        lo: Option<&LimitBound>,
        hi: Option<&LimitBound>,
        message: Option<&str>,
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        self.check_type_node(value, base, targs, depth)?;
        if limits::contains(value, lo, hi) {
            return Ok(());
        }
        let msg = message.map_or_else(
            || {
                prpl_diag::range::range_message(
                    lo.map(format_bound).as_deref(),
                    hi.map(format_bound).as_deref(),
                )
            },
            str::to_owned,
        );
        Err(CheckFailure::Message(msg))
    }

    fn check_list_node(
        &mut self,
        value: &Value,
        elem: &TypeExpr,
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        match value {
            Value::List(xs) => {
                for item in xs {
                    self.check_type_node(item, elem, targs, depth)?;
                }
                Ok(())
            }
            Value::InputList(xs) => {
                for item in xs.iter() {
                    self.check_type_node(item, elem, targs, depth)?;
                }
                Ok(())
            }
            Value::FloatList(xs) => {
                for &f in xs.iter() {
                    self.check_type_node(&Value::Float(f), elem, targs, depth)?;
                }
                Ok(())
            }
            _ => Err(CheckFailure::Message(native::EXPECTED_LIST.to_owned())),
        }
    }

    fn check_array_node(
        &mut self,
        value: &Value,
        elem: &TypeExpr,
        dims: &[prpl_syntax::ast::ArrayDim],
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        if !crate::eval::matches_array_shape(value, dims) {
            return Err(CheckFailure::Message(native::SHAPE_MISMATCH.to_owned()));
        }
        self.check_axis_node(value, elem, dims.len(), targs, depth)
    }

    fn check_axis_node(
        &mut self,
        value: &Value,
        elem: &TypeExpr,
        rank: usize,
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        if rank == 0 {
            return self.check_type_node(value, elem, targs, depth);
        }
        if rank == 1 {
            return self.check_list_node(value, elem, targs, depth);
        }
        let Value::List(xs) = value.clone().materialize() else {
            return Err(CheckFailure::Message(native::EXPECTED_LIST.to_owned()));
        };
        for item in &xs {
            self.check_axis_node(item, elem, rank - 1, targs, depth)?;
        }
        Ok(())
    }

    fn check_record_node(
        &mut self,
        value: &Value,
        fields: &[RecordFieldDecl],
        index: Option<&TypeExpr>,
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        let Value::Record(map) = value else {
            return Err(CheckFailure::Message(native::EXPECTED_RECORD.to_owned()));
        };
        self.check_record_map(map, fields, index, targs, depth)
    }

    fn check_record_map(
        &mut self,
        map: &IndexMap<String, Value>,
        fields: &[RecordFieldDecl],
        index: Option<&TypeExpr>,
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        for field in fields {
            if let Some(v) = map.get(&field.name) {
                if !(field.optional && matches!(v, Value::Null)) {
                    self.check_type_node(v, &field.ty, targs, depth)?;
                }
            } else if !field.optional && field.default.is_none() {
                return Err(CheckFailure::Message(
                    native::MISSING_REQUIRED_FIELD.to_owned(),
                ));
            }
        }
        if let Some(index_ty) = index {
            for (k, v) in map {
                if !fields.iter().any(|f| f.name == *k) {
                    self.check_type_node(v, index_ty, targs, depth)?;
                }
            }
        }
        Ok(())
    }

    fn check_union_node(
        &mut self,
        value: &Value,
        branches: &[TypeExpr],
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        for branch in branches {
            if self.check_type_node(value, branch, targs, depth).is_ok() {
                return Ok(());
            }
        }
        Err(CheckFailure::Message(
            native::NO_MATCHING_UNION_MEMBER.to_owned(),
        ))
    }

    fn check_named_node(
        &mut self,
        value: &Value,
        path: &[String],
        args: &[TypeArg],
        targs: &BTreeMap<String, TypeExpr>,
        depth: usize,
    ) -> Result<(), CheckFailure> {
        let name = path.last().map_or("", String::as_str);
        if let Some(subst) = targs.get(name) {
            return self.check_type_node(value, subst, &BTreeMap::new(), depth);
        }
        if let Some(td) = self.records.get(name).cloned() {
            return self.check_type_decl(value, &td, args, depth);
        }
        if let Some(fmt) = prpl_syntax::bitwise::IntFormat::named(name) {
            return if words::fits(value, fmt) {
                Ok(())
            } else {
                Err(CheckFailure::Message(native::INT_OUT_OF_RANGE.to_owned()))
            };
        }
        if Entry::primitive(name).is_some()
            || matches!(
                name,
                prpl_constants::types::UINT64 | "decimal" | "Decimal" | "record"
            )
            || self.enums.contains_key(name)
        {
            return if member_matches(value, name) {
                Ok(())
            } else {
                Err(CheckFailure::Message(native::TYPED_VALUE.to_owned()))
            };
        }
        Ok(())
    }

    fn check_type_decl(
        &mut self,
        value: &Value,
        td: &TypeDecl,
        args: &[TypeArg],
        depth: usize,
    ) -> Result<(), CheckFailure> {
        let mut type_env = Bindings::default();
        let mut child_targs = BTreeMap::new();
        for (tp, arg) in td.tparams.iter().zip(args.iter()) {
            match arg {
                TypeArg::Type(ty) => {
                    child_targs.insert(tp.name.clone(), ty.clone());
                }
                TypeArg::Text(s) => {
                    type_env.insert(tp.name.clone(), Value::Text(s.clone()));
                }
                TypeArg::Int(n) => {
                    type_env.insert(tp.name.clone(), Value::Int(*n));
                }
                TypeArg::Float(f) => {
                    type_env.insert(tp.name.clone(), Value::Float(*f));
                }
                TypeArg::Unit(_) => {}
            }
        }
        let missing_value_param = td.tparams.iter().enumerate().any(|(i, tp)| {
            tp.value_ty.is_some()
                && !matches!(
                    args.get(i),
                    Some(TypeArg::Text(_) | TypeArg::Int(_) | TypeArg::Float(_))
                )
        });
        let target_ty = if missing_value_param && let TypeExpr::Check { base, .. } = &td.ty {
            base.as_ref()
        } else {
            &td.ty
        };
        let pushed = !type_env.is_empty();
        if pushed {
            self.push_scope(type_env);
        }
        let res = self.check_type_node(value, target_ty, &child_targs, depth);
        if pushed {
            self.pop_scope();
        }
        res
    }
}

fn format_bound(b: &LimitBound) -> String {
    match b {
        LimitBound::Int(n) => n.to_string(),
        LimitBound::Float(f) => f.to_string(),
        LimitBound::Ident(s) => s.clone(),
    }
}
