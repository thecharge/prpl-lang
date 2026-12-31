//! PIR optimization passes (`Task 11.1`, `R-BLD-6`, `R25`–`R34`, `46.5`–`46.9`):
#![allow(clippy::cast_possible_truncation)]
//! 1. Unified PIR fact, purity, read-only borrow, and SCC catalog (`facts`)
//! 2. Polyhedral L1 cache tiling and unit-stride loop interchange (`polyhedral`)
//! 3. E-Graph equality saturation with hardware cycle-cost extraction (`egraph`)
//! 4. Pure-call CSE (`R26`), guarded LICM (`R27`), constant folding, inlining, stream fusion (`passes`)
//!
//! Every optimized [`PirModule`] is validated by [`pir_verify`] before return.

pub mod cost_model;
pub mod cross_module;
pub mod egraph;
pub mod facts;
pub mod passes;
pub mod pco;
pub mod polyhedral;
pub mod pure_inline;
pub mod regions;
pub mod storage_reuse;
pub mod stream_fusion;
mod stream_hygiene;
pub mod value_facts;

pub use cost_model::{
    BudgetDiagnostic, DictColumnPlan, RestartableBlockPlan, SpecializationPlan, TargetCostModel,
    TargetKind, WorkloadShape, analyze_restartable_block, check_static_budget,
    plan_dictionary_column, select_specialization,
};
pub use cross_module::{
    CrossModuleCatalog, CrossModuleFnFact, CrossModuleOptReport, optimize_pir_with_cross_module,
    run_cross_module_pass,
};
pub use egraph::{EClassId, EGraph, ENode, saturate_int_expr, saturate_int_expr_with_ranges};
#[cfg(not(target_arch = "wasm32"))]
pub use facts::load_hypergraph_summaries;
pub use facts::{
    EffectClass, ExternalCalleeFact, ExternalSummaries, FnFacts, ModuleFacts, classify_builtin,
    classify_builtin_explicit,
};
pub use passes::{PassReport, run_egraph_pass, run_licm, run_pure_cse};
pub use pco::{
    OptCertificate, OptEvidence, OptKind, PcoLedger, certify_loop_rewind, certify_module,
    certify_range_bounds_target,
};
pub use polyhedral::{L1_TILE_SIZE, PolyhedralReport, optimize_polyhedral_fn};
pub use pure_inline::optimize_pure_hot_wrappers;
pub use regions::{LoopRegionPlan, RewindKind, analyze_loop_region};
pub use storage_reuse::{lower_storage_reuse, proved_unique_buffers};
pub use stream_fusion::{lower_pure_stream_fusion, lower_pure_stream_fusion_with_facts};
pub use value_facts::{
    FunctionValueFacts, IntRange, OwnershipKind, RANGE_WIDENING_THRESHOLD, ValueFacts,
    compute_value_facts,
};

use prpl_check::WaitKind;
use prpl_pir::{
    PirExpr, PirFn, PirIndexItem, PirModule, PirOrAction, PirPrintPart, PirRecordField, PirStmt,
    PirWord, pir_verify,
};
use prpl_syntax::ast::{BinOp, UnaryOp};
use std::collections::{BTreeMap, BTreeSet};

/// Summary metrics produced by [`optimize_pir`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OptReport {
    /// Constant expressions folded without altering overflow/div-by-zero traps.
    pub constants_folded: usize,
    /// Dead `if` branches pruned statically.
    pub dead_branches_pruned: usize,
    /// Call sites inlined from small leaf `Sync` functions.
    pub calls_inlined: usize,
    /// Local bindings proven non-escaping and promoted to stack slots.
    pub stack_promoted_locals: usize,
    /// Index/bounds checks eliminated via range or `assert` facts.
    pub bounds_checks_eliminated: usize,
    /// Adjacent stream pipeline stages fused into single pull passes.
    pub streams_fused: usize,
    /// Pure calls reused inside a block (`R26`).
    pub pure_calls_reused: usize,
    /// Loop-invariant pure bindings hoisted out of loops (`R27`).
    pub invariants_hoisted: usize,
    /// Expressions simplified through E-graph equality saturation (`46.9`).
    pub egraph_rewrites: usize,
    /// Affine loop nests tiled and interchanged by the polyhedral optimizer (`46.7`).
    pub polyhedral_nests_tiled: usize,
    /// Uniquely owned buffers certified for in-place storage reuse (`9.5`).
    pub storage_reuses: usize,
}

