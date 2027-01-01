//! Pure-boundary `@pure @hot` wrapper inlining, redundant contract elimination,
//! and safe repeated-precondition hoisting (`PRPL-13`).
//!
//! Lowers `@pure @hot` array kernel wrappers (such as `dot_i8` / `norm2_i8` / `sum`
//! wrappers with parameter range guards or `assert` preconditions) identically to
//! direct intrinsic calls while preserving exact argument evaluation order,
//! empty-loop semantics, and first-fault behavior (`F001`–`F005`).

mod contracts;
mod hoist;

use crate::OptReport;
use crate::facts::ModuleFacts;
use crate::pco::expr_is_pure;
use crate::stream_hygiene::collect_used_names;
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use prpl_syntax::ast::BinOp;
use prpl_types::{Ty, WaitKind};
use std::collections::{BTreeMap, BTreeSet};

const MAX_WRAPPER_STMTS: usize = 8;
pub(super) const INLINE_TEMP_PREFIX: &str = "_inl_";

#[derive(Clone)]
struct PureWrapper {
    params: Vec<(String, Ty)>,
    setup: Vec<PirStmt>,
    ret_expr: PirExpr,
}

/// Optimize `@pure @hot` wrapper calls across `module`, eliminating redundant
/// validated contracts and hoisting loop-invariant preconditions safely.
pub fn optimize_pure_hot_wrappers(
    module: &mut PirModule,
    facts: &ModuleFacts,
    report: &mut OptReport,
) {
    let wrappers = collect_pure_hot_wrappers(&module.functions, facts);
    let mut counter = 0usize;

    for func in &mut module.functions {
        let mut used = collect_used_names(&func.params, &func.body);
        if !wrappers.is_empty() {
            inline_block(
                &mut func.body,
                &func.name,
                &wrappers,
                &mut used,
                &mut counter,
                report,
            );
        }
        let mut validated = BTreeMap::new();
        contracts::eliminate_redundant_contracts(&mut func.body, &mut validated);
        hoist::hoist_loop_preconditions(&mut func.body, facts, report);
        hoist::fold_inline_temps(&mut func.body);
    }

    if !module.main_stmts.is_empty() {
        let mut used = collect_used_names(&[], &module.main_stmts);
        if !wrappers.is_empty() {
            inline_block(
                &mut module.main_stmts,
                "<main>",
                &wrappers,
                &mut used,
                &mut counter,
                report,
            );
        }
        let mut validated = BTreeMap::new();
        contracts::eliminate_redundant_contracts(&mut module.main_stmts, &mut validated);
        hoist::hoist_loop_preconditions(&mut module.main_stmts, facts, report);
        hoist::fold_inline_temps(&mut module.main_stmts);
    }
}

fn collect_pure_hot_wrappers(
    functions: &[PirFn],
    facts: &ModuleFacts,
) -> BTreeMap<String, PureWrapper> {
    let mut out = BTreeMap::new();
    for f in functions {
        if let Some(wrapper) = extract_pure_hot_wrapper(f, facts) {
            out.insert(f.name.clone(), wrapper);
        }
    }
    out
}

fn extract_pure_hot_wrapper(f: &PirFn, facts: &ModuleFacts) -> Option<PureWrapper> {
    let is_pure = f.markers.is_pure || facts.is_callee_pure(&f.name);
    let is_recursive = facts
        .functions
        .get(&f.name)
        .is_some_and(|ff| ff.is_recursive);
    if !is_pure
        || !f.markers.is_hot
        || is_recursive
        || !supports_wrapper_boundary(f)
        || f.body.is_empty()
        || f.body.len() > MAX_WRAPPER_STMTS
    {
        return None;
    }
    let (last, setup) = f.body.split_last()?;
    let PirStmt::Return(Some(ret_expr)) = last else {
        return None;
    };
    if !expr_is_pure(ret_expr, facts) || !setup.iter().all(|s| is_wrapper_setup_stmt(s, facts)) {
        return None;
    }
    Some(PureWrapper {
        params: f.params.clone(),
        setup: setup.to_vec(),
        ret_expr: ret_expr.clone(),
    })
}

