//! Cross-module call, alias, purity, and return-range optimization pass (`HG-1`, `Task 5.7`).
//!
//! Imports cross-module callee facts (purity, read-only/noalias parameter flags,
//! proven integer return ranges, and pure scalar inline bodies) and feeds them
//! into:
//! 1. Fail-closed cross-module pure scalar inlining (strictly rejects impure,
//!    read-only-only, or mutating-parameter callees).
//! 2. Range-seeded E-graph equality saturation (`saturate_int_expr_with_ranges`)
//!    so proven cross-module return bounds unlock guarded bitwise/overflow rewrites.

use crate::egraph::saturate_int_expr_with_ranges;
use crate::facts::{EffectClass, ExternalCalleeFact, ExternalSummaries, ModuleFacts};
use crate::value_facts::IntRange;
use crate::{OptReport, optimize_pir_with_external};
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt};
use prpl_types::{Ty, WaitKind};
use std::collections::BTreeMap;

/// Cross-module summary for a single external callee function (`HG-1`).
#[derive(Debug, Clone)]
pub struct CrossModuleFnFact {
    /// Callee function name.
    pub name: String,
    /// Proven effect class (`Pure`, `ReadOnly`, or `Impure`).
    pub effect: EffectClass,
    /// Per-parameter read-only non-escaping borrow flags.
    pub readonly_params: Vec<bool>,
    /// True when pointer/collection parameters are proven non-aliasing.
    pub noalias_params: bool,
    /// Proven inclusive integer return range, when available.
    pub return_range: Option<IntRange>,
    /// Optional pure scalar inline body `(param_names, return_expr)`.
    /// Honored only when `effect == EffectClass::Pure` and all params are read-only.
    pub inline_body: Option<(Vec<String>, PirExpr)>,
}

/// Catalog of cross-module callee facts fed into `prpl-opt` passes.
#[derive(Debug, Clone, Default)]
pub struct CrossModuleCatalog {
    /// Callee facts keyed by symbol name.
    pub callees: BTreeMap<String, CrossModuleFnFact>,
}

impl CrossModuleCatalog {
    /// Create an empty cross-module fact catalog.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or replace a callee fact.
    pub fn insert(&mut self, fact: CrossModuleFnFact) {
        self.callees.insert(fact.name.clone(), fact);
    }

    /// Build a catalog from basic [`ExternalSummaries`] (without inline bodies).
    #[must_use]
    pub fn from_external_summaries(external: &ExternalSummaries) -> Self {
        let mut catalog = Self::new();
        for (name, ext) in external {
            catalog.insert(CrossModuleFnFact {
                name: name.clone(),
                effect: ext.effect,
                readonly_params: ext.readonly_params.clone(),
                noalias_params: ext.readonly_params.iter().all(|&ro| ro),
                return_range: None,
                inline_body: None,
            });
        }
        catalog
    }

    /// Project this catalog to [`ExternalSummaries`] for `ModuleFacts::analyze_with_external`.
    #[must_use]
    pub fn to_external_summaries(&self) -> ExternalSummaries {
        self.callees
            .iter()
            .map(|(name, fact)| {
                (
                    name.clone(),
                    ExternalCalleeFact {
                        effect: fact.effect,
                        readonly_params: fact.readonly_params.clone(),
                    },
                )
            })
            .collect()
    }

    /// Analyze an external [`PirModule`] and register its exported function facts.
    ///
    /// Impure, mutating, async, generator, isolated, or non-scalar functions are
    /// recorded with their true effect class and fail closed on inlining.
    pub fn register_pir_module(&mut self, module: &PirModule) {
        let facts = ModuleFacts::analyze(module);
        for func in &module.functions {
            let ff = facts.functions.get(&func.name);
            let effect = ff.and_then(|f| f.effect).unwrap_or(EffectClass::Impure);
            let readonly_params = ff.map_or_else(
                || vec![false; func.params.len()],
                |f| f.readonly_params.clone(),
            );
            let noalias_params = func.markers.is_noalias
                || (!readonly_params.is_empty() && readonly_params.iter().all(|&ro| ro));
            let return_range = ff.and_then(|f| f.return_range);
            let inline_body = if effect == EffectClass::Pure {
                extract_pure_scalar_inline_body(func, &readonly_params)
            } else {
                None
            };
            self.insert(CrossModuleFnFact {
                name: func.name.clone(),
                effect,
                readonly_params,
                noalias_params,
                return_range,
                inline_body,
            });
        }
    }

