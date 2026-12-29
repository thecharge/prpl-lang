//! Unified per-PIR-value facts and bounded integer range widening (`20.2`, `20.5`).
//!
//! Computes:
//! - Bounded integer interval lattice [`IntRange`] with widening across cyclic SCCs
//! - Per-value unified [`ValueFacts`] (`range`, `ownership`, `effect`, `last_use`, `proof_deps`)
//!   consumed by `prpl-opt` and all target backends.

use crate::facts::{EffectClass, FnFacts, ModuleFacts, classify_builtin};
use prpl_pir::{PirExpr, PirFn, PirStmt};
use prpl_syntax::ast::{BinOp, UnaryOp};
use std::collections::{BTreeMap, BTreeSet};

/// Widening iteration threshold for cyclic SCC integer range convergence (`20.2`).
pub const RANGE_WIDENING_THRESHOLD: usize = 8;

/// Closed integer interval lattice `[min, max]` where `None` represents an unbounded endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntRange {
    /// Inclusive lower bound (`None` = `-inf`).
    pub min: Option<i64>,
    /// Inclusive upper bound (`None` = `+inf`).
    pub max: Option<i64>,
}

impl IntRange {
    /// Unbounded interval `[-inf, +inf]`.
    pub const TOP: Self = Self {
        min: None,
        max: None,
    };

    /// Exact constant interval `[v, v]`.
    #[must_use]
    pub const fn constant(v: i64) -> Self {
        Self {
            min: Some(v),
            max: Some(v),
        }
    }

    /// Bounded interval `[lo, hi]`.
    #[must_use]
    pub const fn interval(lo: i64, hi: i64) -> Self {
        if lo <= hi {
            Self {
                min: Some(lo),
                max: Some(hi),
            }
        } else {
            Self::TOP
        }
    }

    /// Least upper bound (join) of two intervals.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        let min = match (self.min, other.min) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => None,
        };
        let max = match (self.max, other.max) {
            (Some(a), Some(b)) => Some(a.max(b)),
            _ => None,
        };
        Self { min, max }
    }

    /// Sound widening operator: keeps growing bounds up to `threshold` steps,
    /// then widens any unstable bound to infinity so SCC fixpoints always terminate.
    #[must_use]
    pub fn widen(prev: Self, next: Self, step: usize, threshold: usize) -> Self {
        let joined = prev.join(next);
        if step < threshold {
            return joined;
        }
        let min = if joined.min == prev.min {
            prev.min
        } else {
            None
        };
        let max = if joined.max == prev.max {
            prev.max
        } else {
            None
        };
        Self { min, max }
    }

    /// Evaluate unary arithmetic over an interval.
    #[must_use]
    pub fn eval_unary(op: UnaryOp, inner: Self) -> Self {
        match op {
            UnaryOp::Neg => {
                let min = inner.max.and_then(i64::checked_neg);
                let max = inner.min.and_then(i64::checked_neg);
                Self { min, max }
            }
            UnaryOp::Not | UnaryOp::Complement => Self::TOP,
        }
    }

    /// Evaluate binary integer arithmetic over two intervals.
    #[must_use]
    pub fn eval_binary(op: BinOp, l: Self, r: Self) -> Self {
        match op {
            BinOp::Add => Self {
                min: l.min.zip(r.min).and_then(|(a, b)| a.checked_add(b)),
                max: l.max.zip(r.max).and_then(|(a, b)| a.checked_add(b)),
            },
            BinOp::Sub => Self {
                min: l.min.zip(r.max).and_then(|(a, b)| a.checked_sub(b)),
                max: l.max.zip(r.min).and_then(|(a, b)| a.checked_sub(b)),
            },
            BinOp::Mul => mul_range(l, r),
            _ => Self::TOP,
        }
    }
}