fn supports_wrapper_boundary(f: &PirFn) -> bool {
    f.wait_kind == WaitKind::Sync
        && !f.is_generator
        && !f.is_isolated
        && !f.is_gpu
        && !f.is_checkpoint
        && !f.has_rest_param
        && !f.has_quantity_signature
        && f.arrays.params.is_empty()
        && f.arrays.result.is_none()
        && f.span_name.is_none()
        && f.stage_name.is_none()
        && f.decorators.is_empty()
        && !f.mut_params.iter().any(|&m| m)
        && f.param_defaults.iter().all(Option::is_none)
}

fn is_wrapper_setup_stmt(stmt: &PirStmt, facts: &ModuleFacts) -> bool {
    match stmt {
        PirStmt::Expr(
            PirExpr::CheckContract {
                expr,
                fallible: false,
                ..
            }
            | PirExpr::CheckRange { expr, .. },
        ) => expr_is_pure(expr, facts),
        PirStmt::Expr(PirExpr::Call { callee, args, .. })
            if callee == prpl_pir::CHECK_TYPE_GUARD =>
        {
            args.iter().all(|a| expr_is_pure(a, facts))
        }
        PirStmt::Assert { cond, message, .. } => {
            expr_is_pure(cond, facts) && expr_is_pure(message, facts)
        }
        PirStmt::Let {
            input: None,
            array: None,
            value,
            ..
        } => expr_is_pure(value, facts),
        PirStmt::Expr(_)
        | PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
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
        | PirStmt::Exit(_) => false,
    }
}

fn inline_block(
    stmts: &mut Vec<PirStmt>,
    current_fn: &str,
    wrappers: &BTreeMap<String, PureWrapper>,
    used: &mut BTreeSet<String>,
    counter: &mut usize,
    report: &mut OptReport,
) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut stmt in std::mem::take(stmts) {
        let mut prefix = Vec::new();
        inline_stmt(
            &mut stmt,
            &mut prefix,
            current_fn,
            wrappers,
            used,
            counter,
            report,
        );
        out.extend(prefix);
        out.push(stmt);
    }
    *stmts = out;
}

