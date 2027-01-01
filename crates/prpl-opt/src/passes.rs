//! Real PIR optimization passes (`R26` CSE, `R27` LICM, `@const_eval`, E-graph saturation, `46.8`).
#![allow(clippy::too_many_lines)]
//!
//! Every pass preserves observable output order, first faults (`F002`/`F003`),
//! cleanup (`defer`), and memory limits.

use crate::egraph::saturate_int_expr;
use crate::facts::ModuleFacts;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirStmt};
use prpl_types::Ty;
use std::collections::{BTreeMap, BTreeSet};

/// Counters for real transformations applied by `passes`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PassReport {
    /// Pure calls reused within a block (`R26`).
    pub pure_calls_reused: usize,
    /// Loop-invariant pure bindings hoisted out of loops (`R27`).
    pub invariants_hoisted: usize,
    /// Integer expressions simplified via E-graph equality saturation (`46.9`).
    pub egraph_rewrites: usize,
}

fn cse_let(
    name: &str,
    value: &mut PirExpr,
    ty: &Ty,
    cache: &mut BTreeMap<String, (String, BTreeSet<String>)>,
    facts: &ModuleFacts,
    report: &mut PassReport,
) {
    let scalar_safe = is_cse_value_ty(ty);
    if scalar_safe && let Some(hit) = lookup_pure_call(value, cache) {
        *value = PirExpr::Var(hit, ty.clone());
        report.pure_calls_reused += 1;
        invalidate_written_vars(cache, &[name.to_owned()]);
    } else if scalar_safe && let Some((key, deps)) = pure_call_key(value, facts) {
        invalidate_written_vars(cache, &[name.to_owned()]);
        if !deps.contains(name) {
            cache.insert(key, (name.to_owned(), deps));
        }
    } else {
        if !expr_is_pure_and_reuse_safe(value, facts) {
            cache.clear();
        }
        invalidate_written_vars(cache, &[name.to_owned()]);
    }
}

