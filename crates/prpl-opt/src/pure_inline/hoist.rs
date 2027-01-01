//! Safe repeated-precondition hoisting and single-use inline temp folding for
//! [`super::optimize_pure_hot_wrappers`].

use super::{INLINE_TEMP_PREFIX, subst_expr};
use crate::OptReport;
use crate::facts::ModuleFacts;
use crate::passes::expr_is_pure_and_reuse_safe;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirStmt};
use prpl_syntax::ast::BinOp;
use prpl_types::Ty;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn fold_inline_temps(stmts: &mut Vec<PirStmt>) {
    for stmt in stmts.iter_mut() {
        recurse_fold_temps(stmt);
    }
    let mut out = Vec::with_capacity(stmts.len());
    let mut idx = 0usize;
    while idx < stmts.len() {
        if idx + 1 < stmts.len()
            && let PirStmt::Let {
                input: None,
                array: None,
                name,
                value,
                ..
            } = &stmts[idx]
            && name.starts_with(INLINE_TEMP_PREFIX)
            && count_var_uses_stmt(&stmts[idx + 1], name) == 1
            && stmts[idx + 2..]
                .iter()
                .all(|s| count_var_uses_stmt(s, name) == 0)
            && let Some(folded) = try_fold_temp_into_stmt(&stmts[idx + 1], name, value)
        {
            out.push(folded);
            idx += 2;
            continue;
        }
        out.push(stmts[idx].clone());
        idx += 1;
    }
    *stmts = out;
}

fn recurse_fold_temps(stmt: &mut PirStmt) {
    match stmt {
        PirStmt::If {
            then_body,
            else_body,
            ..
        } => {
            fold_inline_temps(then_body);
            fold_inline_temps(else_body);
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::While { body, .. }
        | PirStmt::Forever { body }
        | PirStmt::CapFor { body, .. }
        | PirStmt::ForRecordList { body, .. }
        | PirStmt::MemLimit { body, .. } => fold_inline_temps(body),
        PirStmt::Let {
            value: PirExpr::ForExpr(inner, _),
            ..
        }
        | PirStmt::Assign {
            value: PirExpr::ForExpr(inner, _),
            ..
        }
        | PirStmt::Yield(PirExpr::ForExpr(inner, _))
        | PirStmt::Expr(PirExpr::ForExpr(inner, _))
        | PirStmt::Return(Some(PirExpr::ForExpr(inner, _))) => recurse_fold_temps(inner),
        PirStmt::Let { .. }
        | PirStmt::LetPattern { .. }
        | PirStmt::LoadCsv { .. }
        | PirStmt::Assign { .. }
        | PirStmt::AssignTarget { .. }
        | PirStmt::Skip
        | PirStmt::Stop
        | PirStmt::Defer(_)
        | PirStmt::Yield(_)
        | PirStmt::Return(_)
        | PirStmt::Print(_)
        | PirStmt::Assert { .. }
        | PirStmt::Exit(_)
        | PirStmt::Expr(_) => {}
    }
}

fn try_fold_temp_into_stmt(stmt: &PirStmt, temp: &str, replacement: &PirExpr) -> Option<PirStmt> {
    let env = BTreeMap::from([(temp.to_owned(), replacement.clone())]);
    match stmt {
        PirStmt::Yield(expr) => Some(PirStmt::Yield(subst_expr(expr, &env))),
        PirStmt::Return(Some(expr)) => Some(PirStmt::Return(Some(subst_expr(expr, &env)))),
        PirStmt::Expr(expr) => Some(PirStmt::Expr(subst_expr(expr, &env))),
        PirStmt::Assign {
            ty,
            line,
            name,
            op,
            value,
        } if name != temp => Some(PirStmt::Assign {
            ty: ty.clone(),
            line: *line,
            name: name.clone(),
            op: *op,
            value: subst_expr(value, &env),
        }),
        PirStmt::Let {
            input,
            array,
            name,
            ty,
            value,
        } if name != temp => Some(PirStmt::Let {
            input: input.clone(),
            array: array.clone(),
            name: name.clone(),
            ty: ty.clone(),
            value: subst_expr(value, &env),
        }),
        _ => None,
    }
}

fn count_var_uses_stmt(stmt: &PirStmt, target: &str) -> usize {
    struct UseCounter<'a> {
        target: &'a str,
        count: usize,
    }
    impl Visitor for UseCounter<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Var(n, _) | PirExpr::Field { base: n, .. } | PirExpr::ListLen(n) => {
                    if n == self.target {
                        self.count += 1;
                    }
                }
                PirExpr::Int(_)
                | PirExpr::Word { .. }
                | PirExpr::Float(_)
                | PirExpr::Decimal(_)
                | PirExpr::Bool(_)
                | PirExpr::Null
                | PirExpr::Text(_)
                | PirExpr::Format(_)
                | PirExpr::List { .. }
                | PirExpr::RecordLit { .. }
                | PirExpr::CheckContract { .. }
                | PirExpr::CheckRecord { .. }
                | PirExpr::Ternary { .. }
                | PirExpr::Range { .. }
                | PirExpr::FieldExpr { .. }
                | PirExpr::Unary { .. }
                | PirExpr::Binary { .. }
                | PirExpr::Call { .. }
                | PirExpr::MethodCall { .. }
                | PirExpr::IndirectCall { .. }
                | PirExpr::Index { .. }
                | PirExpr::Slice { .. }
                | PirExpr::As { .. }
                | PirExpr::Quantity { .. }
                | PirExpr::CheckRange { .. }
                | PirExpr::Is { .. }
                | PirExpr::OrElse { .. }
                | PirExpr::Lambda { .. }
                | PirExpr::Spread(_)
                | PirExpr::ForExpr(..) => {}
            }
            walk_expr(self, expr)
        }
    }
    let mut counter = UseCounter { target, count: 0 };
    let _ = counter.stmt(stmt);
    counter.count
}