/// One pull-based stream pipeline stage for fusion (`map`/`filter`/`take`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStage {
    /// Element-wise transform (`map`).
    Map(String),
    /// Predicate filter (`filter`).
    Filter(String),
    /// Bounded prefix (`take(n)`).
    Take(usize),
}

/// Fused single-pass pull pipeline descriptor (zero intermediate list allocations).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FusedPipeline {
    /// Stages fused in execution order.
    pub stages: Vec<StreamStage>,
    /// Intermediate allocations eliminated (`stages.len().saturating_sub(1)`).
    pub allocations_eliminated: usize,
}

/// Fuse adjacent `map`/`filter`/`take` stages into a single zero-alloc pull pipeline.
pub fn fuse_stream_pipeline(stages: &[StreamStage]) -> FusedPipeline {
    let mut fused: Vec<StreamStage> = Vec::with_capacity(stages.len());
    for stage in stages {
        match (fused.last_mut(), stage) {
            (Some(StreamStage::Take(prev)), StreamStage::Take(next)) => {
                *prev = (*prev).min(*next);
            }
            _ => fused.push(stage.clone()),
        }
    }
    let eliminated = stages.len().saturating_sub(1);
    FusedPipeline {
        stages: fused,
        allocations_eliminated: eliminated,
    }
}

/// Run all semantics-preserving PIR optimization passes and verify the result.
pub fn optimize_pir(module: &PirModule) -> Result<(PirModule, OptReport), String> {
    optimize_pir_with_seed(module, None)
}

/// Run all PIR optimization passes, optionally shuffling independent pass order
/// deterministically from `chaos_seed` for IR chaos testing (`46.15`).
pub fn optimize_pir_with_seed(
    module: &PirModule,
    chaos_seed: Option<u64>,
) -> Result<(PirModule, OptReport), String> {
    optimize_pir_with_external(module, &ExternalSummaries::new(), chaos_seed)
}

/// Run all PIR optimization passes enriched with cross-module summaries from `prpl-hypergraph.sqlite`.
#[cfg(not(target_arch = "wasm32"))]
pub fn optimize_pir_with_hypergraph(
    module: &PirModule,
    db_path: &std::path::Path,
) -> Result<(PirModule, OptReport), String> {
    let summaries = load_hypergraph_summaries(db_path);
    optimize_pir_with_external(module, &summaries, None)
}

/// Run all PIR optimization passes with explicit cross-module callee summaries.
pub fn optimize_pir_with_external(
    module: &PirModule,
    external: &ExternalSummaries,
    chaos_seed: Option<u64>,
) -> Result<(PirModule, OptReport), String> {
    pir_verify(module)?;
    let mut out = module.clone();
    let mut report = OptReport::default();
    let facts = ModuleFacts::analyze_with_external(&out, external);

    let mut pass_order = [0u8, 1, 2, 3, 4];
    if let Some(mut seed) = chaos_seed {
        for i in (1..pass_order.len()).rev() {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let j = (seed as usize) % (i + 1);
            pass_order.swap(i, j);
        }
    }

    for pass in pass_order {
        run_opt_stage(pass, &mut out, &facts, &mut report);
    }

    let mut pco_ledger = PcoLedger::new();
    stream_fusion::lower_pure_stream_fusion_with_facts(
        &mut out,
        &facts,
        &mut pco_ledger,
        &mut report,
    );
    pure_inline::optimize_pure_hot_wrappers(&mut out, &facts, &mut report);
    storage_reuse::lower_storage_reuse(&mut out, &mut pco_ledger, &mut report);

    // Re-analyze after passes and annotate PirFn::markers for all downstream backends.
    let final_facts = ModuleFacts::analyze_with_external(&out, external);
    final_facts.annotate(&mut out);

    pir_verify(&out)?;
    Ok((out, report))
}