/// Run block-local pure-call CSE (`R26`) over `stmts`.
///
/// Reuses identical pure calls `(callee, args)` inside a straight-line block,
/// invalidating cached entries whenever any referenced variable is written or an
/// impure statement/branch boundary occurs.
pub fn run_pure_cse(stmts: &mut Vec<PirStmt>, facts: &ModuleFacts, report: &mut PassReport) {
    let mut cache: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    let mut out = Vec::with_capacity(stmts.len());
    let mut tmp_counter = 0usize;

    for mut stmt in std::mem::take(stmts) {
        match &mut stmt {
            PirStmt::Let {
                name, value, ty, ..
            } => {
                cse_let(name, value, ty, &mut cache, facts, report);
                out.push(stmt);
            }
            PirStmt::Assign { name, value, .. } => {
                cse_assign(value, Some(name.as_str()), &mut cache, facts, report);
                out.push(stmt);
            }
            PirStmt::AssignTarget { target, value, .. } => {
                let root = target_root_var(target).map(str::to_owned);
                cse_assign(value, root.as_deref(), &mut cache, facts, report);
                out.push(stmt);
            }
            PirStmt::Return(Some(val)) => {
                if let Some(hit) = lookup_pure_call(val, &cache) {
                    *val = PirExpr::Var(hit, Ty::Unknown);
                    report.pure_calls_reused += 1;
                } else if let Some((key, deps)) = pure_call_key(val, facts) {
                    let tmp = format!("__cse_{tmp_counter}");
                    tmp_counter += 1;
                    cache.insert(key, (tmp, deps));
                }
                out.push(stmt);
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                run_pure_cse(then_body, facts, report);
                run_pure_cse(else_body, facts, report);
                cache.clear();
                out.push(stmt);
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => {
                run_pure_cse(body, facts, report);
                cache.clear();
                out.push(stmt);
            }
            _ => {
                cache.clear();
                out.push(stmt);
            }
        }
    }
    *stmts = out;
}

fn cse_assign(
    value: &mut PirExpr,
    written_var: Option<&str>,
    cache: &mut BTreeMap<String, (String, BTreeSet<String>)>,
    facts: &ModuleFacts,
    report: &mut PassReport,
) {
    if let Some(hit) = lookup_pure_call(value, cache) {
        *value = PirExpr::Var(hit, Ty::Unknown);
        report.pure_calls_reused += 1;
    }
    if let Some(var) = written_var {
        invalidate_written_vars(cache, &[var.to_owned()]);
    } else {
        cache.clear();
    }
    if !expr_is_pure_and_reuse_safe(value, facts) {
        cache.clear();
    }
}

/// Run guarded loop-invariant code motion (`R27`) over `stmts`.
///
/// Hoists pure `let` bindings that do not depend on the loop induction variable
/// or any variable mutated inside the loop, guarded by `start < end` so empty
/// loops execute zero times and preserve first-fault semantics.
pub fn run_licm(stmts: &mut Vec<PirStmt>, facts: &ModuleFacts, report: &mut PassReport) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut stmt in std::mem::take(stmts) {
        match &mut stmt {
            PirStmt::ForRange { .. } => {
                out.push(licm_for_range(stmt, facts, report));
                continue;
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                run_licm(then_body, facts, report);
                run_licm(else_body, facts, report);
            }
            PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::ForEach { body, .. }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => run_licm(body, facts, report),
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
        out.push(stmt);
    }
    *stmts = out;
}

fn licm_for_range(stmt: PirStmt, facts: &ModuleFacts, report: &mut PassReport) -> PirStmt {
    let PirStmt::ForRange {
        var,
        start,
        end,
        inclusive,
        mut body,
    } = stmt
    else {
        return stmt;
    };
    run_licm(&mut body, facts, report);
    if !expr_is_pure_and_reuse_safe(&start, facts) || !expr_is_pure_and_reuse_safe(&end, facts) {
        return PirStmt::ForRange {
            var,
            start,
            end,
            inclusive,
            body,
        };
    }
    let mut blocked = BTreeSet::new();
    blocked.insert(var.clone());
    collect_mutated_vars(&body, &mut blocked);

    let mut hoisted = Vec::new();
    let mut kept = Vec::with_capacity(body.len());
    let mut barrier_hit = false;
    for inner in body {
        if !barrier_hit
            && let PirStmt::Let {
                ref name,
                ref value,
                ..
            } = inner
            && expr_is_pure_and_reuse_safe(value, facts)
            && !expr_uses_any(value, &blocked)
            && !blocked.contains(name)
        {
            hoisted.push(inner);
            report.invariants_hoisted += 1;
        } else {
            if stmt_blocks_hoisting(&inner, facts) {
                barrier_hit = true;
            }
            if let PirStmt::Let { ref name, .. } = inner {
                blocked.insert(name.clone());
            }
            kept.push(inner);
        }
    }
    let loop_stmt = PirStmt::ForRange {
        var,
        start: start.clone(),
        end: end.clone(),
        inclusive,
        body: kept,
    };
    if hoisted.is_empty() {
        return loop_stmt;
    }
    let guard_op = if inclusive {
        prpl_syntax::ast::BinOp::Le
    } else {
        prpl_syntax::ast::BinOp::Lt
    };
    let mut guarded = hoisted;
    guarded.push(loop_stmt);
    PirStmt::If {
        cond: PirExpr::Binary {
            op: guard_op,
            left: Box::new(start),
            right: Box::new(end),
            ty: Ty::Bool,
            line: 0,
        },
        then_body: guarded,
        else_body: Vec::new(),
    }
}

/// Apply E-graph equality saturation to pure integer expressions in `stmts`.
pub fn run_egraph_pass(stmts: &mut [PirStmt], report: &mut PassReport) {
    for stmt in stmts.iter_mut() {
        match stmt {
            PirStmt::Let { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::AssignTarget { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Return(Some(value)) => {
                if let Some(simpler) = saturate_int_expr(value) {
                    *value = simpler;
                    report.egraph_rewrites += 1;
                }
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                run_egraph_pass(then_body, report);
                run_egraph_pass(else_body, report);
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => run_egraph_pass(body, report),
            PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::Return(None)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_) => {}
        }
    }
}

fn is_cse_value_ty(ty: &Ty) -> bool {
    matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text | Ty::Unknown)
}

fn is_allocating_callee(callee: &str) -> bool {
    matches!(callee, "fill" | "array" | "list" | "map" | "set")
}

fn pure_call_key(expr: &PirExpr, facts: &ModuleFacts) -> Option<(String, BTreeSet<String>)> {
    let PirExpr::Call { callee, args, .. } = expr else {
        return None;
    };
    if !facts.is_callee_pure(callee) || is_allocating_callee(callee) {
        return None;
    }
    let mut deps = BTreeSet::new();
    let mut parts = Vec::with_capacity(args.len());
    for a in args {
        parts.push(canonical_arg_key(a, &mut deps)?);
    }
    Some((format!("{callee}({})", parts.join(",")), deps))
}

fn canonical_arg_key(expr: &PirExpr, deps: &mut BTreeSet<String>) -> Option<String> {
    match expr {
        PirExpr::Int(n) => Some(format!("i:{n}")),
        PirExpr::Bool(b) => Some(format!("b:{b}")),
        PirExpr::Text(s) => Some(format!("s:{}:{s}", s.len())),
        PirExpr::Var(name, _) => {
            deps.insert(name.clone());
            Some(format!("v:{name}"))
        }
        _ => None,
    }
}

fn lookup_pure_call(
    expr: &PirExpr,
    cache: &BTreeMap<String, (String, BTreeSet<String>)>,
) -> Option<String> {
    let PirExpr::Call { callee, args, .. } = expr else {
        return None;
    };
    let mut dummy = BTreeSet::new();
    let mut parts = Vec::with_capacity(args.len());
    for a in args {
        parts.push(canonical_arg_key(a, &mut dummy)?);
    }
    let key = format!("{callee}({})", parts.join(","));
    cache.get(&key).map(|(var, _)| var.clone())
}

fn invalidate_written_vars(
    cache: &mut BTreeMap<String, (String, BTreeSet<String>)>,
    vars: &[String],
) {
    cache.retain(|_, (cached_name, deps)| {
        !vars
            .iter()
            .any(|var| cached_name == var || deps.contains(var))
    });
}

/// Shared pure-call / pure-expression eligibility guard for both CSE (`R26`) and LICM (`R27`).
///
/// Rejects impure callees, potential division/modulo faults, indexing, and non-scalar side effects
/// so first-fault, cleanup, and empty-loop semantics are preserved identically.
pub(crate) fn expr_is_pure_and_reuse_safe(expr: &PirExpr, facts: &ModuleFacts) -> bool {
    match expr {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Text(_)
        | PirExpr::Null
        | PirExpr::Var(_, _)
        | PirExpr::ListLen(_)
        | PirExpr::Field { .. } => true,
        PirExpr::Unary { expr: inner, .. } => expr_is_pure_and_reuse_safe(inner, facts),
        PirExpr::Binary {
            op, left, right, ..
        } => {
            !matches!(
                op,
                prpl_syntax::ast::BinOp::Div | prpl_syntax::ast::BinOp::Rem
            ) && expr_is_pure_and_reuse_safe(left, facts)
                && expr_is_pure_and_reuse_safe(right, facts)
        }
        PirExpr::Call { callee, args, .. } => {
            facts.is_callee_pure(callee)
                && !is_allocating_callee(callee)
                && args.iter().all(|a| expr_is_pure_and_reuse_safe(a, facts))
        }
        PirExpr::Word { .. }
        | PirExpr::Decimal(_)
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::FieldExpr { .. }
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
        | PirExpr::ForExpr(_, _) => false,
    }
}

/// True when `stmt` may alter control flow (`skip`/`stop`/`return`/`exit`), register cleanup
/// (`defer`), perform I/O, or raise an earlier fault — preventing later bindings from hoisting above it.
fn stmt_blocks_hoisting(stmt: &PirStmt, facts: &ModuleFacts) -> bool {
    match stmt {
        PirStmt::Let { value, .. } | PirStmt::Assign { value, .. } | PirStmt::Expr(value) => {
            !expr_is_pure_and_reuse_safe(value, facts)
        }
        PirStmt::If {
            cond,
            then_body,
            else_body,
        } => {
            !expr_is_pure_and_reuse_safe(cond, facts)
                || then_body.iter().any(|s| stmt_blocks_hoisting(s, facts))
                || else_body.iter().any(|s| stmt_blocks_hoisting(s, facts))
        }
        PirStmt::ForRange { body, .. }
        | PirStmt::ForEach { body, .. }
        | PirStmt::MemLimit { body, .. } => body.iter().any(|s| stmt_blocks_hoisting(s, facts)),
        _ => true,
    }
}

fn collect_mutated_vars(stmts: &[PirStmt], out: &mut BTreeSet<String>) {
    struct MutatedVarsCollector<'a>(&'a mut BTreeSet<String>);

    impl Visitor for MutatedVarsCollector<'_> {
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
                    if let Some(root) = target_root_var(target) {
                        self.0.insert(root.to_owned());
                    }
                }
                PirStmt::ForEach {
                    pat_names: names, ..
                }
                | PirStmt::LetPattern { names, .. } => {
                    self.0.extend(names.iter().cloned());
                }
                PirStmt::Let { .. }
                | PirStmt::If { .. }
                | PirStmt::While { .. }
                | PirStmt::Forever { .. }
                | PirStmt::MemLimit { .. }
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
            walk_stmt(self, stmt)
        }
    }

    let _ = MutatedVarsCollector(out).block(stmts);
}

fn target_root_var(expr: &PirExpr) -> Option<&str> {
    match expr {
        PirExpr::Var(name, _) => Some(name.as_str()),
        PirExpr::Index { base, .. }
        | PirExpr::FieldExpr { base, .. }
        | PirExpr::Slice { base, .. } => target_root_var(base),
        PirExpr::Field { base, .. } => Some(base.as_str()),
        _ => None,
    }
}

fn expr_uses_any(expr: &PirExpr, vars: &BTreeSet<String>) -> bool {
    struct VarUseFinder<'a>(&'a BTreeSet<String>);

    impl Visitor for VarUseFinder<'_> {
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

    VarUseFinder(vars).expr(expr).is_err()
}