fn mul_range(l: IntRange, r: IntRange) -> IntRange {
    let (Some(lmin), Some(lmax), Some(rmin), Some(rmax)) = (l.min, l.max, r.min, r.max) else {
        return IntRange::TOP;
    };
    let products = [
        lmin.checked_mul(rmin),
        lmin.checked_mul(rmax),
        lmax.checked_mul(rmin),
        lmax.checked_mul(rmax),
    ];
    if products.iter().any(Option::is_none) {
        return IntRange::TOP;
    }
    let vals: Vec<i64> = products.into_iter().flatten().collect();
    let min = vals.iter().copied().min();
    let max = vals.iter().copied().max();
    IntRange { min, max }
}

/// Ownership classification for a single PIR binding (`20.5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipKind {
    /// Uniquely owned local value that does not escape; eligible for in-place reuse.
    OwnedUnique,
    /// Read-only non-escaping borrow (e.g., proven read-only function parameter).
    BorrowedReadOnly,
    /// Escapes via return, container store, closure, or mutating/unknown call.
    SharedEscaped,
}

/// Unified per-PIR-value fact record (`20.5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueFacts {
    /// Proven integer interval (`IntRange::TOP` for non-int or unbounded values).
    pub range: IntRange,
    /// Ownership and escape classification.
    pub ownership: OwnershipKind,
    /// Effect class of the defining expression.
    pub effect: EffectClass,
    /// Zero-based top-level statement index of the value's last use in the function, if any.
    pub last_use: Option<usize>,
    /// Upstream bindings and callees whose facts this value's proof depends on.
    pub proof_deps: BTreeSet<String>,
}

/// Unified value-fact table for a single PIR function (`20.5`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FunctionValueFacts {
    /// Facts keyed by PIR binding or parameter name.
    pub values: BTreeMap<String, ValueFacts>,
}

/// Compute unified per-PIR-value facts for every parameter and binding in `f`.
#[must_use]
pub fn compute_value_facts(f: &PirFn, module_facts: &ModuleFacts) -> FunctionValueFacts {
    let mut env_ranges: BTreeMap<String, IntRange> = BTreeMap::new();
    let mut values: BTreeMap<String, ValueFacts> = BTreeMap::new();
    let fn_facts = module_facts.functions.get(&f.name);
    let last_uses = compute_last_uses(&f.body);
    let escaped = collect_escaped_bindings(&f.body, module_facts);

    for (idx, (param, _)) in f.params.iter().enumerate() {
        let ro = fn_facts
            .and_then(|ff| ff.readonly_params.get(idx).copied())
            .unwrap_or(false);
        let ownership = if ro {
            OwnershipKind::BorrowedReadOnly
        } else {
            OwnershipKind::SharedEscaped
        };
        env_ranges.insert(param.clone(), IntRange::TOP);
        values.insert(
            param.clone(),
            ValueFacts {
                range: IntRange::TOP,
                ownership,
                effect: EffectClass::Pure,
                last_use: last_uses.get(param).copied(),
                proof_deps: BTreeSet::new(),
            },
        );
    }

    collect_stmt_value_facts(
        &f.body,
        module_facts,
        &mut env_ranges,
        &last_uses,
        &escaped,
        &mut values,
    );

    FunctionValueFacts { values }
}

fn record_let_value_fact(
    name: &str,
    value: &PirExpr,
    module_facts: &ModuleFacts,
    env_ranges: &mut BTreeMap<String, IntRange>,
    last_uses: &BTreeMap<String, usize>,
    escaped: &BTreeSet<String>,
    values: &mut BTreeMap<String, ValueFacts>,
) {
    let range = eval_expr_range(value, env_ranges, &module_facts.functions);
    let effect = eval_expr_effect(value, module_facts);
    let mut proof_deps = BTreeSet::new();
    collect_expr_deps(value, &mut proof_deps);
    let ownership = if escaped.contains(name) {
        OwnershipKind::SharedEscaped
    } else {
        OwnershipKind::OwnedUnique
    };
    env_ranges.insert(name.to_owned(), range);
    values.insert(
        name.to_owned(),
        ValueFacts {
            range,
            ownership,
            effect,
            last_use: last_uses.get(name).copied(),
            proof_deps,
        },
    );
}