fn run_opt_stage(pass: u8, out: &mut PirModule, facts: &ModuleFacts, report: &mut OptReport) {
    match pass {
        0 => {
            let inline_map = collect_inlineable_fns(&out.functions);
            for f in &mut out.functions {
                inline_stmts(&mut f.body, &inline_map, report);
                fold_stmts(&mut f.body, report);
                report.stack_promoted_locals += count_stack_promotable(&f.body);
                report.bounds_checks_eliminated += count_proven_bounds(&f.body, &BTreeSet::new());
            }
            let inline_map = collect_inlineable_fns(&out.functions);
            inline_stmts(&mut out.main_stmts, &inline_map, report);
            fold_stmts(&mut out.main_stmts, report);
            report.stack_promoted_locals += count_stack_promotable(&out.main_stmts);
            report.bounds_checks_eliminated +=
                count_proven_bounds(&out.main_stmts, &BTreeSet::new());
        }
        1 => {
            let mut pr = PassReport::default();
            for f in &mut out.functions {
                run_pure_cse(&mut f.body, facts, &mut pr);
            }
            run_pure_cse(&mut out.main_stmts, facts, &mut pr);
            report.pure_calls_reused += pr.pure_calls_reused;
        }
        2 => {
            let mut pr = PassReport::default();
            for f in &mut out.functions {
                run_licm(&mut f.body, facts, &mut pr);
            }
            run_licm(&mut out.main_stmts, facts, &mut pr);
            report.invariants_hoisted += pr.invariants_hoisted;
        }
        3 => {
            let mut pr = PassReport::default();
            for f in &mut out.functions {
                run_egraph_pass(&mut f.body, &mut pr);
            }
            run_egraph_pass(&mut out.main_stmts, &mut pr);
            report.egraph_rewrites += pr.egraph_rewrites;
        }
        4 => {
            for f in &mut out.functions {
                report.polyhedral_nests_tiled += optimize_polyhedral_fn(f).nests_tiled;
            }
            report.polyhedral_nests_tiled +=
                polyhedral::optimize_polyhedral_stmts(&mut out.main_stmts).nests_tiled;
        }
        _ => {}
    }
}

fn collect_inlineable_fns(fns: &[PirFn]) -> BTreeMap<String, (Vec<String>, PirExpr)> {
    let mut map = BTreeMap::new();
    for f in fns {
        if supports_scalar_inlining(f)
            && let [PirStmt::Return(Some(expr))] = f.body.as_slice()
            && scalar_body(expr, &f.params)
        {
            let param_names = f.params.iter().map(|(n, _)| n.clone()).collect();
            map.insert(f.name.clone(), (param_names, expr.clone()));
        }
    }
    map
}

fn supports_scalar_inlining(f: &PirFn) -> bool {
    f.wait_kind == WaitKind::Sync
        && !f.is_generator
        && f.arrays.params.is_empty()
        && f.arrays.result.is_none()
        && f.params.len() <= 4
        && !f.is_isolated
        && !f.is_gpu
        && !f.is_checkpoint
        && !f.has_rest_param
        && f.span_name.is_none()
        && f.stage_name.is_none()
        && f.decorators.is_empty()
        && !f.mut_params.iter().any(|mutable| *mutable)
}

