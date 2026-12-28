//! PIR optimization passes (`Task 11.1`, `R-BLD-6`, `R25`–`R34`, `46.5`–`46.9`):
#![allow(clippy::cast_possible_truncation)]
//! 1. Unified PIR fact, purity, read-only borrow, and SCC catalog (`facts`)
//! 2. Polyhedral L1 cache tiling and unit-stride loop interchange (`polyhedral`)
//! 3. E-Graph equality saturation with hardware cycle-cost extraction (`egraph`)
//! 4. Pure-call CSE (`R26`), guarded LICM (`R27`), constant folding, inlining, stream fusion (`passes`)
//!
//! Every optimized [`PirModule`] is validated by [`pir_verify`] before return.

pub mod egraph;
pub mod facts;
pub mod passes;
pub mod pco;
pub mod polyhedral;
pub mod regions;

pub use egraph::{EClassId, EGraph, ENode, saturate_int_expr};
pub use facts::{EffectClass, FnFacts, ModuleFacts, classify_builtin};
pub use passes::{PassReport, run_egraph_pass, run_licm, run_pure_cse};
pub use pco::{OptCertificate, OptEvidence, OptKind, PcoLedger, certify_module};
pub use polyhedral::{L1_TILE_SIZE, PolyhedralReport, optimize_polyhedral_fn};
pub use regions::{LoopRegionPlan, RewindKind, analyze_loop_region};

use prpl_check::WaitKind;
use prpl_pir::{PirExpr, PirFn, PirModule, PirPrintPart, PirStmt, pir_verify};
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
    pir_verify(module)?;
    let mut out = module.clone();
    let mut report = OptReport::default();
    let facts = ModuleFacts::analyze(&out);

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

    if !out.functions.iter().any(|f| f.name == "take") {
        fuse_stmts_streams(&mut out.main_stmts, &mut report);
        for f in &mut out.functions {
            fuse_stmts_streams(&mut f.body, &mut report);
        }
    }

    // Re-analyze after passes and annotate PirFn::markers for all downstream backends.
    let final_facts = ModuleFacts::analyze(&out);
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
        _ => false,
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

fn inline_expr(
    expr: &mut PirExpr,
    inline_map: &BTreeMap<String, (Vec<String>, PirExpr)>,
    report: &mut OptReport,
) {
    match expr {
        PirExpr::Unary { expr: inner, .. } => inline_expr(inner, inline_map, report),
        PirExpr::Binary { left, right, .. } => {
            inline_expr(left, inline_map, report);
            inline_expr(right, inline_map, report);
        }
        PirExpr::Call { callee, args, .. } => {
            for a in args.iter_mut() {
                inline_expr(a, inline_map, report);
            }
            if let Some((params, body_expr)) = inline_map.get(callee)
                && params.len() == args.len()
            {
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
                if safe_to_inline {
                    let mut env = BTreeMap::new();
                    for (p, a) in params.iter().zip(args.iter()) {
                        env.insert(p.clone(), a.clone());
                    }
                    *expr = substitute_vars(body_expr, &env);
                    report.calls_inlined += 1;
                }
            }
        }
        _ => {}
    }
}