    /// Fail-closed lookup of an inlineable pure scalar body for `callee`.
    ///
    /// Returns `None` if the callee is unknown, non-`Pure`, or has any non-readonly/mutating
    /// parameter — even if `inline_body` was populated.
    #[must_use]
    pub fn inline_candidate(&self, callee: &str) -> Option<&(Vec<String>, PirExpr)> {
        let fact = self.callees.get(callee)?;
        if fact.effect != EffectClass::Pure {
            return None;
        }
        let (params, _) = fact.inline_body.as_ref()?;
        if fact.readonly_params.len() != params.len() || !fact.readonly_params.iter().all(|&ro| ro)
        {
            return None;
        }
        fact.inline_body.as_ref()
    }

    /// Proven inclusive integer return range `(min, max)` for a pure cross-module callee.
    #[must_use]
    pub fn callee_return_range(&self, callee: &str) -> Option<(i64, i64)> {
        let fact = self.callees.get(callee)?;
        if fact.effect != EffectClass::Pure {
            return None;
        }
        fact.return_range.and_then(|r| Some((r.min?, r.max?)))
    }
}

/// Telemetry emitted by [`run_cross_module_pass`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrossModuleOptReport {
    /// Cross-module pure call sites inlined.
    pub cross_module_inlined: usize,
    /// Cross-module call sites rejected fail-closed due to impurity or mutation.
    pub cross_module_rejected_impure: usize,
    /// Expressions rewritten by cross-module range-seeded E-graph saturation.
    pub cross_module_egraph_rewrites: usize,
}

/// Run cross-module pure inlining and range-seeded E-graph saturation, then execute
/// the full [`optimize_pir_with_external`] pipeline with the catalog's summaries.
pub fn optimize_pir_with_cross_module(
    module: &PirModule,
    catalog: &CrossModuleCatalog,
) -> Result<(PirModule, OptReport, CrossModuleOptReport), String> {
    let mut staged = module.clone();
    let mut pre_report = OptReport::default();
    let cm_report = run_cross_module_pass(&mut staged, catalog, &mut pre_report);
    let external = catalog.to_external_summaries();
    let (opt_mod, mut opt_report) = optimize_pir_with_external(&staged, &external, None)?;
    opt_report.calls_inlined += pre_report.calls_inlined;
    opt_report.egraph_rewrites += pre_report.egraph_rewrites;
    Ok((opt_mod, opt_report, cm_report))
}

/// Apply cross-module pure inlining and range-seeded E-graph saturation to `module`.
pub fn run_cross_module_pass(
    module: &mut PirModule,
    catalog: &CrossModuleCatalog,
    report: &mut OptReport,
) -> CrossModuleOptReport {
    let mut cm_report = CrossModuleOptReport::default();
    for func in &mut module.functions {
        inline_cross_stmts(&mut func.body, catalog, report, &mut cm_report);
        egraph_cross_stmts(
            &mut func.body,
            catalog,
            &mut BTreeMap::new(),
            report,
            &mut cm_report,
        );
    }
    inline_cross_stmts(&mut module.main_stmts, catalog, report, &mut cm_report);
    egraph_cross_stmts(
        &mut module.main_stmts,
        catalog,
        &mut BTreeMap::new(),
        report,
        &mut cm_report,
    );
    cm_report
}

fn is_inline_eligible_fn(func: &PirFn, readonly_params: &[bool]) -> bool {
    let flags_ok = func.wait_kind == WaitKind::Sync
        && !func.is_generator
        && !func.is_isolated
        && !func.is_gpu
        && !func.is_checkpoint
        && !func.has_rest_param;
    let layout_ok = func.arrays.params.is_empty()
        && func.arrays.result.is_none()
        && func.params.len() <= 4
        && func.span_name.is_none()
        && func.stage_name.is_none();
    let params_ok = !func.mut_params.iter().any(|&m| m)
        && readonly_params.len() == func.params.len()
        && readonly_params.iter().all(|&ro| ro);
    flags_ok && layout_ok && params_ok
}

