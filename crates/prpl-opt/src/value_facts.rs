//! Unified per-PIR-value facts and bounded integer range widening (`20.2`, `20.5`).
//!
//! Computes:
//! - Bounded integer interval lattice [`IntRange`] with widening across cyclic SCCs
//! - Per-value unified [`ValueFacts`] (`range`, `ownership`, `effect`, `last_use`, `proof_deps`)
//!   consumed by `prpl-opt` and all target backends.

use crate::facts::{EffectClass, FnFacts, ModuleFacts, classify_builtin};
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirFn, PirRecordField, PirStmt};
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

    let mut state = ValueFactState {
        module_facts,
        env_ranges: &mut env_ranges,
        last_uses: &last_uses,
        escaped: &escaped,
        values: &mut values,
    };
    state.collect_stmts(&f.body);

    FunctionValueFacts { values }
}

struct ValueFactState<'a> {
    module_facts: &'a ModuleFacts,
    env_ranges: &'a mut BTreeMap<String, IntRange>,
    last_uses: &'a BTreeMap<String, usize>,
    escaped: &'a BTreeSet<String>,
    values: &'a mut BTreeMap<String, ValueFacts>,
}

impl ValueFactState<'_> {
    fn record_let(&mut self, name: &str, value: &PirExpr) {
        let range = eval_expr_range(value, self.env_ranges, &self.module_facts.functions);
        let effect = eval_expr_effect(value, self.module_facts);
        let mut proof_deps = BTreeSet::new();
        collect_expr_deps(value, &mut proof_deps);
        let ownership = if self.escaped.contains(name) {
            OwnershipKind::SharedEscaped
        } else {
            OwnershipKind::OwnedUnique
        };
        self.env_ranges.insert(name.to_owned(), range);
        self.values.insert(
            name.to_owned(),
            ValueFacts {
                range,
                ownership,
                effect,
                last_use: self.last_uses.get(name).copied(),
                proof_deps,
            },
        );
    }

    fn record_for_range(&mut self, var: &str, start: &PirExpr, end: &PirExpr) {
        let lo = eval_expr_range(start, self.env_ranges, &self.module_facts.functions).min;
        let hi = eval_expr_range(end, self.env_ranges, &self.module_facts.functions).max;
        let iter_range = IntRange { min: lo, max: hi };
        self.env_ranges.insert(var.to_owned(), iter_range);
        self.values.insert(
            var.to_owned(),
            ValueFacts {
                range: iter_range,
                ownership: OwnershipKind::OwnedUnique,
                effect: EffectClass::Pure,
                last_use: self.last_uses.get(var).copied(),
                proof_deps: BTreeSet::new(),
            },
        );
    }

    fn record_assign(&mut self, name: &str, value: &PirExpr) {
        let next_range = eval_expr_range(value, self.env_ranges, &self.module_facts.functions);
        let joined = self
            .env_ranges
            .get(name)
            .copied()
            .map_or(next_range, |prev| prev.join(next_range));
        self.env_ranges.insert(name.to_owned(), joined);
        if let Some(vf) = self.values.get_mut(name) {
            vf.range = joined;
            vf.effect = join_effect(vf.effect, eval_expr_effect(value, self.module_facts));
            collect_expr_deps(value, &mut vf.proof_deps);
        }
    }

    fn collect_stmts(&mut self, stmts: &[PirStmt]) {
        for stmt in stmts {
            match stmt {
                PirStmt::Let { name, value, .. } => self.record_let(name, value),
                PirStmt::Assign { name, value, .. } => self.record_assign(name, value),
                PirStmt::If {
                    then_body,
                    else_body,
                    ..
                } => {
                    self.collect_stmts(then_body);
                    self.collect_stmts(else_body);
                }
                PirStmt::ForRange {
                    var,
                    start,
                    end,
                    body,
                    ..
                }
                | PirStmt::CapFor {
                    var,
                    start,
                    end,
                    body,
                    ..
                } => {
                    self.record_for_range(var, start, end);
                    self.collect_stmts(body);
                }
                PirStmt::ForEach { body, .. }
                | PirStmt::While { body, .. }
                | PirStmt::Forever { body }
                | PirStmt::ForRecordList { body, .. }
                | PirStmt::MemLimit { body, .. } => self.collect_stmts(body),
                PirStmt::LetPattern { .. }
                | PirStmt::LoadCsv { .. }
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
            | PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => {
                if let Some(r) = collect_return_range_stmts(body, env, resolved, scc_ranges) {
                    acc = Some(acc.map_or(r, |prev| prev.join(r)));
                }
            }
            PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Defer(_)
            | PirStmt::Yield(_)
            | PirStmt::Return(None)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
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
    struct DepCollector<'a>(&'a mut BTreeSet<String>);
    impl Visitor for DepCollector<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            match expr {
                PirExpr::Var(name, _)
                | PirExpr::ListLen(name)
                | PirExpr::Field { base: name, .. } => {
                    self.0.insert(name.clone());
                }
                PirExpr::Call { callee, .. } => {
                    self.0.insert(format!("fn:{callee}"));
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
                | PirExpr::ForExpr(_, _) => {}
            }
            walk_expr(self, expr)
        }
    }
    let _ = DepCollector(out).expr(expr);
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
                | PirExpr::ForExpr(_, _) => {}
            }
            prpl_pir::visit::walk_expr(self, expr)
        }
    }
    let _ = prpl_pir::visit::walk_stmt(&mut Collector(out), stmt);
}

struct EscapeCollector<'a> {
    facts: &'a ModuleFacts,
    escaped: BTreeSet<String>,
}

impl Visitor for EscapeCollector<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Return(Some(e))
            | PirStmt::Yield(e)
            | PirStmt::AssignTarget { value: e, .. } => {
                collect_direct_vars(e, &mut self.escaped);
            }
            PirStmt::Let { .. }
            | PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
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
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(None)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::Call { callee, args, .. } => {
                for (idx, arg) in args.iter().enumerate() {
                    if !self.facts.is_param_readonly(callee, idx)
                        && !matches!(
                            classify_builtin(callee),
                            EffectClass::Pure | EffectClass::ReadOnly
                        )
                    {
                        collect_direct_vars(arg, &mut self.escaped);
                    }
                }
            }
            PirExpr::List { items, .. } => {
                for (_, item) in items {
                    collect_direct_vars(item, &mut self.escaped);
                }
            }
            PirExpr::RecordLit { fields, .. } => {
                for field in fields {
                    let (PirRecordField::Spread(v) | PirRecordField::Field { value: v, .. }) =
                        field;
                    collect_direct_vars(v, &mut self.escaped);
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
            | PirExpr::Var(_, _)
            | PirExpr::CheckContract { .. }
            | PirExpr::CheckRecord { .. }
            | PirExpr::Ternary { .. }
            | PirExpr::Range { .. }
            | PirExpr::Field { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::ListLen(_)
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. }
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
            | PirExpr::ForExpr(_, _) => {}
        }
        walk_expr(self, expr)
    }
}

fn collect_escaped_bindings(stmts: &[PirStmt], facts: &ModuleFacts) -> BTreeSet<String> {
    let mut collector = EscapeCollector {
        facts,
        escaped: BTreeSet::new(),
    };
    let _ = collector.block(stmts);
    collector.escaped
}

fn collect_direct_vars(expr: &PirExpr, out: &mut BTreeSet<String>) {
    if let PirExpr::Var(name, _) = expr {
        out.insert(name.clone());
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
