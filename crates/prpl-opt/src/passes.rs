//! Real PIR optimization passes (`R26` CSE, `R27` LICM, `@const_eval`, E-graph saturation, `46.8`).
#![allow(clippy::too_many_lines)]
//!
//! Every pass preserves observable output order, first faults (`F002`/`F003`),
//! cleanup (`defer`), and memory limits.

use crate::egraph::saturate_int_expr;
use crate::facts::ModuleFacts;
use prpl_check::Ty;
use prpl_pir::{PirExpr, PirStmt};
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
                if let Some(hit) = lookup_pure_call(value, &cache) {
                    *value = PirExpr::Var(hit, ty.clone());
                    report.pure_calls_reused += 1;
                } else if let Some((key, deps)) = pure_call_key(value, facts) {
                    cache.insert(key, (name.clone(), deps));
                } else if !expr_is_pure(value, facts) {
                    cache.clear();
                }
                invalidate_var(&mut cache, name);
                out.push(stmt);
            }
            PirStmt::Assign { name, value, .. } => {
                if let Some(hit) = lookup_pure_call(value, &cache) {
                    *value = PirExpr::Var(hit, Ty::Unknown);
                    report.pure_calls_reused += 1;
                }
                invalidate_var(&mut cache, name);
                if !expr_is_pure(value, facts) {
                    cache.clear();
                }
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

/// Run guarded loop-invariant code motion (`R27`) over `stmts`.
///
/// Hoists pure `let` bindings that do not depend on the loop induction variable
/// or any variable mutated inside the loop, guarded by `start < end` so empty
/// loops execute zero times and preserve first-fault semantics.
pub fn run_licm(stmts: &mut Vec<PirStmt>, facts: &ModuleFacts, report: &mut PassReport) {
    let mut out = Vec::with_capacity(stmts.len());
    for stmt in std::mem::take(stmts) {
        match stmt {
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                mut body,
            } => {
                run_licm(&mut body, facts, report);
                let mut blocked = BTreeSet::new();
                blocked.insert(var.clone());
                collect_mutated_vars(&body, &mut blocked);

                let mut hoisted = Vec::new();
                let mut kept = Vec::with_capacity(body.len());
                for inner in body {
                    if let PirStmt::Let {
                        ref name,
                        ref value,
                        ..
                    } = inner
                        && expr_is_pure(value, facts)
                        && !expr_uses_any(value, &blocked)
                        && !blocked.contains(name)
                    {
                        hoisted.push(inner);
                        report.invariants_hoisted += 1;
                    } else {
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
                    out.push(loop_stmt);
                } else {
                    let guard_op = if inclusive {
                        prpl_syntax::ast::BinOp::Le
                    } else {
                        prpl_syntax::ast::BinOp::Lt
                    };
                    let mut guarded = hoisted;
                    guarded.push(loop_stmt);
                    out.push(PirStmt::If {
                        cond: PirExpr::Binary {
                            op: guard_op,
                            left: Box::new(start),
                            right: Box::new(end),
                            ty: Ty::Bool,
                            line: 0,
                        },
                        then_body: guarded,
                        else_body: Vec::new(),
                    });
                }
            }
            PirStmt::If {
                cond,
                mut then_body,
                mut else_body,
            } => {
                run_licm(&mut then_body, facts, report);
                run_licm(&mut else_body, facts, report);
                out.push(PirStmt::If {
                    cond,
                    then_body,
                    else_body,
                });
            }
            other => out.push(other),
        }
    }
    *stmts = out;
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
            | PirStmt::MemLimit { body, .. } => run_egraph_pass(body, report),
            _ => {}
        }
    }
}

fn pure_call_key(expr: &PirExpr, facts: &ModuleFacts) -> Option<(String, BTreeSet<String>)> {
    let PirExpr::Call { callee, args, .. } = expr else {
        return None;
    };
    if !facts.is_callee_pure(callee) {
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
        PirExpr::Text(s) => Some(format!("s:{s}")),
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

fn invalidate_var(cache: &mut BTreeMap<String, (String, BTreeSet<String>)>, var: &str) {
    cache.retain(|_, (cached_name, deps)| cached_name != var && !deps.contains(var));
}

fn expr_is_pure(expr: &PirExpr, facts: &ModuleFacts) -> bool {
    match expr {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Text(_)
        | PirExpr::Null
        | PirExpr::Var(_, _)
        | PirExpr::ListLen(_)
        | PirExpr::Field { .. } => true,
        PirExpr::Unary { expr: inner, .. } => expr_is_pure(inner, facts),
        PirExpr::Binary { left, right, .. } => {
            expr_is_pure(left, facts) && expr_is_pure(right, facts)
        }
        PirExpr::Call { callee, args, .. } => {
            facts.is_callee_pure(callee) && args.iter().all(|a| expr_is_pure(a, facts))
        }
        _ => false,
    }
}

fn collect_mutated_vars(stmts: &[PirStmt], out: &mut BTreeSet<String>) {
    for stmt in stmts {
        match stmt {
            PirStmt::Assign { name, .. } => {
                out.insert(name.clone());
            }
            PirStmt::AssignTarget { target, .. } => {
                if let Some(root) = target_root_var(target) {
                    out.insert(root.to_owned());
                }
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_mutated_vars(then_body, out);
                collect_mutated_vars(else_body, out);
            }
            PirStmt::ForRange { var, body, .. } => {
                out.insert(var.clone());
                collect_mutated_vars(body, out);
            }
            PirStmt::ForEach {
                pat_names, body, ..
            } => {
                out.extend(pat_names.iter().cloned());
                collect_mutated_vars(body, out);
            }
            PirStmt::MemLimit { body, .. } => collect_mutated_vars(body, out),
            _ => {}
        }
    }
}

fn target_root_var(expr: &PirExpr) -> Option<&str> {
    match expr {
        PirExpr::Var(name, _) => Some(name.as_str()),
        PirExpr::Index { base, .. } => target_root_var(base),
        PirExpr::Field { base, .. } => Some(base.as_str()),
        _ => None,
    }
}

fn expr_uses_any(expr: &PirExpr, vars: &BTreeSet<String>) -> bool {
    match expr {
        PirExpr::Var(name, _) | PirExpr::ListLen(name) | PirExpr::Field { base: name, .. } => {
            vars.contains(name)
        }
        PirExpr::Unary { expr: inner, .. } => expr_uses_any(inner, vars),
        PirExpr::Binary { left, right, .. } => {
            expr_uses_any(left, vars) || expr_uses_any(right, vars)
        }
        PirExpr::Index { base, index, .. } => {
            expr_uses_any(base, vars) || expr_uses_any(index, vars)
        }
        PirExpr::Call { args, .. } => args.iter().any(|a| expr_uses_any(a, vars)),
        PirExpr::List { items, .. } => items.iter().any(|(_, a)| expr_uses_any(a, vars)),
        _ => false,
    }
}