fn extract_pure_scalar_inline_body(
    func: &PirFn,
    readonly_params: &[bool],
) -> Option<(Vec<String>, PirExpr)> {
    if !is_inline_eligible_fn(func, readonly_params) {
        return None;
    }
    let [PirStmt::Return(Some(expr))] = func.body.as_slice() else {
        return None;
    };
    if !is_pure_scalar_expr(expr, &func.params) {
        return None;
    }
    let param_names = func.params.iter().map(|(n, _)| n.clone()).collect();
    Some((param_names, expr.clone()))
}

fn is_pure_scalar_expr(expr: &PirExpr, params: &[(String, Ty)]) -> bool {
    match expr {
        PirExpr::Int(_) | PirExpr::Float(_) | PirExpr::Bool(_) | PirExpr::Null => true,
        PirExpr::Var(name, _) => params.iter().any(|(p, _)| p == name),
        PirExpr::Unary { expr: inner, .. } => is_pure_scalar_expr(inner, params),
        PirExpr::Binary { left, right, .. } => {
            is_pure_scalar_expr(left, params) && is_pure_scalar_expr(right, params)
        }
        PirExpr::Word { .. }
        | PirExpr::Decimal(_)
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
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
        | PirExpr::ForExpr(..) => false,
    }
}

fn inline_cross_stmts(
    stmts: &mut [PirStmt],
    catalog: &CrossModuleCatalog,
    report: &mut OptReport,
    cm_report: &mut CrossModuleOptReport,
) {
    for stmt in stmts {
        match stmt {
            PirStmt::Let { value, .. }
            | PirStmt::LetPattern { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Defer(value)
            | PirStmt::Yield(value)
            | PirStmt::Return(Some(value))
            | PirStmt::Exit(Some(value)) => {
                inline_cross_expr(value, catalog, report, cm_report);
            }
            PirStmt::AssignTarget { target, value, .. } => {
                inline_cross_expr(target, catalog, report, cm_report);
                inline_cross_expr(value, catalog, report, cm_report);
            }
            PirStmt::Assert { cond, message, .. } => {
                inline_cross_expr(cond, catalog, report, cm_report);
                inline_cross_expr(message, catalog, report, cm_report);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                inline_cross_expr(cond, catalog, report, cm_report);
                inline_cross_stmts(then_body, catalog, report, cm_report);
                inline_cross_stmts(else_body, catalog, report, cm_report);
            }
            PirStmt::ForRange {
                start, end, body, ..
            }
            | PirStmt::CapFor {
                start, end, body, ..
            } => {
                inline_cross_expr(start, catalog, report, cm_report);
                inline_cross_expr(end, catalog, report, cm_report);
                inline_cross_stmts(body, catalog, report, cm_report);
            }
            PirStmt::ForEach { iter, body, .. } | PirStmt::While { cond: iter, body } => {
                inline_cross_expr(iter, catalog, report, cm_report);
                inline_cross_stmts(body, catalog, report, cm_report);
            }
            PirStmt::ForRecordList { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::MemLimit { body, .. } => {
                inline_cross_stmts(body, catalog, report, cm_report);
            }
            PirStmt::Print(parts) => {
                for part in parts {
                    if let PirPrintPart::Expr(expr, _) = part {
                        inline_cross_expr(expr, catalog, report, cm_report);
                    }
                }
            }
            PirStmt::LoadCsv { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Return(None)
            | PirStmt::Exit(None) => {}
        }
    }
}

fn inline_cross_expr(
    expr: &mut PirExpr,
    catalog: &CrossModuleCatalog,
    report: &mut OptReport,
    cm_report: &mut CrossModuleOptReport,
) {
    match expr {
        PirExpr::Unary { expr: inner, .. } => {
            inline_cross_expr(inner, catalog, report, cm_report);
        }
        PirExpr::Binary { left, right, .. } => {
            inline_cross_expr(left, catalog, report, cm_report);
            inline_cross_expr(right, catalog, report, cm_report);
        }
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            inline_cross_expr(cond, catalog, report, cm_report);
            inline_cross_expr(then_expr, catalog, report, cm_report);
            inline_cross_expr(else_expr, catalog, report, cm_report);
        }
        PirExpr::Call { callee, args, .. } => {
            for arg in args.iter_mut() {
                inline_cross_expr(arg, catalog, report, cm_report);
            }
            if let Some(replacement) =
                try_inline_cross_call(callee, args, catalog, report, cm_report)
            {
                *expr = replacement;
            }
        }
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Word { .. }
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::Var(..)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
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
}

fn try_inline_cross_call(
    callee: &str,
    args: &[PirExpr],
    catalog: &CrossModuleCatalog,
    report: &mut OptReport,
    cm_report: &mut CrossModuleOptReport,
) -> Option<PirExpr> {
    if !catalog.callees.contains_key(callee) {
        return None;
    }
    let Some((params, body)) = catalog.inline_candidate(callee) else {
        cm_report.cross_module_rejected_impure += 1;
        return None;
    };
    if params.len() != args.len() {
        return None;
    }
    let all_evaluated = args.iter().all(|arg| {
        matches!(
            arg,
            PirExpr::Int(_)
                | PirExpr::Float(_)
                | PirExpr::Bool(_)
                | PirExpr::Null
                | PirExpr::Var(_, _)
        )
    });
    if !all_evaluated {
        return None;
    }
    let mut env = BTreeMap::new();
    for (p, a) in params.iter().zip(args.iter()) {
        env.insert(p.clone(), a.clone());
    }
    report.calls_inlined += 1;
    cm_report.cross_module_inlined += 1;
    Some(subst_expr(body, &env))
}

fn subst_expr(expr: &PirExpr, env: &BTreeMap<String, PirExpr>) -> PirExpr {
    match expr {
        PirExpr::Var(name, _) => env.get(name).cloned().unwrap_or_else(|| expr.clone()),
        PirExpr::Unary { line, op, expr } => PirExpr::Unary {
            line: *line,
            op: *op,
            expr: Box::new(subst_expr(expr, env)),
        },
        PirExpr::Binary {
            op,
            left,
            right,
            ty,
            line,
        } => PirExpr::Binary {
            op: *op,
            left: Box::new(subst_expr(left, env)),
            right: Box::new(subst_expr(right, env)),
            ty: ty.clone(),
            line: *line,
        },
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Word { .. }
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
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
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
        | PirExpr::ForExpr(..) => expr.clone(),
    }
}

fn egraph_cross_stmts(
    stmts: &mut [PirStmt],
    catalog: &CrossModuleCatalog,
    var_ranges: &mut BTreeMap<String, (i64, i64)>,
    report: &mut OptReport,
    cm_report: &mut CrossModuleOptReport,
) {
    for stmt in stmts {
        match stmt {
            PirStmt::Let {
                name, value, ty, ..
            } => {
                rewrite_with_ranges(value, var_ranges, report, cm_report);
                if *ty == Ty::Int
                    && let PirExpr::Call { callee, .. } = value
                    && let Some(range) = catalog.callee_return_range(callee)
                {
                    var_ranges.insert(name.clone(), range);
                } else {
                    var_ranges.remove(name);
                }
            }
            PirStmt::Assign { name, value, .. } => {
                rewrite_with_ranges(value, var_ranges, report, cm_report);
                var_ranges.remove(name);
            }
            PirStmt::AssignTarget { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Return(Some(value)) => {
                rewrite_with_ranges(value, var_ranges, report, cm_report);
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                let mut then_ranges = var_ranges.clone();
                let mut else_ranges = var_ranges.clone();
                egraph_cross_stmts(then_body, catalog, &mut then_ranges, report, cm_report);
                egraph_cross_stmts(else_body, catalog, &mut else_ranges, report, cm_report);
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => {
                let mut loop_ranges = BTreeMap::new();
                egraph_cross_stmts(body, catalog, &mut loop_ranges, report, cm_report);
            }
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

fn rewrite_with_ranges(
    expr: &mut PirExpr,
    var_ranges: &BTreeMap<String, (i64, i64)>,
    report: &mut OptReport,
    cm_report: &mut CrossModuleOptReport,
) {
    if var_ranges.is_empty() {
        return;
    }
    if let Some(simpler) = saturate_int_expr_with_ranges(expr, var_ranges)
        && format!("{simpler:?}") != format!("{expr:?}")
    {
        *expr = simpler;
        report.egraph_rewrites += 1;
        cm_report.cross_module_egraph_rewrites += 1;
    }
}