fn record_for_range_value_fact(
    var: &str,
    start: &PirExpr,
    end: &PirExpr,
    module_facts: &ModuleFacts,
    env_ranges: &mut BTreeMap<String, IntRange>,
    last_uses: &BTreeMap<String, usize>,
    values: &mut BTreeMap<String, ValueFacts>,
) {
    let lo = eval_expr_range(start, env_ranges, &module_facts.functions).min;
    let hi = eval_expr_range(end, env_ranges, &module_facts.functions).max;
    let iter_range = IntRange { min: lo, max: hi };
    env_ranges.insert(var.to_owned(), iter_range);
    values.insert(
        var.to_owned(),
        ValueFacts {
            range: iter_range,
            ownership: OwnershipKind::OwnedUnique,
            effect: EffectClass::Pure,
            last_use: last_uses.get(var).copied(),
            proof_deps: BTreeSet::new(),
        },
    );
}

fn collect_stmt_value_facts(
    stmts: &[PirStmt],
    module_facts: &ModuleFacts,
    env_ranges: &mut BTreeMap<String, IntRange>,
    last_uses: &BTreeMap<String, usize>,
    escaped: &BTreeSet<String>,
    values: &mut BTreeMap<String, ValueFacts>,
) {
    for stmt in stmts {
        match stmt {
            PirStmt::Let { name, value, .. } => {
                record_let_value_fact(
                    name,
                    value,
                    module_facts,
                    env_ranges,
                    last_uses,
                    escaped,
                    values,
                );
            }
            PirStmt::Assign { name, value, .. } => {
                let next_range = eval_expr_range(value, env_ranges, &module_facts.functions);
                let joined = env_ranges
                    .get(name)
                    .copied()
                    .map_or(next_range, |prev| prev.join(next_range));
                env_ranges.insert(name.clone(), joined);
                if let Some(vf) = values.get_mut(name) {
                    vf.range = joined;
                    vf.effect = join_effect(vf.effect, eval_expr_effect(value, module_facts));
                    collect_expr_deps(value, &mut vf.proof_deps);
                }
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                for branch in [then_body, else_body] {
                    collect_stmt_value_facts(
                        branch,
                        module_facts,
                        env_ranges,
                        last_uses,
                        escaped,
                        values,
                    );
                }
            }
            PirStmt::ForRange {
                var,
                start,
                end,
                body,
                ..
            } => {
                record_for_range_value_fact(
                    var,
                    start,
                    end,
                    module_facts,
                    env_ranges,
                    last_uses,
                    values,
                );
                collect_stmt_value_facts(
                    body,
                    module_facts,
                    env_ranges,
                    last_uses,
                    escaped,
                    values,
                );
            }
            PirStmt::ForEach { body, .. } | PirStmt::MemLimit { body, .. } => {
                collect_stmt_value_facts(
                    body,
                    module_facts,
                    env_ranges,
                    last_uses,
                    escaped,
                    values,
                );
            }
            _ => {}
        }
    }
}

/// Compute bounded integer return ranges across a single Tarjan SCC with widening (`20.2`).
pub(crate) fn compute_scc_return_ranges(
    members: &[String],
    fn_map: &BTreeMap<&str, &PirFn>,
    resolved: &BTreeMap<String, FnFacts>,
) -> BTreeMap<String, Option<IntRange>> {
    let mut current: BTreeMap<String, Option<IntRange>> =
        members.iter().map(|m| (m.clone(), None)).collect();
    let max_iters = RANGE_WIDENING_THRESHOLD + 4;

    for step in 0..max_iters {
        let mut changed = false;
        let mut next_map = current.clone();

        for name in members {
            let Some(f) = fn_map.get(name.as_str()) else {
                continue;
            };
            let inferred = infer_fn_return_range(f, resolved, &current);
            let updated = match (current.get(name).copied().flatten(), inferred) {
                (None, Some(r)) => Some(r),
                (Some(prev), Some(r)) => {
                    Some(IntRange::widen(prev, r, step, RANGE_WIDENING_THRESHOLD))
                }
                (prev, None) => prev,
            };
            if updated != current[name] {
                changed = true;
            }
            next_map.insert(name.clone(), updated);
        }

        current = next_map;
        if !changed {
            break;
        }
    }
    current
}

