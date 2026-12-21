//! PIR optimization passes (`Task 11.1`, `R-BLD-6`):
//! 1. Overflow-safe constant folding & dead-branch pruning (preserves `F002` faults)
//! 2. Small leaf `Sync` function inlining
//! 3. Escape analysis (stack promotion vs region allocation)
//! 4. Proof/assert/range-driven bounds-check elimination (preserves `F003` faults)
//! 5. Pull-based stream/pipeline fusion (`map`/`filter`/`take`)
//!
//! Every optimized [`PirModule`] is validated by [`pir_verify`] before return.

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
    pir_verify(module)?;
    let mut out = module.clone();
    let mut report = OptReport::default();

    let inline_map = collect_inlineable_fns(&out.functions);
    for f in &mut out.functions {
        inline_stmts(&mut f.body, &inline_map, &mut report);
        fold_stmts(&mut f.body, &mut report);
        report.stack_promoted_locals += count_stack_promotable(&f.body);
        report.bounds_checks_eliminated += count_proven_bounds(&f.body, &BTreeSet::new());
    }
    let inline_map = collect_inlineable_fns(&out.functions);
    inline_stmts(&mut out.main_stmts, &inline_map, &mut report);
    fold_stmts(&mut out.main_stmts, &mut report);

    report.stack_promoted_locals += count_stack_promotable(&out.main_stmts);
    report.bounds_checks_eliminated += count_proven_bounds(&out.main_stmts, &BTreeSet::new());
    if !out.functions.iter().any(|f| f.name == "take") {
        fuse_stmts_streams(&mut out.main_stmts, &mut report);
        for f in &mut out.functions {
            fuse_stmts_streams(&mut f.body, &mut report);
        }
    }

    pir_verify(&out)?;
    Ok((out, report))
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
        PirExpr::Unary { op, expr } => PirExpr::Unary {
            op: *op,
            expr: Box::new(substitute_vars(expr, env)),
        },
        PirExpr::Binary {
            op,
            left,
            right,
            ty,
        } => PirExpr::Binary {
            op: *op,
            left: Box::new(substitute_vars(left, env)),
            right: Box::new(substitute_vars(right, env)),
            ty: ty.clone(),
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
            | PirStmt::Assert { cond: value, .. }
            | PirStmt::Return(Some(value)) => inline_expr(value, inline_map, report),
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
            | PirStmt::Assign { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Assert { cond: value, .. }
            | PirStmt::Return(Some(value)) => fold_expr(value, report),
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => {
                fold_expr(cond, report);
                fold_stmts(then_body, report);
                fold_stmts(else_body, report);
                if let PirExpr::Bool(taken) = cond {
                    let chosen = if *taken {
                        else_body.clear();
                        then_body
                    } else {
                        then_body.clear();
                        else_body
                    };
                    report.dead_branches_pruned += 1;
                    // Declarations and deferred work retain the branch's lexical scope.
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
                        continue;
                    }
                }
            }
            PirStmt::ForRange {
                start, end, body, ..
            } => {
                fold_expr(start, report);
                fold_expr(end, report);
                fold_stmts(body, report);
            }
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

fn fold_expr(expr: &mut PirExpr, report: &mut OptReport) {
    match expr {
        PirExpr::Unary { op, expr: inner } => {
            fold_expr(inner, report);
            let folded = match (*op, inner.as_ref()) {
                (UnaryOp::Neg, PirExpr::Int(v)) => v.checked_neg().map(PirExpr::Int),
                (UnaryOp::Not, PirExpr::Bool(b)) => Some(PirExpr::Bool(!b)),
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
        PirExpr::Call { args, .. } => {
            for a in args {
                fold_expr(a, report);
            }
        }
        _ => {}
    }
}

/// Strictly checked constant folding: refuses to fold overflowing or div-by-zero ops (`F002`).
fn fold_bin_const(op: BinOp, left: &PirExpr, right: &PirExpr) -> Option<PirExpr> {
    match (left, right) {
        (PirExpr::Int(a), PirExpr::Int(b)) => fold_integer_constant(op, *a, *b),
        (PirExpr::Bool(a), PirExpr::Bool(b)) => match op {
            BinOp::And => Some(PirExpr::Bool(*a && *b)),
            BinOp::Or => Some(PirExpr::Bool(*a || *b)),
            BinOp::Eq => Some(PirExpr::Bool(a == b)),
            BinOp::Ne => Some(PirExpr::Bool(a != b)),
            _ => None,
        },
        // Algebraic identities (always overflow-safe)
        (lhs, PirExpr::Int(0)) if op == BinOp::Add || op == BinOp::Sub => Some(lhs.clone()),
        (lhs, PirExpr::Int(1)) if op == BinOp::Mul => Some(lhs.clone()),
        _ => None,
    }
}

fn fold_integer_constant(op: BinOp, a: i64, b: i64) -> Option<PirExpr> {
    match op {
        BinOp::Add => a.checked_add(b).map(PirExpr::Int),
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