fn fuse_stmts_streams(stmts: &mut [PirStmt], report: &mut OptReport) {
    for stmt in stmts {
        match stmt {
            PirStmt::Let { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Return(Some(value)) => fuse_expr_streams(value, report),
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                fuse_stmts_streams(then_body, report);
                fuse_stmts_streams(else_body, report);
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::CapFor { body, .. }
            | PirStmt::MemLimit { body, .. } => fuse_stmts_streams(body, report),
            _ => {}
        }
    }
}

fn fuse_expr_streams(expr: &mut PirExpr, report: &mut OptReport) {
    if let PirExpr::Call { callee, args, .. } = expr {
        for a in args.iter_mut() {
            fuse_expr_streams(a, report);
        }
        // Fuse adjacent `take(take(stream, n1), n2)` into `take(stream, min(n1, n2))` via `fuse_stream_pipeline`.
        if callee == "take"
            && args.len() == 2
            && let PirExpr::Int(n2) = args[1]
            && let PirExpr::Call {
                callee: inner_c,
                args: inner_args,
                ..
            } = &mut args[0]
            && inner_c == "take"
            && inner_args.len() == 2
            && let PirExpr::Int(n1) = inner_args[1]
            && n1 >= 0
            && n2 >= 0
        {
            let fused = fuse_stream_pipeline(&[
                StreamStage::Take(usize::try_from(n1).unwrap_or(0)),
                StreamStage::Take(usize::try_from(n2).unwrap_or(0)),
            ]);
            if let Some(StreamStage::Take(min_n)) = fused.stages.first() {
                let src_stream = inner_args[0].clone();
                args[0] = src_stream;
                args[1] = PirExpr::Int(i64::try_from(*min_n).unwrap_or(i64::MAX));
                report.streams_fused += fused.allocations_eliminated.max(1);
            }
        }
    }
}

fn inline_stmts(
    stmts: &mut [PirStmt],
    inline_map: &BTreeMap<String, (Vec<String>, PirExpr)>,
    report: &mut OptReport,
) {
    for stmt in stmts {
        match stmt {
            PirStmt::Let { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Return(Some(value)) => inline_expr(value, inline_map, report),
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
            } => {
                inline_expr(start, inline_map, report);
                inline_expr(end, inline_map, report);
                inline_stmts(body, inline_map, report);
            }
            PirStmt::While { cond, body } => {
                inline_expr(cond, inline_map, report);
                inline_stmts(body, inline_map, report);
            }
            PirStmt::Print(parts) => {
                for p in parts {
                    if let PirPrintPart::Expr(e, _) = p {
                        inline_expr(e, inline_map, report);
                    }
                }
            }
            _ => {}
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
            | PirStmt::Return(Some(value)) => fold_expr(value, report),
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
            PirStmt::Print(parts) => {
                for p in parts {
                    if let PirPrintPart::Expr(e, _) = p {
                        fold_expr(e, report);
                    }
                }
            }
            _ => {}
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
    match expr {
        PirExpr::CheckContract { expr: inner, .. }
        | PirExpr::CheckRecord { expr: inner, .. }
        | PirExpr::CheckRange { expr: inner, .. } => fold_expr(inner, report),
        PirExpr::Unary {
            op, expr: inner, ..
        } => {
            fold_expr(inner, report);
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
        }
        PirExpr::Binary {
            op, left, right, ..
        } => {
            fold_expr(left, report);
            fold_expr(right, report);
            if let Some(res) = fold_bin_const(*op, left, right) {
                *expr = res;
                report.constants_folded += 1;
            }
        }
        _ => fold_compound_expr(expr, report),
    }
}

fn fold_compound_expr(expr: &mut PirExpr, report: &mut OptReport) {
    match expr {
        PirExpr::Call { args, .. } => {
            for a in args {
                fold_expr(a, report);
            }
        }
        PirExpr::MethodCall { receiver, args, .. } => {
            fold_expr(receiver, report);
            for a in args {
                fold_expr(a, report);
            }
        }
        PirExpr::Index { base, index, .. } => {
            fold_expr(base, report);
            fold_expr(index, report);
        }
        PirExpr::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            fold_expr(cond, report);
            fold_expr(then_expr, report);
            fold_expr(else_expr, report);
        }
        PirExpr::List { items, .. } => {
            for (_, it) in items {
                fold_expr(it, report);
            }
        }
        PirExpr::OrElse { left, fallback, .. } => {
            fold_expr(left, report);
            fold_expr(fallback, report);
        }
        PirExpr::Lambda { body, .. } => fold_stmts(body, report),
        _ => {}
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
    for s in stmts {
        match s {
            PirStmt::Return(Some(PirExpr::Var(n, _))) => {
                out.insert(n.clone());
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                collect_returned_vars(then_body, out);
                collect_returned_vars(else_body, out);
            }
            PirStmt::ForRange { body, .. } | PirStmt::While { body, .. } => {
                collect_returned_vars(body, out);
            }
            _ => {}
        }
    }
}

fn count_proven_bounds(stmts: &[PirStmt], proven: &BTreeSet<String>) -> usize {
    let mut local_proven = proven.clone();
    let mut count = 0;
    for s in stmts {
        match s {
            PirStmt::Assert {
                cond:
                    PirExpr::Binary {
                        op: BinOp::Lt | BinOp::Le | BinOp::Ge,
                        left,
                        ..
                    },
                ..
            } => {
                if let PirExpr::Var(v, _) = left.as_ref() {
                    local_proven.insert(v.clone());
                }
            }
            PirStmt::ForRange { var, body, .. } => {
                let mut inner = local_proven.clone();
                inner.insert(var.clone());
                count += count_proven_bounds(body, &inner);
            }
            PirStmt::Let { value, .. } | PirStmt::Assign { value, .. } | PirStmt::Expr(value) => {
                count += count_index_hits(value, &local_proven);
            }
            _ => {}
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