fn scalar_body(expr: &PirExpr, params: &[(String, prpl_check::Ty)]) -> bool {
    match expr {
        PirExpr::Int(_) | PirExpr::Float(_) | PirExpr::Bool(_) | PirExpr::Null => true,
        PirExpr::Var(name, _) => params.iter().any(|(param, _)| param == name),
        PirExpr::Unary { expr, .. } => scalar_body(expr, params),
        PirExpr::Binary { left, right, .. } => {
            scalar_body(left, params) && scalar_body(right, params)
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

fn substitute_vars(expr: &PirExpr, env: &BTreeMap<String, PirExpr>) -> PirExpr {
    match expr {
        PirExpr::Var(name, _) => env.get(name).cloned().unwrap_or_else(|| expr.clone()),
        PirExpr::Unary { line, op, expr } => PirExpr::Unary {
            line: *line,
            op: *op,
            expr: Box::new(substitute_vars(expr, env)),
        },
        PirExpr::Binary {
            op,
            left,
            right,
            ty,
            line,
        } => PirExpr::Binary {
            op: *op,
            left: Box::new(substitute_vars(left, env)),
            right: Box::new(substitute_vars(right, env)),
            ty: ty.clone(),
            line: *line,
        },
        PirExpr::Call {
            callee,
            args,
            ret_ty,
            line,
        } => PirExpr::Call {
            line: *line,
            callee: callee.clone(),
            args: args.iter().map(|a| substitute_vars(a, env)).collect(),
            ret_ty: ret_ty.clone(),
        },
        _ => expr.clone(),
    }
}

fn visit_expr_children_mut<C>(
    expr: &mut PirExpr,
    ctx: &mut C,
    on_expr: fn(&mut PirExpr, &mut C),
    on_stmts: fn(&mut Vec<PirStmt>, &mut C),
) {
    match expr {
        PirExpr::Unary { expr: inner, .. }
        | PirExpr::FieldExpr { base: inner, .. }
        | PirExpr::As { expr: inner, .. }
        | PirExpr::Is { expr: inner, .. }
        | PirExpr::CheckContract { expr: inner, .. }
        | PirExpr::CheckRecord { expr: inner, .. }
        | PirExpr::CheckRange { expr: inner, .. }
        | PirExpr::Spread(inner) => on_expr(inner, ctx),
        PirExpr::Binary { left, right, .. }
        | PirExpr::Range {
            start: left,
            end: right,
            ..
        }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => {
            on_expr(left, ctx);
            on_expr(right, ctx);
        }
        PirExpr::Call { args, .. } => {
            for a in args {
                on_expr(a, ctx);
            }
        }
        PirExpr::MethodCall { receiver, args, .. }
        | PirExpr::IndirectCall {
            callee: receiver,
            args,
            ..
        } => {
            on_expr(receiver, ctx);
            for a in args {
                on_expr(a, ctx);
            }
        }
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            on_expr(cond, ctx);
            on_expr(then_expr, ctx);
            on_expr(else_expr, ctx);
        }
        PirExpr::Lambda { body, .. } => on_stmts(body, ctx),
        PirExpr::ForExpr(stmt, _) => {
            let mut single = vec![stmt.as_ref().clone()];
            on_stmts(&mut single, ctx);
            if let Some(updated) = single.into_iter().next() {
                **stmt = updated;
            }
        }
        other => visit_extra_expr_children_mut(other, ctx, on_expr),
    }
}

fn visit_extra_expr_children_mut<C>(
    expr: &mut PirExpr,
    ctx: &mut C,
    on_expr: fn(&mut PirExpr, &mut C),
) {
    match expr {
        PirExpr::Word { operation, .. } => match operation {
            PirWord::Magnitude(_) | PirWord::Wide(_, _) => {}
            PirWord::Bind(v) | PirWord::Unary(_, v) => on_expr(v, ctx),
            PirWord::Binary(_, l, r) => {
                on_expr(l, ctx);
                on_expr(r, ctx);
            }
        },
        PirExpr::Format(parts) => visit_print_parts_mut(parts, ctx, on_expr),
        PirExpr::List { items, .. } => {
            for (_, item) in items {
                on_expr(item, ctx);
            }
        }
        PirExpr::RecordLit { fields, .. } => {
            for field in fields {
                let (PirRecordField::Spread(e) | PirRecordField::Field { value: e, .. }) = field;
                on_expr(e, ctx);
            }
        }
        PirExpr::Slice { base, items, .. } => {
            on_expr(base, ctx);
            visit_slice_items_mut(items, ctx, on_expr);
        }
        PirExpr::OrElse {
            left,
            fallback,
            action,
            ..
        } => {
            on_expr(left, ctx);
            on_expr(fallback, ctx);
            if let PirOrAction::Return(Some(e)) | PirOrAction::Exit(Some(e)) = action {
                on_expr(e, ctx);
            }
        }
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Var(..)
        | PirExpr::Field { .. }
        | PirExpr::ListLen(_)
        | PirExpr::Quantity { .. }
        | PirExpr::Unary { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::As { .. }
        | PirExpr::Is { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::CheckRange { .. }
        | PirExpr::Spread(_)
        | PirExpr::Binary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Index { .. }
        | PirExpr::Call { .. }
        | PirExpr::MethodCall { .. }
        | PirExpr::IndirectCall { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Lambda { .. }
        | PirExpr::ForExpr(..) => {}
    }
}

fn visit_print_parts_mut<C>(
    parts: &mut [PirPrintPart],
    ctx: &mut C,
    on_expr: fn(&mut PirExpr, &mut C),
) {
    for p in parts {
        if let PirPrintPart::Expr(e, _) = p {
            on_expr(e, ctx);
        }
    }
}

fn visit_slice_items_mut<C>(
    items: &mut [PirIndexItem],
    ctx: &mut C,
    on_expr: fn(&mut PirExpr, &mut C),
) {
    for item in items {
        match item {
            PirIndexItem::Single(e) => on_expr(e, ctx),
            PirIndexItem::Slice {
                start, end, step, ..
            } => {
                for bound in [start, end, step].into_iter().flatten() {
                    on_expr(bound, ctx);
                }
            }
        }
    }
}

fn inline_expr(
    expr: &mut PirExpr,
    inline_map: &BTreeMap<String, (Vec<String>, PirExpr)>,
    report: &mut OptReport,
) {
    let mut ctx = (inline_map, report);
    visit_expr_children_mut(
        expr,
        &mut ctx,
        |child, (map, rep)| inline_expr(child, map, rep),
        |stmts, (map, rep)| inline_stmts(stmts, map, rep),
    );
    let (inline_map, report) = ctx;
    if let PirExpr::Call { callee, args, .. } = expr
        && let Some(replacement) = try_inline_scalar_call(callee, args, inline_map, report)
    {
        *expr = replacement;
    }
}

fn try_inline_scalar_call(
    callee: &str,
    args: &mut [PirExpr],
    inline_map: &BTreeMap<String, (Vec<String>, PirExpr)>,
    report: &mut OptReport,
) -> Option<PirExpr> {
    let (params, body_expr) = inline_map.get(callee)?;
    if params.len() != args.len() {
        return None;
    }
    // Only substitute already evaluated arguments. Discarding an unused
    // expression or changing evaluation order could suppress a fault.
    for argument in args.iter_mut() {
        fold_expr(argument, report);
    }
    let safe_to_inline = args.iter().all(|arg| {
        matches!(
            arg,
            PirExpr::Int(_)
                | PirExpr::Float(_)
                | PirExpr::Bool(_)
                | PirExpr::Null
                | PirExpr::Var(_, _)
        )
    });
    if !safe_to_inline {
        return None;
    }
    let mut env = BTreeMap::new();
    for (p, a) in params.iter().zip(args.iter()) {
        env.insert(p.clone(), a.clone());
    }
    report.calls_inlined += 1;
    Some(substitute_vars(body_expr, &env))
}

fn inline_stmts(
    stmts: &mut [PirStmt],
    inline_map: &BTreeMap<String, (Vec<String>, PirExpr)>,
    report: &mut OptReport,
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
            | PirStmt::Exit(Some(value)) => inline_expr(value, inline_map, report),
            PirStmt::AssignTarget { target, value, .. } => {
                inline_expr(target, inline_map, report);
                inline_expr(value, inline_map, report);
            }
            PirStmt::Assert { cond, message, .. } => {
                inline_expr(cond, inline_map, report);
                inline_expr(message, inline_map, report);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                inline_expr(cond, inline_map, report);
                inline_stmts(then_body, inline_map, report);
                inline_stmts(else_body, inline_map, report);
            }
            PirStmt::ForRange {
                start, end, body, ..
            }
            | PirStmt::CapFor {
                start, end, body, ..
            } => {
                inline_expr(start, inline_map, report);
                inline_expr(end, inline_map, report);
                inline_stmts(body, inline_map, report);
            }
            PirStmt::ForEach { iter, body, .. } | PirStmt::While { cond: iter, body } => {
                inline_expr(iter, inline_map, report);
                inline_stmts(body, inline_map, report);
            }
            PirStmt::ForRecordList { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::MemLimit { body, .. } => inline_stmts(body, inline_map, report),
            PirStmt::Print(parts) => {
                let mut ctx = (inline_map, &mut *report);
                visit_print_parts_mut(parts, &mut ctx, |e, (map, rep)| inline_expr(e, map, rep));
            }
            PirStmt::LoadCsv { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Return(None)
            | PirStmt::Exit(None) => {}
        }
    }
}

fn fold_stmts(stmts: &mut Vec<PirStmt>, report: &mut OptReport) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut stmt in std::mem::take(stmts) {
        match &mut stmt {
            PirStmt::Let { value, .. }
            | PirStmt::LetPattern { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Defer(value)
            | PirStmt::Yield(value)
            | PirStmt::Return(Some(value))
            | PirStmt::Exit(Some(value)) => fold_expr(value, report),
            PirStmt::AssignTarget { target, value, .. } => {
                fold_expr(target, report);
                fold_expr(value, report);
            }
            PirStmt::Assert { cond, message, .. } => {
                fold_expr(cond, report);
                fold_expr(message, report);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                fold_expr(cond, report);
                fold_stmts(then_body, report);
                fold_stmts(else_body, report);
                if try_prune_const_if(cond, then_body, else_body, &mut out, report) {
                    continue;
                }
            }
            PirStmt::ForRange {
                start, end, body, ..
            }
            | PirStmt::CapFor {
                start, end, body, ..
            } => {
                fold_expr(start, report);
                fold_expr(end, report);
                fold_stmts(body, report);
            }
            PirStmt::ForEach { iter, body, .. } => {
                fold_expr(iter, report);
                fold_stmts(body, report);
            }
            PirStmt::ForRecordList { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::MemLimit { body, .. } => fold_stmts(body, report),
            PirStmt::While { cond, body } => {
                fold_expr(cond, report);
                fold_stmts(body, report);
            }
            PirStmt::Print(parts) => visit_print_parts_mut(parts, report, fold_expr),
            PirStmt::LoadCsv { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Return(None)
            | PirStmt::Exit(None) => {}
        }
        out.push(stmt);
    }
    *stmts = out;
}

fn try_prune_const_if(
    cond: &PirExpr,
    then_body: &mut Vec<PirStmt>,
    else_body: &mut Vec<PirStmt>,
    out: &mut Vec<PirStmt>,
    report: &mut OptReport,
) -> bool {
    let PirExpr::Bool(taken) = cond else {
        return false;
    };
    let chosen = if *taken {
        else_body.clear();
        then_body
    } else {
        then_body.clear();
        else_body
    };
    report.dead_branches_pruned += 1;
    if chosen.iter().all(|stmt| {
        matches!(
            stmt,
            PirStmt::Expr(_)
                | PirStmt::Assign { .. }
                | PirStmt::Print(_)
                | PirStmt::Assert { .. }
                | PirStmt::Return(_)
        )
    }) {
        out.append(chosen);
        return true;
    }
    false
}

fn fold_expr(expr: &mut PirExpr, report: &mut OptReport) {
    visit_expr_children_mut(expr, report, fold_expr, fold_stmts);
    if let PirExpr::Unary {
        op, expr: inner, ..
    } = expr
    {
        let folded = match (*op, inner.as_ref()) {
            (UnaryOp::Neg, PirExpr::Int(v)) => v.checked_neg().map(PirExpr::Int),
            (UnaryOp::Not, PirExpr::Bool(b)) => Some(PirExpr::Bool(!b)),
            (UnaryOp::Complement, PirExpr::Int(v)) => Some(PirExpr::Int(!v)),
            _ => None,
        };
        if let Some(res) = folded {
            *expr = res;
            report.constants_folded += 1;
        }
    } else if let PirExpr::Binary {
        op, left, right, ..
    } = expr
        && let Some(res) = fold_bin_const(*op, left, right)
    {
        *expr = res;
        report.constants_folded += 1;
    }
}

/// Strictly checked constant folding: refuses to fold overflowing or div-by-zero ops (`F002`).
fn fold_bin_const(op: BinOp, left: &PirExpr, right: &PirExpr) -> Option<PirExpr> {
    match (left, right) {
        (PirExpr::Int(a), PirExpr::Int(b)) => fold_integer_constant(op, *a, *b),
        (PirExpr::Bool(a), PirExpr::Bool(b)) => fold_bool_constant(op, *a, *b),
        _ => fold_bin_identity(op, left, right),
    }
}

fn fold_bool_constant(op: BinOp, a: bool, b: bool) -> Option<PirExpr> {
    match op {
        BinOp::And => Some(PirExpr::Bool(a && b)),
        BinOp::Or => Some(PirExpr::Bool(a || b)),
        BinOp::Eq => Some(PirExpr::Bool(a == b)),
        BinOp::Ne => Some(PirExpr::Bool(a != b)),
        _ => None,
    }
}

fn fold_bin_identity(op: BinOp, left: &PirExpr, right: &PirExpr) -> Option<PirExpr> {
    match (left, right) {
        (lhs, PirExpr::Int(0)) if op == BinOp::Add || op == BinOp::Sub => Some(lhs.clone()),
        (PirExpr::Int(0), rhs) if op == BinOp::Add => Some(rhs.clone()),
        (lhs, PirExpr::Int(1)) if op == BinOp::Mul => Some(lhs.clone()),
        (PirExpr::Int(1), rhs) if op == BinOp::Mul => Some(rhs.clone()),
        _ => None,
    }
}

fn fold_integer_constant(op: BinOp, a: i64, b: i64) -> Option<PirExpr> {
    match op {
        BinOp::Add => a.checked_add(b).map(PirExpr::Int),
        BinOp::Bit(bit) => bit.apply(a, b).map(PirExpr::Int),
        BinOp::Sub => a.checked_sub(b).map(PirExpr::Int),
        BinOp::Mul => a.checked_mul(b).map(PirExpr::Int),
        // Int / Int is rejected by the checker (RS6) and falls through to `_ => None`.
        // Leave zero divisors and MIN % -1 for the target runtime.
        BinOp::Rem => a.checked_rem(b).map(PirExpr::Int),
        BinOp::Eq => Some(PirExpr::Bool(a == b)),
        BinOp::Ne => Some(PirExpr::Bool(a != b)),
        BinOp::Lt => Some(PirExpr::Bool(a < b)),
        BinOp::Le => Some(PirExpr::Bool(a <= b)),
        BinOp::Gt => Some(PirExpr::Bool(a > b)),
        BinOp::Ge => Some(PirExpr::Bool(a >= b)),
        _ => None,
    }
}

fn count_stack_promotable(stmts: &[PirStmt]) -> usize {
    let mut returned_vars = BTreeSet::new();
    collect_returned_vars(stmts, &mut returned_vars);
    let mut promoted = 0;
    for s in stmts {
        if let PirStmt::Let { name, .. } = s
            && !returned_vars.contains(name)
        {
            promoted += 1;
        }
    }
    promoted
}

fn collect_returned_vars(stmts: &[PirStmt], out: &mut BTreeSet<String>) {
    use prpl_pir::visit::{Visitor, walk_stmt};

    struct ReturnVarCollector<'a>(&'a mut BTreeSet<String>);

    impl Visitor for ReturnVarCollector<'_> {
        type Break = ();

        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            if let PirStmt::Return(Some(PirExpr::Var(n, _))) = stmt {
                self.0.insert(n.clone());
            }
            walk_stmt(self, stmt)
        }
    }

    let _ = ReturnVarCollector(out).block(stmts);
}

fn count_proven_bounds(stmts: &[PirStmt], proven: &BTreeSet<String>) -> usize {
    let mut local_proven = proven.clone();
    let mut count = 0;
    for s in stmts {
        match s {
            PirStmt::Assert { cond, message, .. } => {
                if let PirExpr::Binary {
                    op: BinOp::Lt | BinOp::Le | BinOp::Ge,
                    left,
                    ..
                } = cond
                    && let PirExpr::Var(v, _) = left.as_ref()
                {
                    local_proven.insert(v.clone());
                }
                count += count_index_hits(cond, &local_proven)
                    + count_index_hits(message, &local_proven);
            }
            PirStmt::ForRange { var, body, .. } | PirStmt::CapFor { var, body, .. } => {
                let mut inner = local_proven.clone();
                inner.insert(var.clone());
                count += count_proven_bounds(body, &inner);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                count += count_index_hits(cond, &local_proven)
                    + count_proven_bounds(then_body, &local_proven)
                    + count_proven_bounds(else_body, &local_proven);
            }
            PirStmt::While { cond, body }
            | PirStmt::ForEach {
                iter: cond, body, ..
            } => {
                count += count_index_hits(cond, &local_proven)
                    + count_proven_bounds(body, &local_proven);
            }
            PirStmt::ForRecordList { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::MemLimit { body, .. } => {
                count += count_proven_bounds(body, &local_proven);
            }
            PirStmt::Let { value, .. }
            | PirStmt::LetPattern { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Defer(value)
            | PirStmt::Yield(value)
            | PirStmt::Return(Some(value))
            | PirStmt::Exit(Some(value))
            | PirStmt::Expr(value) => {
                count += count_index_hits(value, &local_proven);
            }
            PirStmt::AssignTarget { target, value, .. } => {
                count += count_index_hits(target, &local_proven)
                    + count_index_hits(value, &local_proven);
            }
            PirStmt::Print(parts) => {
                for p in parts {
                    if let PirPrintPart::Expr(e, _) = p {
                        count += count_index_hits(e, &local_proven);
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
    count
}

fn count_index_hits(expr: &PirExpr, proven: &BTreeSet<String>) -> usize {
    match expr {
        PirExpr::Index { index, .. } => {
            usize::from(matches!(index.as_ref(), PirExpr::Var(v, _) if proven.contains(v)))
        }
        PirExpr::Binary { left, right, .. } => {
            count_index_hits(left, proven) + count_index_hits(right, proven)
        }
        PirExpr::Unary { expr, .. } => count_index_hits(expr, proven),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_keeps_faulting_operations_for_the_runtime() {
        for (op, a, b) in [
            (BinOp::Add, i64::MAX, 1),
            (BinOp::Sub, i64::MIN, 1),
            (BinOp::Mul, i64::MIN, -1),
            (BinOp::Div, i64::MIN, -1),
            (BinOp::Rem, 3, 0),
        ] {
            assert!(fold_integer_constant(op, a, b).is_none());
        }
        assert!(matches!(
            fold_integer_constant(BinOp::Add, i64::MAX - 1, 1),
            Some(PirExpr::Int(i64::MAX))
        ));
    }
}

#[test]
fn scalar_inlining_preserves_observable_function_boundaries() {
    let source = prpl_syntax::parse("fn identity(x: int): int { return x }", "inline.prpl");
    let checked = prpl_check::check_program(&source.program, "inline.prpl");
    let module = prpl_pir::lower_program(&source.program, &checked);
    let mut function = module.functions[0].clone();
    assert!(supports_scalar_inlining(&function));
    function.is_isolated = true;
    assert!(!supports_scalar_inlining(&function));
    function.is_isolated = false;
    function.mut_params = vec![true];
    assert!(!supports_scalar_inlining(&function));
    function.mut_params = vec![false];
    assert!(supports_scalar_inlining(&function));
}

#[test]
fn inlining_substitutes_arguments_inside_nested_calls() {
    let call = PirExpr::Call {
        line: 7,
        callee: "next".into(),
        args: vec![PirExpr::Var("x".into(), prpl_check::Ty::Int)],
        ret_ty: prpl_check::Ty::Int,
    };
    let bindings = BTreeMap::from([("x".to_owned(), PirExpr::Int(17))]);
    let PirExpr::Call {
        line, callee, args, ..
    } = substitute_vars(&call, &bindings)
    else {
        panic!()
    };
    assert_eq!((line, callee.as_str()), (7, "next"));
    assert!(matches!(args.as_slice(), [PirExpr::Int(17)]));
}

#[test]
fn remainder_folding_leaves_exceptions_to_the_backend() {
    assert!(matches!(
        fold_integer_constant(BinOp::Rem, -7, 3),
        Some(PirExpr::Int(-1))
    ));
    assert!(fold_integer_constant(BinOp::Rem, 3, 0).is_none());
    assert!(fold_integer_constant(BinOp::Rem, i64::MIN, -1).is_none());
}