fn infer_fn_return_range(
    f: &PirFn,
    resolved: &BTreeMap<String, FnFacts>,
    scc_ranges: &BTreeMap<String, Option<IntRange>>,
) -> Option<IntRange> {
    let mut env = BTreeMap::new();
    for (param, _) in &f.params {
        env.insert(param.clone(), IntRange::TOP);
    }
    collect_return_range_stmts(&f.body, &mut env, resolved, scc_ranges)
}

fn collect_return_range_stmts(
    stmts: &[PirStmt],
    env: &mut BTreeMap<String, IntRange>,
    resolved: &BTreeMap<String, FnFacts>,
    scc_ranges: &BTreeMap<String, Option<IntRange>>,
) -> Option<IntRange> {
    let mut acc: Option<IntRange> = None;
    for stmt in stmts {
        match stmt {
            PirStmt::Let { name, value, .. } => {
                let r = eval_expr_range_scc(value, env, resolved, scc_ranges);
                env.insert(name.clone(), r);
            }
            PirStmt::Assign { name, value, .. } => {
                let r = eval_expr_range_scc(value, env, resolved, scc_ranges);
                let joined = env.get(name).copied().map_or(r, |prev| prev.join(r));
                env.insert(name.clone(), joined);
            }
            PirStmt::Return(Some(expr)) => {
                if let Some(r) = eval_expr_range_scc_opt(expr, env, resolved, scc_ranges) {
                    acc = Some(acc.map_or(r, |prev| prev.join(r)));
                }
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                let mut then_env = env.clone();
                if let Some(r) =
                    collect_return_range_stmts(then_body, &mut then_env, resolved, scc_ranges)
                {
                    acc = Some(acc.map_or(r, |prev| prev.join(r)));
                }
                let mut else_env = env.clone();
                if let Some(r) =
                    collect_return_range_stmts(else_body, &mut else_env, resolved, scc_ranges)
                {
                    acc = Some(acc.map_or(r, |prev| prev.join(r)));
                }
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::MemLimit { body, .. } => {
                if let Some(r) = collect_return_range_stmts(body, env, resolved, scc_ranges) {
                    acc = Some(acc.map_or(r, |prev| prev.join(r)));
                }
            }
            _ => {}
        }
    }
    acc
}

fn eval_expr_range(
    expr: &PirExpr,
    env: &BTreeMap<String, IntRange>,
    resolved: &BTreeMap<String, FnFacts>,
) -> IntRange {
    eval_expr_range_scc(expr, env, resolved, &BTreeMap::new())
}

fn eval_expr_range_scc(
    expr: &PirExpr,
    env: &BTreeMap<String, IntRange>,
    resolved: &BTreeMap<String, FnFacts>,
    scc_ranges: &BTreeMap<String, Option<IntRange>>,
) -> IntRange {
    eval_expr_range_scc_opt(expr, env, resolved, scc_ranges).unwrap_or(IntRange::TOP)
}

fn eval_expr_range_scc_opt(
    expr: &PirExpr,
    env: &BTreeMap<String, IntRange>,
    resolved: &BTreeMap<String, FnFacts>,
    scc_ranges: &BTreeMap<String, Option<IntRange>>,
) -> Option<IntRange> {
    match expr {
        PirExpr::Int(v) => Some(IntRange::constant(*v)),
        PirExpr::Var(name, _) => Some(env.get(name).copied().unwrap_or(IntRange::TOP)),
        PirExpr::Unary {
            op, expr: inner, ..
        } => eval_expr_range_scc_opt(inner, env, resolved, scc_ranges)
            .map(|r| IntRange::eval_unary(*op, r)),
        PirExpr::Binary {
            op, left, right, ..
        } => {
            let l = eval_expr_range_scc_opt(left, env, resolved, scc_ranges)?;
            let r = eval_expr_range_scc_opt(right, env, resolved, scc_ranges)?;
            Some(IntRange::eval_binary(*op, l, r))
        }
        PirExpr::Call { callee, .. } => {
            if let Some(scc_entry) = scc_ranges.get(callee) {
                *scc_entry
            } else {
                Some(
                    resolved
                        .get(callee)
                        .and_then(|ff| ff.return_range)
                        .unwrap_or(IntRange::TOP),
                )
            }
        }
        _ => Some(IntRange::TOP),
    }
}

fn eval_expr_effect(expr: &PirExpr, facts: &ModuleFacts) -> EffectClass {
    match expr {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Text(_)
        | PirExpr::Null
        | PirExpr::Var(_, _)
        | PirExpr::ListLen(_)
        | PirExpr::Field { .. } => EffectClass::Pure,
        PirExpr::Unary { expr: inner, .. } => eval_expr_effect(inner, facts),
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => join_effect(
            eval_expr_effect(left, facts),
            eval_expr_effect(right, facts),
        ),
        PirExpr::Call { callee, args, .. } => {
            let base = facts
                .functions
                .get(callee)
                .and_then(|ff| ff.effect)
                .unwrap_or_else(|| classify_builtin(callee));
            args.iter().fold(base, |acc, arg| {
                join_effect(acc, eval_expr_effect(arg, facts))
            })
        }
        PirExpr::List { items, .. } => items.iter().fold(EffectClass::Pure, |acc, (_, item)| {
            join_effect(acc, eval_expr_effect(item, facts))
        }),
        _ => EffectClass::Impure,
    }
}

const fn join_effect(a: EffectClass, b: EffectClass) -> EffectClass {
    match (a, b) {
        (EffectClass::Impure, _) | (_, EffectClass::Impure) => EffectClass::Impure,
        (EffectClass::ReadOnly, _) | (_, EffectClass::ReadOnly) => EffectClass::ReadOnly,
        (EffectClass::Pure, EffectClass::Pure) => EffectClass::Pure,
    }
}

fn collect_expr_deps(expr: &PirExpr, out: &mut BTreeSet<String>) {
    match expr {
        PirExpr::Var(name, _) | PirExpr::ListLen(name) | PirExpr::Field { base: name, .. } => {
            out.insert(name.clone());
        }
        PirExpr::Unary { expr: inner, .. } => collect_expr_deps(inner, out),
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => {
            collect_expr_deps(left, out);
            collect_expr_deps(right, out);
        }
        PirExpr::Call { callee, args, .. } => {
            out.insert(format!("fn:{callee}"));
            for arg in args {
                collect_expr_deps(arg, out);
            }
        }
        PirExpr::List { items, .. } => {
            for (_, item) in items {
                collect_expr_deps(item, out);
            }
        }
        _ => {}
    }
}

fn compute_last_uses(stmts: &[PirStmt]) -> BTreeMap<String, usize> {
    let mut last_uses = BTreeMap::new();
    for (idx, stmt) in stmts.iter().enumerate() {
        let mut refs = BTreeSet::new();
        collect_stmt_var_refs(stmt, &mut refs);
        for name in refs {
            last_uses.insert(name, idx);
        }
    }
    last_uses
}

fn collect_stmt_var_refs(stmt: &PirStmt, out: &mut BTreeSet<String>) {
    struct Collector<'a>(&'a mut BTreeSet<String>);
    impl prpl_pir::visit::Visitor for Collector<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Var(name, _)
                | PirExpr::ListLen(name)
                | PirExpr::Field { base: name, .. } => {
                    self.0.insert(name.clone());
                }
                _ => {}
            }
            prpl_pir::visit::walk_expr(self, expr)
        }
    }
    let _ = prpl_pir::visit::walk_stmt(&mut Collector(out), stmt);
}