pub(super) fn hoist_loop_preconditions(
    stmts: &mut Vec<PirStmt>,
    facts: &ModuleFacts,
    report: &mut OptReport,
) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut stmt in std::mem::take(stmts) {
        let hoisted_guard = match &mut stmt {
            PirStmt::ForRange { .. } => extract_hoisted_preconditions(&mut stmt, facts, report),
            PirStmt::Let {
                value: PirExpr::ForExpr(inner, _),
                ..
            }
            | PirStmt::Return(Some(PirExpr::ForExpr(inner, _))) => {
                extract_hoisted_preconditions(inner, facts, report)
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                hoist_loop_preconditions(then_body, facts, report);
                hoist_loop_preconditions(else_body, facts, report);
                None
            }
            PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::ForEach { body, .. }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => {
                hoist_loop_preconditions(body, facts, report);
                None
            }
            _ => None,
        };
        if let Some(guard_stmt) = hoisted_guard {
            out.push(guard_stmt);
        }
        out.push(stmt);
    }
    *stmts = out;
}

fn extract_hoisted_preconditions(
    stmt: &mut PirStmt,
    facts: &ModuleFacts,
    report: &mut OptReport,
) -> Option<PirStmt> {
    let PirStmt::ForRange {
        var,
        start,
        end,
        inclusive,
        body,
    } = stmt
    else {
        return None;
    };
    hoist_loop_preconditions(body, facts, report);
    if !expr_is_pure_and_reuse_safe(start, facts) || !expr_is_pure_and_reuse_safe(end, facts) {
        return None;
    }
    let mut blocked = BTreeSet::new();
    blocked.insert(var.clone());
    collect_mutated(body, &mut blocked);
    let proven_arr = proven_in_bounds_array(start, end, *inclusive, &blocked);

    let mut hoisted = Vec::new();
    let mut kept = Vec::with_capacity(body.len());
    let mut barrier_hit = false;
    for inner in std::mem::take(body) {
        if !barrier_hit && is_hoistable_precondition(&inner, &blocked, facts) {
            hoisted.push(inner);
            report.invariants_hoisted += 1;
        } else {
            if !is_non_faulting_let(&inner, var, proven_arr, facts) {
                barrier_hit = true;
            }
            if let PirStmt::Let { ref name, .. } = inner {
                blocked.insert(name.clone());
            }
            kept.push(inner);
        }
    }
    *body = kept;
    if hoisted.is_empty() {
        return None;
    }
    let op = if *inclusive { BinOp::Le } else { BinOp::Lt };
    Some(PirStmt::If {
        cond: PirExpr::Binary {
            op,
            left: Box::new(start.clone()),
            right: Box::new(end.clone()),
            ty: Ty::Bool,
            line: 0,
        },
        then_body: hoisted,
        else_body: Vec::new(),
    })
}

