//! Fail-closed eligibility validator for the in-process Cranelift native `.o` backend.
//!
//! Rejects unsupported constructs (such as `@gpu` kernels, `extern fn`, async `MayWait`,
//! generators, `cap` concurrency, `mem.limit`, schema `as` casts, or unimplemented
//! `std/*` calls) before codegen so the backend never emits broken object code.

use crate::native_consts::{NativeConst, collect_native_consts};
use prpl_check::{Ty, WaitKind};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirRecordField, PirStmt};
use std::collections::{BTreeMap, BTreeSet};

/// Validate that every function and statement in `module` is supported by the
/// direct Cranelift native `.o` backend. Returns a clear diagnostic on failure.
pub fn check_native_eligibility(module: &PirModule) -> Result<(), String> {
    if !module.externs.is_empty() {
        return Err(prpl_diag::error_text!(clif_unsupported_extern).to_owned());
    }
    let fn_names: BTreeMap<&str, &PirFn> = module
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f))
        .collect();
    for func in &module.functions {
        check_fn(func, &fn_names)?;
    }
    for stmt in &module.main_stmts {
        check_stmt(stmt, &fn_names)?;
    }
    check_fn_globals(module)?;
    Ok(())
}

fn check_fn_globals(module: &PirModule) -> Result<(), String> {
    let mut globals = BTreeSet::new();
    for stmt in &module.main_stmts {
        match stmt {
            PirStmt::Let { name, .. } | PirStmt::LoadCsv { var_name: name, .. } => {
                globals.insert(name.clone());
            }
            PirStmt::LetPattern { names, .. } => globals.extend(names.iter().cloned()),
            PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
    }
    if globals.is_empty() {
        return Ok(());
    }
    let consts = collect_native_consts(module);
    for func in &module.functions {
        let mut checker = GlobalRefChecker {
            globals: &globals,
            consts: &consts,
            local: func.params.iter().map(|(n, _)| n.clone()).collect(),
        };
        checker.block(&func.body)?;
    }
    Ok(())
}

struct GlobalRefChecker<'a> {
    globals: &'a BTreeSet<String>,
    consts: &'a BTreeMap<String, NativeConst>,
    local: BTreeSet<String>,
}

impl Visitor for GlobalRefChecker<'_> {
    type Break = String;

    fn block(&mut self, stmts: &[PirStmt]) -> Result<(), Self::Break> {
        let saved = self.local.clone();
        for stmt in stmts {
            self.stmt(stmt)?;
            if let PirStmt::Let { name, .. } = stmt {
                self.local.insert(name.clone());
            }
        }
        self.local = saved;
        Ok(())
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), Self::Break> {
        match stmt {
            PirStmt::Assign { name, .. }
                if self.globals.contains(name) && !self.local.contains(name) =>
            {
                return Err(prpl_diag::error_text!(clif_unsupported_assign_target).to_owned());
            }
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                self.expr(start)?;
                self.expr(end)?;
                let saved = self.local.clone();
                self.local.insert(var.clone());
                let res = self.block(body);
                self.local = saved;
                return res;
            }
            PirStmt::Let { .. }
            | PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        if let PirExpr::Var(name, _) | PirExpr::Field { base: name, .. } | PirExpr::ListLen(name) =
            expr
            && self.globals.contains(name)
            && !self.local.contains(name)
            && !self.consts.contains_key(name)
        {
            return Err(prpl_diag::error_text!(clif_unsupported_expr_form).to_owned());
        }
        walk_expr(self, expr)
    }
}

fn check_fn(f: &PirFn, fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    if f.is_gpu {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_gpu),
            f.name
        ));
    }
    if f.is_generator || f.wait_kind == WaitKind::MayWait {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_async_gen),
            f.name
        ));
    }
    if f.is_isolated || f.is_checkpoint || f.has_rest_param || f.mut_params.iter().any(|m| *m) {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_modifiers),
            f.name
        ));
    }
    if !f.param_defaults.iter().all(Option::is_none) {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_default_params),
            f.name
        ));
    }
    for (pname, ty) in &f.params {
        if !ty_supported(ty) {
            return Err(format!(
                prpl_diag::error_text!(clif_unsupported_param_type),
                pname, ty, f.name
            ));
        }
    }
    if !ty_supported(&f.ret) {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_return_type),
            f.ret, f.name
        ));
    }
    for stmt in &f.body {
        check_stmt(stmt, fns)?;
    }
    Ok(())
}

fn ty_supported(ty: &Ty) -> bool {
    match ty {
        Ty::Int | Ty::Float | Ty::Bool | Ty::Text | Ty::Void | Ty::Record(_) => true,
        Ty::List(inner) => ty_supported(inner),
        _ => false,
    }
}

fn check_stmt(stmt: &PirStmt, fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    match stmt {
        PirStmt::Let { ty, value, .. } => {
            if !ty_supported(ty) {
                return Err(format!(
                    prpl_diag::error_text!(clif_unsupported_local_type),
                    ty
                ));
            }
            check_expr(value, fns)
        }
        PirStmt::Assign { value, .. } | PirStmt::Expr(value) => check_expr(value, fns),
        PirStmt::AssignTarget { target, value, .. } => {
            check_assign_target(target, fns)?;
            check_expr(value, fns)
        }
        PirStmt::Print(parts) => check_parts(parts, fns),
        PirStmt::Assert { cond, message, .. } => {
            check_expr(cond, fns)?;
            check_expr(message, fns)
        }
        _ => check_control_stmt(stmt, fns),
    }
}