fn collect_escaped_bindings(stmts: &[PirStmt], facts: &ModuleFacts) -> BTreeSet<String> {
    let mut escaped = BTreeSet::new();
    for stmt in stmts {
        match stmt {
            PirStmt::Return(Some(e)) | PirStmt::Yield(e) => collect_direct_vars(e, &mut escaped),
            PirStmt::Let { value, .. } | PirStmt::Assign { value, .. } | PirStmt::Expr(value) => {
                collect_call_escaped_vars(value, facts, &mut escaped);
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                escaped.extend(collect_escaped_bindings(then_body, facts));
                escaped.extend(collect_escaped_bindings(else_body, facts));
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::MemLimit { body, .. } => {
                escaped.extend(collect_escaped_bindings(body, facts));
            }
            _ => {}
        }
    }
    escaped
}

fn collect_direct_vars(expr: &PirExpr, out: &mut BTreeSet<String>) {
    if let PirExpr::Var(name, _) = expr {
        out.insert(name.clone());
    }
}

fn collect_call_escaped_vars(expr: &PirExpr, facts: &ModuleFacts, out: &mut BTreeSet<String>) {
    match expr {
        PirExpr::Call { callee, args, .. } => {
            for (idx, arg) in args.iter().enumerate() {
                if !facts.is_param_readonly(callee, idx)
                    && !matches!(
                        classify_builtin(callee),
                        EffectClass::Pure | EffectClass::ReadOnly
                    )
                {
                    collect_direct_vars(arg, out);
                }
                collect_call_escaped_vars(arg, facts, out);
            }
        }
        PirExpr::List { items, .. } => {
            for (_, item) in items {
                collect_direct_vars(item, out);
            }
        }
        PirExpr::Binary { left, right, .. } => {
            collect_call_escaped_vars(left, facts, out);
            collect_call_escaped_vars(right, facts, out);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_pir::lower_program;
    use prpl_syntax::parse;

    #[test]
    fn int_range_widening_terminates_soundly() {
        let mut cur = IntRange::constant(0);
        for step in 0..=RANGE_WIDENING_THRESHOLD + 2 {
            let next = IntRange::eval_binary(BinOp::Add, cur, IntRange::constant(1));
            cur = IntRange::widen(cur, next, step, RANGE_WIDENING_THRESHOLD);
        }
        assert_eq!(cur.min, Some(0));
        assert_eq!(cur.max, None);
    }

    #[test]
    fn computes_unified_value_facts_for_ranges_ownership_last_use_and_deps() {
        let src = concat!(
            "fn helper(v: int): int { return v + 1 }\n",
            "fn work(x: int): int {\n",
            "    let a = 10\n",
            "    let b = a + 5\n",
            "    let c = helper(b)\n",
            "    return c\n",
            "}\n",
        );
        let parsed = parse(src, "vf.prpl");
        let checked = prpl_check::check_program(&parsed.program, "vf.prpl");
        let pir = lower_program(&parsed.program, &checked);
        let mfacts = ModuleFacts::analyze(&pir);
        let work_fn = pir.functions.iter().find(|f| f.name == "work").unwrap();
        let vf = compute_value_facts(work_fn, &mfacts);

        let a = &vf.values["a"];
        assert_eq!(a.range, IntRange::constant(10));
        assert_eq!(a.ownership, OwnershipKind::OwnedUnique);
        assert_eq!(a.effect, EffectClass::Pure);
        assert_eq!(a.last_use, Some(1));

        let b = &vf.values["b"];
        assert_eq!(b.range, IntRange::constant(15));
        assert_eq!(b.ownership, OwnershipKind::OwnedUnique);
        assert_eq!(b.last_use, Some(2));
        assert!(b.proof_deps.contains("a"));

        let c = &vf.values["c"];
        assert_eq!(c.ownership, OwnershipKind::SharedEscaped);
        assert_eq!(c.last_use, Some(3));
        assert!(c.proof_deps.contains("b"));
        assert!(c.proof_deps.contains("fn:helper"));
    }
}