fn is_hoistable_precondition(
    stmt: &PirStmt,
    blocked: &BTreeSet<String>,
    facts: &ModuleFacts,
) -> bool {
    match stmt {
        PirStmt::Expr(
            PirExpr::CheckContract {
                expr,
                fallible: false,
                ..
            }
            | PirExpr::CheckRange { expr, .. },
        ) => expr_is_pure_and_reuse_safe(expr, facts) && !expr_mentions_any(expr, blocked),
        PirStmt::Assert { cond, message, .. } => {
            expr_is_pure_and_reuse_safe(cond, facts)
                && expr_is_pure_and_reuse_safe(message, facts)
                && !expr_mentions_any(cond, blocked)
                && !expr_mentions_any(message, blocked)
        }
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

fn proven_in_bounds_array<'a>(
    start: &PirExpr,
    end: &'a PirExpr,
    inclusive: bool,
    blocked: &BTreeSet<String>,
) -> Option<&'a str> {
    if inclusive || !matches!(start, PirExpr::Int(0)) {
        return None;
    }
    let arr = match end {
        PirExpr::ListLen(name) => name.as_str(),
        PirExpr::Call { callee, args, .. } if callee == "len" => match args.as_slice() {
            [PirExpr::Var(name, _)] => name.as_str(),
            _ => return None,
        },
        _ => return None,
    };
    (!blocked.contains(arr)).then_some(arr)
}

fn is_non_faulting_let(
    stmt: &PirStmt,
    loop_var: &str,
    proven_arr: Option<&str>,
    facts: &ModuleFacts,
) -> bool {
    let PirStmt::Let { value, .. } = stmt else {
        return false;
    };
    if expr_is_pure_and_reuse_safe(value, facts) {
        return true;
    }
    matches!(
        (value, proven_arr),
        (PirExpr::Index { base, index, .. }, Some(arr))
            if matches!(base.as_ref(), PirExpr::Var(b, _) if b == arr)
                && matches!(index.as_ref(), PirExpr::Var(i, _) if i == loop_var)
    )
}

pub(super) fn collect_mutated(stmts: &[PirStmt], out: &mut BTreeSet<String>) {
    struct MutCollector<'a>(&'a mut BTreeSet<String>);
    impl Visitor for MutCollector<'_> {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            match stmt {
                PirStmt::Assign { name, .. }
                | PirStmt::ForRange { var: name, .. }
                | PirStmt::CapFor { var: name, .. }
                | PirStmt::ForRecordList { var: name, .. }
                | PirStmt::LoadCsv { var_name: name, .. } => {
                    self.0.insert(name.clone());
                }
                PirStmt::AssignTarget { target, .. } => {
                    if let Some(root) = target_root(target) {
                        self.0.insert(root.to_owned());
                    }
                }
                PirStmt::ForEach { pat_names, .. }
                | PirStmt::LetPattern {
                    names: pat_names, ..
                } => {
                    self.0.extend(pat_names.iter().cloned());
                }
                PirStmt::Let { .. }
                | PirStmt::If { .. }
                | PirStmt::While { .. }
                | PirStmt::Forever { .. }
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
    }
    let _ = MutCollector(out).block(stmts);
}

pub(super) fn target_root(expr: &PirExpr) -> Option<&str> {
    match expr {
        PirExpr::Var(name, _) => Some(name.as_str()),
        PirExpr::Index { base, .. }
        | PirExpr::FieldExpr { base, .. }
        | PirExpr::Slice { base, .. } => target_root(base),
        PirExpr::Field { base, .. } => Some(base.as_str()),
        _ => None,
    }
}

fn expr_mentions_any(expr: &PirExpr, vars: &BTreeSet<String>) -> bool {
    struct MentionFinder<'a>(&'a BTreeSet<String>);
    impl Visitor for MentionFinder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Var(name, _)
                | PirExpr::ListLen(name)
                | PirExpr::Field { base: name, .. }
                    if self.0.contains(name) =>
                {
                    Err(())
                }
                _ => walk_expr(self, expr),
            }
        }
    }
    MentionFinder(vars).expr(expr).is_err()
}