fn check_control_stmt(stmt: &PirStmt, fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    match stmt {
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            check_expr(cond, fns)?;
            check_block(then_body, fns)?;
            check_block(else_body, fns)
        }
        PirStmt::ForRange {
            start, end, body, ..
        } => {
            check_expr(start, fns)?;
            check_expr(end, fns)?;
            check_block(body, fns)
        }
        PirStmt::While { cond, body } => {
            check_expr(cond, fns)?;
            check_block(body, fns)
        }
        PirStmt::Forever { body } => check_block(body, fns),
        PirStmt::Skip | PirStmt::Stop => Ok(()),
        PirStmt::Return(opt) | PirStmt::Exit(opt) => {
            opt.as_ref().map_or(Ok(()), |e| check_expr(e, fns))
        }
        other => Err(format!(
            prpl_diag::error_text!(clif_unsupported_stmt_kind),
            std::mem::discriminant(other)
        )),
    }
}

fn check_assign_target(target: &PirExpr, fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    match target {
        PirExpr::Index { base, index, .. } => {
            check_expr(base, fns)?;
            check_expr(index, fns)
        }
        PirExpr::Field { .. } => Ok(()),
        PirExpr::FieldExpr { base, .. } => check_expr(base, fns),
        _ => Err(prpl_diag::error_text!(clif_unsupported_assign_target).to_owned()),
    }
}

fn check_block(stmts: &[PirStmt], fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    for stmt in stmts {
        check_stmt(stmt, fns)?;
    }
    Ok(())
}

fn check_parts(parts: &[PirPrintPart], fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    for part in parts {
        if let PirPrintPart::Expr(expr, ty) = part {
            if !matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text) {
                return Err(format!(
                    prpl_diag::error_text!(clif_unsupported_print_type),
                    ty
                ));
            }
            check_expr(expr, fns)?;
        }
    }
    Ok(())
}

fn check_expr(expr: &PirExpr, fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    match expr {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Text(_)
        | PirExpr::ListLen(_)
        | PirExpr::Field { .. } => Ok(()),
        PirExpr::Var(_, ty) => {
            if ty_supported(ty) || matches!(ty, Ty::Unknown) {
                Ok(())
            } else {
                Err(format!(
                    prpl_diag::error_text!(clif_unsupported_var_type),
                    ty
                ))
            }
        }
        PirExpr::Format(parts) => check_parts(parts, fns),
        PirExpr::Unary { expr, .. } | PirExpr::FieldExpr { base: expr, .. } => {
            check_expr(expr, fns)
        }
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => {
            check_expr(left, fns)?;
            check_expr(right, fns)
        }
        _ => check_compound_expr(expr, fns),
    }
}

fn check_compound_expr(expr: &PirExpr, fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    match expr {
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            check_expr(cond, fns)?;
            check_expr(then_expr, fns)?;
            check_expr(else_expr, fns)
        }
        PirExpr::Call { callee, args, .. } => check_call(callee, args, fns),
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => check_method_call(receiver, method, args, fns),
        PirExpr::List { items, elem_ty } => check_list(items, elem_ty, fns),
        PirExpr::RecordLit { fields, .. } => check_record_lit(fields, fns),
        _ => Err(prpl_diag::error_text!(clif_unsupported_expr_form).to_owned()),
    }
}

fn check_list(
    items: &[(bool, PirExpr)],
    elem_ty: &Ty,
    fns: &BTreeMap<&str, &PirFn>,
) -> Result<(), String> {
    if !ty_supported(elem_ty) && !matches!(elem_ty, Ty::Unknown) {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_list_elem),
            elem_ty
        ));
    }
    for (is_spread, item) in items {
        if *is_spread {
            return Err(prpl_diag::error_text!(clif_unsupported_list_spread).to_owned());
        }
        check_expr(item, fns)?;
    }
    Ok(())
}

fn check_record_lit(fields: &[PirRecordField], fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    for field in fields {
        match field {
            PirRecordField::Spread(_) => {
                return Err(prpl_diag::error_text!(clif_unsupported_record_spread).to_owned());
            }
            PirRecordField::Field { value, .. } => check_expr(value, fns)?,
        }
    }
    Ok(())
}

fn check_call(callee: &str, args: &[PirExpr], fns: &BTreeMap<&str, &PirFn>) -> Result<(), String> {
    let builtin = matches!(
        callee,
        "len" | "abs" | "min" | "max" | "int" | "float" | "text" | "sqrt"
    );
    if !builtin && !fns.contains_key(callee) {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_call),
            callee
        ));
    }
    for arg in args {
        check_expr(arg, fns)?;
    }
    Ok(())
}

fn check_method_call(
    receiver: &PirExpr,
    method: &str,
    args: &[PirExpr],
    fns: &BTreeMap<&str, &PirFn>,
) -> Result<(), String> {
    let supported = match receiver {
        PirExpr::Var(name, _) if name == "bits" => matches!(
            method,
            "wrap_add"
                | "wrap_sub"
                | "wrap_mul"
                | "and"
                | "or"
                | "xor"
                | "not"
                | "shl"
                | "shr"
                | "rotl"
                | "rotr"
                | "popcount"
                | "clz"
                | "ctz"
        ),
        PirExpr::Var(name, _) if name == "text" => {
            matches!(method, "byte_len" | "byte_at" | "slice" | "len")
        }
        PirExpr::Var(name, _) if name == "math" => {
            matches!(method, "sqrt" | "abs" | "floor" | "ceil" | "sin" | "cos")
        }
        _ => {
            check_expr(receiver, fns)?;
            matches!(method, "push" | "len")
        }
    };
    if !supported {
        return Err(format!(
            prpl_diag::error_text!(clif_unsupported_method),
            method
        ));
    }
    for arg in args {
        check_expr(arg, fns)?;
    }
    Ok(())
}