fn inline_stmt(
    stmt: &mut PirStmt,
    prefix: &mut Vec<PirStmt>,
    current_fn: &str,
    wrappers: &BTreeMap<String, PureWrapper>,
    used: &mut BTreeSet<String>,
    counter: &mut usize,
    report: &mut OptReport,
) {
    match stmt {
        PirStmt::Let { value, .. }
        | PirStmt::LetPattern { value, .. }
        | PirStmt::Assign { value, .. }
        | PirStmt::Yield(value)
        | PirStmt::Return(Some(value))
        | PirStmt::Exit(Some(value))
        | PirStmt::Expr(value) => {
            inline_expr(value, prefix, current_fn, wrappers, used, counter, report);
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            inline_expr(cond, prefix, current_fn, wrappers, used, counter, report);
            inline_block(then_body, current_fn, wrappers, used, counter, report);
            inline_block(else_body, current_fn, wrappers, used, counter, report);
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::CapFor { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::MemLimit { body, .. } => {
            inline_block(body, current_fn, wrappers, used, counter, report);
        }
        // Defer runs at scope exit; Assert message, Print parts, and AssignTarget lvalues
        // have strict evaluation/fault ordering that forbids prefix hoisting before the stmt.
        PirStmt::AssignTarget { .. }
        | PirStmt::Defer(_)
        | PirStmt::Assert { .. }
        | PirStmt::Print(_)
        | PirStmt::LoadCsv { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Return(None)
        | PirStmt::Exit(None) => {}
    }
}

fn inline_expr(
    expr: &mut PirExpr,
    prefix: &mut Vec<PirStmt>,
    current_fn: &str,
    wrappers: &BTreeMap<String, PureWrapper>,
    used: &mut BTreeSet<String>,
    counter: &mut usize,
    report: &mut OptReport,
) {
    match expr {
        PirExpr::ForExpr(inner, _) => {
            if let PirStmt::ForRange { body, .. } | PirStmt::ForEach { body, .. } = inner.as_mut() {
                inline_block(body, current_fn, wrappers, used, counter, report);
            }
        }
        PirExpr::Lambda { body, .. } => {
            inline_block(body, current_fn, wrappers, used, counter, report);
        }
        PirExpr::Unary { expr: inner, .. }
        | PirExpr::FieldExpr { base: inner, .. }
        | PirExpr::As { expr: inner, .. }
        | PirExpr::Is { expr: inner, .. }
        | PirExpr::CheckContract { expr: inner, .. }
        | PirExpr::CheckRecord { expr: inner, .. }
        | PirExpr::CheckRange { expr: inner, .. }
        | PirExpr::Spread(inner) => {
            inline_expr(inner, prefix, current_fn, wrappers, used, counter, report);
        }
        PirExpr::Binary {
            op, left, right, ..
        } => {
            inline_expr(left, prefix, current_fn, wrappers, used, counter, report);
            if !matches!(op, BinOp::And | BinOp::Or) {
                inline_expr(right, prefix, current_fn, wrappers, used, counter, report);
            }
        }
        PirExpr::Call { callee, args, .. } => {
            for arg in args.iter_mut() {
                inline_expr(arg, prefix, current_fn, wrappers, used, counter, report);
            }
            if callee != current_fn
                && let Some(wrapper) = wrappers.get(callee.as_str())
                && wrapper.params.len() == args.len()
            {
                *expr = expand_wrapper(wrapper, args, prefix, used, counter);
                report.calls_inlined += 1;
            }
        }
        // Conditional/multi-operand expressions where prefix hoisting could alter
        // short-circuiting or first-fault order, plus leaf expressions.
        PirExpr::Int(_)
        | PirExpr::Word { .. }
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::Var(..)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::ListLen(_)
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Index { .. }
        | PirExpr::Slice { .. }
        | PirExpr::Quantity { .. }
        | PirExpr::OrElse { .. } => {}
    }
}

fn expand_wrapper(
    wrapper: &PureWrapper,
    args: &[PirExpr],
    prefix: &mut Vec<PirStmt>,
    used: &mut BTreeSet<String>,
    counter: &mut usize,
) -> PirExpr {
    let mut env = BTreeMap::new();
    for ((pname, pty), arg) in wrapper.params.iter().zip(args) {
        if is_atomic_arg(arg) {
            env.insert(pname.clone(), arg.clone());
        } else {
            let tmp = fresh_temp(pname, used, counter);
            prefix.push(PirStmt::Let {
                input: None,
                array: None,
                name: tmp.clone(),
                ty: pty.clone(),
                value: arg.clone(),
            });
            env.insert(pname.clone(), PirExpr::Var(tmp, pty.clone()));
        }
    }
    for stmt in &wrapper.setup {
        emit_setup_stmt(stmt, &mut env, prefix, used, counter);
    }
    subst_expr(&wrapper.ret_expr, &env)
}

fn emit_setup_stmt(
    stmt: &PirStmt,
    env: &mut BTreeMap<String, PirExpr>,
    prefix: &mut Vec<PirStmt>,
    used: &mut BTreeSet<String>,
    counter: &mut usize,
) {
    match stmt {
        PirStmt::Let {
            name, ty, value, ..
        } => {
            let fresh = fresh_temp(name, used, counter);
            prefix.push(PirStmt::Let {
                input: None,
                array: None,
                name: fresh.clone(),
                ty: ty.clone(),
                value: subst_expr(value, env),
            });
            env.insert(name.clone(), PirExpr::Var(fresh, ty.clone()));
        }
        PirStmt::Expr(expr) => prefix.push(PirStmt::Expr(subst_expr(expr, env))),
        PirStmt::Assert {
            cond,
            message,
            line,
        } => prefix.push(PirStmt::Assert {
            cond: subst_expr(cond, env),
            message: subst_expr(message, env),
            line: *line,
        }),
        PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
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
        | PirStmt::Exit(_) => {}
    }
}

fn fresh_temp(hint: &str, used: &mut BTreeSet<String>, counter: &mut usize) -> String {
    loop {
        let id = *counter;
        *counter += 1;
        let name = format!("{INLINE_TEMP_PREFIX}{hint}_{id}");
        if used.insert(name.clone()) {
            return name;
        }
    }
}

const fn is_atomic_arg(expr: &PirExpr) -> bool {
    matches!(
        expr,
        PirExpr::Int(_) | PirExpr::Float(_) | PirExpr::Bool(_) | PirExpr::Null | PirExpr::Var(..)
    )
}

pub(super) fn subst_expr(expr: &PirExpr, env: &BTreeMap<String, PirExpr>) -> PirExpr {
    match expr {
        PirExpr::Var(name, _) => env.get(name).cloned().unwrap_or_else(|| expr.clone()),
        PirExpr::ListLen(name) => match env.get(name) {
            Some(PirExpr::Var(target, _)) => PirExpr::ListLen(target.clone()),
            _ => expr.clone(),
        },
        PirExpr::Field {
            base,
            record_name,
            field,
            ty,
        } => match env.get(base) {
            Some(PirExpr::Var(target, _)) => PirExpr::Field {
                base: target.clone(),
                record_name: record_name.clone(),
                field: field.clone(),
                ty: ty.clone(),
            },
            _ => expr.clone(),
        },
        PirExpr::FieldExpr {
            line,
            base,
            field,
            ty,
        } => PirExpr::FieldExpr {
            line: *line,
            base: Box::new(subst_expr(base, env)),
            field: field.clone(),
            ty: ty.clone(),
        },
        PirExpr::Unary { line, op, expr } => PirExpr::Unary {
            line: *line,
            op: *op,
            expr: Box::new(subst_expr(expr, env)),
        },
        PirExpr::Binary {
            line,
            op,
            left,
            right,
            ty,
        } => PirExpr::Binary {
            line: *line,
            op: *op,
            left: Box::new(subst_expr(left, env)),
            right: Box::new(subst_expr(right, env)),
            ty: ty.clone(),
        },
        PirExpr::Call {
            line,
            callee,
            args,
            ret_ty,
        } => PirExpr::Call {
            line: *line,
            callee: callee.clone(),
            args: args.iter().map(|a| subst_expr(a, env)).collect(),
            ret_ty: ret_ty.clone(),
        },
        _ => subst_expr_extra(expr, env),
    }
}

fn subst_expr_extra(expr: &PirExpr, env: &BTreeMap<String, PirExpr>) -> PirExpr {
    match expr {
        PirExpr::MethodCall {
            line,
            receiver,
            method,
            args,
            ret_ty,
        } => PirExpr::MethodCall {
            line: *line,
            receiver: Box::new(subst_expr(receiver, env)),
            method: method.clone(),
            args: args.iter().map(|a| subst_expr(a, env)).collect(),
            ret_ty: ret_ty.clone(),
        },
        PirExpr::Index {
            line,
            base,
            index,
            ty,
        } => PirExpr::Index {
            line: *line,
            base: Box::new(subst_expr(base, env)),
            index: Box::new(subst_expr(index, env)),
            ty: ty.clone(),
        },
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ty,
        } => PirExpr::Ternary {
            cond: Box::new(subst_expr(cond, env)),
            then_expr: Box::new(subst_expr(then_expr, env)),
            else_expr: Box::new(subst_expr(else_expr, env)),
            ty: ty.clone(),
        },
        PirExpr::CheckContract {
            expr,
            guard,
            fallible,
            line,
        } => PirExpr::CheckContract {
            expr: Box::new(subst_expr(expr, env)),
            guard: guard.clone(),
            fallible: *fallible,
            line: *line,
        },
        PirExpr::CheckRange {
            scalar,
            expr,
            lo,
            hi,
            message,
            line,
        } => PirExpr::CheckRange {
            scalar: *scalar,
            expr: Box::new(subst_expr(expr, env)),
            lo: *lo,
            hi: *hi,
            message: message.clone(),
            line: *line,
        },
        _ => expr.clone(),
    }
}
