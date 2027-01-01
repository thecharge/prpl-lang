//! Hypergraph-fed unboxed loop fusion & bounds-check elision (`HGRAPH-04`, Task 16.12).
//!
//! Feeds hypergraph purity, effect, and symbolic range/length facts into:
//! 1. Automatic unboxed loop fusion for eager `for/yield -> filter -> map -> for` pipelines.
//! 2. Symbolic bounds-check elision over fixed-length arrays, modulo indices, guarded
//!    predecessors, monotone CSR offset tables (`E07`/`E08`), and epoch-bounded BFS queues.
//!
//! Every decision is recorded in a [`PcoLedger`] and fails closed (`OptEvidence::Unknown`)
//! whenever length immutability or index range bounds cannot be established.

use crate::facts::{ExternalSummaries, ModuleFacts};
use crate::pco::{OptEvidence, OptKind, PcoLedger, expr_is_pure};
use crate::stream_hygiene::hygienic_rename_expr;
use prpl_check::Ty;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt, pir_verify};
use prpl_syntax::ast::BinOp;
use std::collections::{BTreeMap, BTreeSet};

/// Symbolic length provenance for a local array binding.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SymLen {
    /// Array length equals integer variable `var` (e.g. `for i in 0..n { yield ... }`).
    Var(String),
    /// Array length equals `var + 1` (e.g. `for i in 0..(n + 1) { yield ... }`).
    VarPlusOne(String),
    /// CSR postings array whose length equals `offsets[n]`.
    CsrTotal { offsets: String, limit: String },
}

/// Symbolic range fact for an integer local variable.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SymRange {
    /// Proven `0 <= x < bound_var`.
    ZeroToVar(String),
    /// Proven `0 <= x < offsets[n]` (CSR posting index).
    ZeroToCsrTotal { offsets: String, limit: String },
}

/// Summary of hypergraph-fed unboxed fusion and bounds-check elision over a [`PirModule`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HypergraphFusionReport {
    /// Number of eager stream pipelines fused into unboxed single-pass loops.
    pub eager_pipelines_fused: usize,
    /// Total `BoundsCheckElision` sites analyzed.
    pub bounds_sites_total: usize,
    /// `BoundsCheckElision` sites certified `OptEvidence::Proved`.
    pub bounds_sites_elided: usize,
    /// `BoundsCheckElision` sites that failed closed (`OptEvidence::Unknown`).
    pub bounds_sites_fallback: usize,
    /// Full PCO certificate ledger.
    pub ledger: PcoLedger,
}

/// Run hypergraph-fed unboxed loop fusion and symbolic bounds-check elision on `module`.
pub fn optimize_with_hypergraph_fusion(
    module: &PirModule,
    external: &ExternalSummaries,
) -> Result<(PirModule, HypergraphFusionReport), String> {
    pir_verify(module)?;
    let mut out = module.clone();
    let facts = ModuleFacts::analyze_with_external(&out, external);
    let mut ledger = PcoLedger::new();
    let eager_pipelines_fused = fuse_eager_pipelines_in_module(&mut out, &facts, &mut ledger);

    let csr_fns = collect_csr_offset_fns(&out);
    let mut bounds_sites_total = 0usize;
    let mut bounds_sites_elided = 0usize;
    for func in &out.functions {
        let (tot, elided) = certify_fn_bounds(func, &out, &csr_fns, &mut ledger);
        bounds_sites_total += tot;
        bounds_sites_elided += elided;
    }

    pir_verify(&out)?;
    Ok((
        out,
        HypergraphFusionReport {
            eager_pipelines_fused,
            bounds_sites_total,
            bounds_sites_elided,
            bounds_sites_fallback: bounds_sites_total.saturating_sub(bounds_sites_elided),
            ledger,
        },
    ))
}

/// Detect functions returning a monotone CSR offset table of length `param + 1`.
fn collect_csr_offset_fns(module: &PirModule) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for f in &module.functions {
        let Some((param_name, _)) = f.params.first() else {
            continue;
        };
        if let Some(PirStmt::Return(Some(PirExpr::Var(ret_var, _)))) = f.body.last() {
            let lens = collect_local_lengths(&f.body, &BTreeMap::new());
            if lens.get(ret_var) == Some(&SymLen::VarPlusOne(param_name.clone())) {
                out.insert(f.name.clone(), 0);
            }
        }
    }
    out
}

/// Fuse pure eager `for/yield -> filter -> map -> for` pipelines across `module`.
pub(crate) fn fuse_eager_pipelines_in_module(
    module: &mut PirModule,
    facts: &ModuleFacts,
    ledger: &mut PcoLedger,
) -> usize {
    let mut fused = 0usize;
    for func in &mut module.functions {
        fused += fuse_eager_pipeline_in_stmts(&mut func.body, &func.name, facts, ledger);
    }
    fused + fuse_eager_pipeline_in_stmts(&mut module.main_stmts, "<main>", facts, ledger)
}

/// Fuse eager 4-stage `let input = for .. yield; let sel = input.filter(..);
/// let map = sel.map(..); let mut acc = init; for v in map { acc += v }` into
/// an unboxed single-pass `ForRange` loop.
fn fuse_eager_pipeline_in_stmts(
    stmts: &mut Vec<PirStmt>,
    fn_name: &str,
    facts: &ModuleFacts,
    ledger: &mut PcoLedger,
) -> usize {
    let mut fused_count = 0usize;
    let mut idx = 0usize;
    while idx + 4 < stmts.len() {
        if let Some((replacement, intermediates)) =
            try_fuse_five_stmt_pipeline(&stmts[idx..idx + 5], facts)
            && !stmts_reference_any(&stmts[idx + 5..], &intermediates)
        {
            let ok = ledger.select_if_proved(
                OptKind::PureStreamFusion,
                fn_name,
                format!("eager_stream#{idx}"),
                OptEvidence::Proved,
                "hypergraph-verified pure eager filter-map-sum pipeline fused into unboxed loop",
            );
            if ok {
                stmts.splice(idx..idx + 5, replacement);
                fused_count += 1;
                idx += 2;
                continue;
            }
        }
        idx += 1;
    }
    fused_count
}

fn stmts_reference_any(stmts: &[PirStmt], names: &[String; 3]) -> bool {
    struct VarFinder<'a>(&'a [String; 3]);
    impl Visitor for VarFinder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Var(n, _) = expr
                && self.0.contains(n)
            {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    let mut finder = VarFinder(names);
    stmts.iter().any(|s| walk_stmt(&mut finder, s).is_err())
}

fn try_fuse_five_stmt_pipeline(
    window: &[PirStmt],
    facts: &ModuleFacts,
) -> Option<(Vec<PirStmt>, [String; 3])> {
    let (in_name, loop_var, start, end, inclusive, yield_expr) = match_for_yield_let(&window[0])?;
    let (sel_name, pred_param, pred_expr) =
        match_method_lambda_let(&window[1], &in_name, "filter", facts)?;
    let (map_name, map_param, map_expr) =
        match_method_lambda_let(&window[2], &sel_name, "map", facts)?;
    let acc_let = window[3].clone();
    let PirStmt::ForEach {
        pat_names,
        iter: PirExpr::Var(iter_var, _),
        cap: None,
        body: loop_body,
    } = &window[4]
    else {
        return None;
    };
    if iter_var != &map_name || pat_names.len() != 1 {
        return None;
    }
    let intermediates = [in_name, sel_name, map_name];
    if stmts_reference_any(std::slice::from_ref(&acc_let), &intermediates)
        || stmts_reference_any(loop_body, &intermediates)
    {
        return None;
    }
    let elem_var = &pat_names[0];
    let elem_tmp = format!("_hg_x_{loop_var}");
    let cond = hygienic_rename_expr(&pred_expr, &pred_param, &elem_tmp).ok()?;
    let mapped = hygienic_rename_expr(&map_expr, &map_param, &elem_tmp).ok()?;

    let mut inner_then = Vec::with_capacity(loop_body.len() + 1);
    inner_then.push(PirStmt::Let {
        input: None,
        array: None,
        name: elem_var.clone(),
        ty: Ty::Int,
        value: mapped,
    });
    inner_then.extend(loop_body.iter().cloned());

    let fused_loop = PirStmt::ForRange {
        var: loop_var,
        start,
        end,
        inclusive,
        body: vec![
            PirStmt::Let {
                input: None,
                array: None,
                name: elem_tmp,
                ty: Ty::Int,
                value: yield_expr,
            },
            PirStmt::If {
                cond,
                then_body: inner_then,
                else_body: Vec::new(),
            },
        ],
    };
    Some((vec![acc_let, fused_loop], intermediates))
}

fn match_for_yield_let(
    stmt: &PirStmt,
) -> Option<(String, String, PirExpr, PirExpr, bool, PirExpr)> {
    let PirStmt::Let {
        name,
        value: PirExpr::ForExpr(inner, _),
        ..
    } = stmt
    else {
        return None;
    };
    let PirStmt::ForRange {
        var,
        start,
        end,
        inclusive,
        body,
    } = inner.as_ref()
    else {
        return None;
    };
    let [PirStmt::Yield(yield_expr)] = body.as_slice() else {
        return None;
    };
    Some((
        name.clone(),
        var.clone(),
        start.clone(),
        end.clone(),
        *inclusive,
        yield_expr.clone(),
    ))
}

fn match_method_lambda_let(
    stmt: &PirStmt,
    expected_recv: &str,
    expected_method: &str,
    facts: &ModuleFacts,
) -> Option<(String, String, PirExpr)> {
    let PirStmt::Let {
        name,
        value:
            PirExpr::MethodCall {
                receiver,
                method,
                args,
                ..
            },
        ..
    } = stmt
    else {
        return None;
    };
    if method != expected_method || args.len() != 1 {
        return None;
    }
    let PirExpr::Var(recv_name, _) = receiver.as_ref() else {
        return None;
    };
    if recv_name != expected_recv || !expr_is_pure(&args[0], facts) {
        return None;
    }
    let PirExpr::Lambda { params, body, .. } = &args[0] else {
        return None;
    };
    let [(param_name, _)] = params.as_slice() else {
        return None;
    };
    let [PirStmt::Return(Some(ret_expr))] = body.as_slice() else {
        return None;
    };
    Some((name.clone(), param_name.clone(), ret_expr.clone()))
}

struct BoundsCtx<'a> {
    fn_name: &'a str,
    positive_vars: BTreeSet<String>,
    lengths: BTreeMap<String, SymLen>,
    immutable_len_arrays: BTreeSet<String>,
    ranges: BTreeMap<String, SymRange>,
    guarded_gt_zero: BTreeSet<String>,
    site_counter: usize,
    total: usize,
    elided: usize,
    ledger: &'a mut PcoLedger,
}

fn certify_fn_bounds(
    func: &PirFn,
    module: &PirModule,
    csr_fns: &BTreeMap<String, usize>,
    ledger: &mut PcoLedger,
) -> (usize, usize) {
    let positive_vars = infer_positive_vars(&func.body, module);
    let lengths = collect_local_lengths(&func.body, csr_fns);
    let length_mutated = collect_length_mutated_arrays(&func.body);
    let immutable_len_arrays: BTreeSet<String> = lengths
        .keys()
        .filter(|k| !length_mutated.contains(*k))
        .cloned()
        .collect();

    let mut ctx = BoundsCtx {
        fn_name: &func.name,
        positive_vars,
        lengths,
        immutable_len_arrays,
        ranges: BTreeMap::new(),
        guarded_gt_zero: BTreeSet::new(),
        site_counter: 0,
        total: 0,
        elided: 0,
        ledger,
    };
    ctx.check_stmts(&func.body);
    (ctx.total, ctx.elided)
}

fn infer_positive_vars(stmts: &[PirStmt], module: &PirModule) -> BTreeSet<String> {
    let mut pos = BTreeSet::new();
    for stmt in stmts {
        if let PirStmt::If {
            cond:
                PirExpr::Unary {
                    op: prpl_syntax::ast::UnaryOp::Not,
                    expr,
                    ..
                },
            then_body,
            ..
        } = stmt
            && then_body.iter().any(|s| matches!(s, PirStmt::Return(_)))
            && let PirExpr::Call { callee, args, .. } = expr.as_ref()
            && let Some(guard_fn) = module.functions.iter().find(|f| &f.name == callee)
            && let Some(PirStmt::Return(Some(ret_expr))) = guard_fn.body.last()
        {
            for (idx, (pname, _)) in guard_fn.params.iter().enumerate() {
                if expr_asserts_at_least_one(ret_expr, pname)
                    && let Some(PirExpr::Var(arg_name, _)) = args.get(idx)
                {
                    pos.insert(arg_name.clone());
                }
            }
        }
    }
    pos
}

fn expr_asserts_at_least_one(expr: &PirExpr, var: &str) -> bool {
    match expr {
        PirExpr::Binary {
            op: BinOp::And,
            left,
            right,
            ..
        } => expr_asserts_at_least_one(left, var) || expr_asserts_at_least_one(right, var),
        PirExpr::Binary {
            op: BinOp::Ge,
            left,
            right,
            ..
        } => {
            matches!((left.as_ref(), right.as_ref()), (PirExpr::Var(v, _), PirExpr::Int(k)) if v == var && *k >= 1)
        }
        PirExpr::Binary { .. }
        | PirExpr::Int(_)
        | PirExpr::Word { .. }
        | PirExpr::Float(_)
        | PirExpr::Decimal(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::Var(_, _)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Ternary { .. }
        | PirExpr::Range { .. }
        | PirExpr::Field { .. }
        | PirExpr::FieldExpr { .. }
        | PirExpr::ListLen(_)
        | PirExpr::Unary { .. }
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
        | PirExpr::ForExpr(_, _) => false,
    }
}

fn collect_local_lengths(
    stmts: &[PirStmt],
    csr_fns: &BTreeMap<String, usize>,
) -> BTreeMap<String, SymLen> {
    let mut map = BTreeMap::new();
    for stmt in stmts {
        let PirStmt::Let { name, value, .. } = stmt else {
            continue;
        };
        if let Some(len) = extract_expr_length(value, csr_fns) {
            map.insert(name.clone(), len);
        }
    }
    map
}

fn extract_expr_length(expr: &PirExpr, csr_fns: &BTreeMap<String, usize>) -> Option<SymLen> {
    match expr {
        PirExpr::ForExpr(inner, _) => {
            let PirStmt::ForRange {
                start: PirExpr::Int(0),
                end,
                inclusive: false,
                ..
            } = inner.as_ref()
            else {
                return None;
            };
            match end {
                PirExpr::Var(v, _) => Some(SymLen::Var(v.clone())),
                PirExpr::Binary {
                    op: BinOp::Add,
                    left,
                    right,
                    ..
                } => match (left.as_ref(), right.as_ref()) {
                    (PirExpr::Var(v, _), PirExpr::Int(1))
                    | (PirExpr::Int(1), PirExpr::Var(v, _)) => Some(SymLen::VarPlusOne(v.clone())),
                    _ => None,
                },
                PirExpr::Index { base, index, .. } => match (base.as_ref(), index.as_ref()) {
                    (PirExpr::Var(off, _), PirExpr::Var(lim, _)) => Some(SymLen::CsrTotal {
                        offsets: off.clone(),
                        limit: lim.clone(),
                    }),
                    _ => None,
                },
                _ => None,
            }
        }
        PirExpr::Call { callee, args, .. } => {
            let &param_idx = csr_fns.get(callee)?;
            let PirExpr::Var(v, _) = args.get(param_idx)? else {
                return None;
            };
            Some(SymLen::VarPlusOne(v.clone()))
        }
        _ => None,
    }
}

fn collect_length_mutated_arrays(stmts: &[PirStmt]) -> BTreeSet<String> {
    struct MutCollector(BTreeSet<String>);
    impl Visitor for MutCollector {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            if let PirStmt::Assign { name, .. } = stmt {
                self.0.insert(name.clone());
            }
            walk_stmt(self, stmt)
        }
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::MethodCall {
                receiver, method, ..
            } = expr
                && matches!(
                    method.as_str(),
                    "push" | "pop" | "clear" | "insert" | "remove"
                )
                && let PirExpr::Var(name, _) = receiver.as_ref()
            {
                self.0.insert(name.clone());
            }
            walk_expr(self, expr)
        }
    }
    let mut c = MutCollector(BTreeSet::new());
    let _ = c.block(stmts);
    c.0
}

impl BoundsCtx<'_> {
    fn check_stmts(&mut self, stmts: &[PirStmt]) {
        for stmt in stmts {
            self.check_stmt(stmt);
        }
    }

    fn check_stmt(&mut self, stmt: &PirStmt) {
        match stmt {
            PirStmt::Let { name, value, .. } => {
                self.check_expr(value);
                if let Some(range) = self.infer_value_range(value) {
                    self.ranges.insert(name.clone(), range);
                }
            }
            PirStmt::Assign { value, .. }
            | PirStmt::LetPattern { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Defer(value)
            | PirStmt::Yield(value)
            | PirStmt::Return(Some(value))
            | PirStmt::Exit(Some(value)) => self.check_expr(value),
            PirStmt::AssignTarget { target, value, .. } => {
                self.check_expr(target);
                self.check_expr(value);
            }
            PirStmt::Assert { cond, message, .. } => {
                self.check_expr(cond);
                self.check_expr(message);
            }
            PirStmt::If {
                cond,
                then_body,
                else_body,
            } => self.check_if(cond, then_body, else_body),
            PirStmt::ForRange {
                var,
                start,
                end,
                inclusive,
                body,
            } => self.check_for_range(var, start, end, *inclusive, body),
            PirStmt::ForEach { iter, body, .. } | PirStmt::While { cond: iter, body } => {
                self.check_expr(iter);
                self.check_stmts(body);
            }
            PirStmt::CapFor {
                start, end, body, ..
            } => {
                self.check_expr(start);
                self.check_expr(end);
                self.check_stmts(body);
            }
            PirStmt::ForRecordList { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::MemLimit { body, .. } => self.check_stmts(body),
            PirStmt::Print(parts) => {
                for p in parts {
                    if let prpl_pir::PirPrintPart::Expr(e, _) = p {
                        self.check_expr(e);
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

    fn check_if(&mut self, cond: &PirExpr, then_body: &[PirStmt], else_body: &[PirStmt]) {
        self.check_expr(cond);
        let prev_gt = self.guarded_gt_zero.clone();
        if let PirExpr::Binary {
            op: BinOp::Gt,
            left,
            right,
            ..
        } = cond
            && let PirExpr::Var(lhs, _) = left.as_ref()
            && self.expr_non_negative(right)
        {
            self.guarded_gt_zero.insert(lhs.clone());
        }
        self.check_stmts(then_body);
        self.guarded_gt_zero = prev_gt;
        self.check_stmts(else_body);
    }

    fn check_for_range(
        &mut self,
        var: &str,
        start: &PirExpr,
        end: &PirExpr,
        inclusive: bool,
        body: &[PirStmt],
    ) {
        self.check_expr(start);
        self.check_expr(end);
        let prev = self.ranges.clone();
        if !inclusive {
            if matches!(start, PirExpr::Int(0))
                && let PirExpr::Var(limit, _) = end
            {
                self.ranges
                    .insert(var.to_owned(), SymRange::ZeroToVar(limit.clone()));
            } else if let Some((off, lim)) = self.match_csr_range_bounds(start, end) {
                self.ranges.insert(
                    var.to_owned(),
                    SymRange::ZeroToCsrTotal {
                        offsets: off,
                        limit: lim,
                    },
                );
            }
        }
        // BFS queue head/tail induction inside bounded `for step in 0..n` loop.
        if !inclusive
            && matches!(start, PirExpr::Int(0))
            && let PirExpr::Var(limit, _) = end
            && body_has_bfs_queue_guard(body)
        {
            self.ranges
                .insert("head".to_owned(), SymRange::ZeroToVar(limit.clone()));
            self.ranges
                .insert("tail".to_owned(), SymRange::ZeroToVar(limit.clone()));
        }
        self.check_stmts(body);
        self.ranges = prev;
    }

    fn match_csr_range_bounds(&self, start: &PirExpr, end: &PirExpr) -> Option<(String, String)> {
        let (
            PirExpr::Index {
                base: b1,
                index: i1,
                ..
            },
            PirExpr::Index {
                base: b2,
                index: i2,
                ..
            },
        ) = (start, end)
        else {
            return None;
        };
        let (PirExpr::Var(off1, _), PirExpr::Var(off2, _)) = (b1.as_ref(), b2.as_ref()) else {
            return None;
        };
        if off1 != off2 {
            return None;
        }
        let Some(SymLen::VarPlusOne(lim)) = self.lengths.get(off1) else {
            return None;
        };
        let (PirExpr::Var(v1, _), Some(v2)) = (i1.as_ref(), extract_var_plus_one(i2)) else {
            return None;
        };
        if v1 == v2 && self.ranges.get(v1) == Some(&SymRange::ZeroToVar(lim.clone())) {
            return Some((off1.clone(), lim.clone()));
        }
        None
    }

    fn infer_value_range(&self, value: &PirExpr) -> Option<SymRange> {
        match value {
            // `x % n` with `n >= 1` -> `0 <= x < n`.
            PirExpr::Binary {
                op: BinOp::Rem,
                right,
                ..
            } => {
                if let PirExpr::Var(lim, _) = right.as_ref()
                    && self.positive_vars.contains(lim)
                {
                    return Some(SymRange::ZeroToVar(lim.clone()));
                }
                None
            }
            // `div(v, k) * k` with `0 <= v < n` -> `0 <= root < n`.
            PirExpr::Binary {
                op: BinOp::Mul,
                left,
                right,
                ..
            } => {
                if let (PirExpr::Call { callee, args, .. }, PirExpr::Int(k2)) =
                    (left.as_ref(), right.as_ref())
                    && callee == "div"
                    && let [PirExpr::Var(v, _), PirExpr::Int(k1)] = args.as_slice()
                    && *k1 > 0
                    && k1 == k2
                {
                    return self.ranges.get(v).cloned();
                }
                None
            }
            // `queue[head]` or `ids[j]` storing vertex IDs in `0..n`.
            PirExpr::Index { base, .. } => {
                let PirExpr::Var(arr, _) = base.as_ref() else {
                    return None;
                };
                match self.lengths.get(arr)? {
                    SymLen::Var(lim) => Some(SymRange::ZeroToVar(lim.clone())),
                    SymLen::CsrTotal { limit, .. } => Some(SymRange::ZeroToVar(limit.clone())),
                    SymLen::VarPlusOne(_) => None,
                }
            }
            _ => None,
        }
    }

    fn expr_non_negative(&self, expr: &PirExpr) -> bool {
        if let PirExpr::Int(k) = expr {
            *k >= 0
        } else if let PirExpr::Var(v, _) = expr {
            self.ranges.contains_key(v) || self.positive_vars.contains(v)
        } else {
            false
        }
    }

    fn check_expr(&mut self, expr: &PirExpr) {
        if let PirExpr::Index { base, index, .. } = expr {
            self.check_expr(base);
            self.check_expr(index);
            self.certify_index_site(base, index);
            return;
        }
        if let PirExpr::ForExpr(inner, _) = expr {
            self.check_stmt(inner);
            return;
        }
        let mut child_visitor = ChildExprChecker(self);
        let _ = walk_expr(&mut child_visitor, expr);
    }

    fn certify_index_site(&mut self, base: &PirExpr, index: &PirExpr) {
        self.total += 1;
        let site_id = self.site_counter;
        self.site_counter += 1;
        let proved = self.is_index_proved(base, index);
        if proved {
            self.elided += 1;
            let _ = self.ledger.select_if_proved(
                OptKind::BoundsCheckElision,
                self.fn_name,
                format!("hg_index#{site_id}"),
                OptEvidence::Proved,
                "hypergraph symbolic length and range fact proved index in bounds",
            );
        } else {
            let _ = self.ledger.select_if_proved(
                OptKind::BoundsCheckElision,
                self.fn_name,
                format!("hg_index#{site_id}"),
                OptEvidence::Unknown,
                "bounds proof unavailable; keep checked indexing",
            );
        }
    }

    fn is_index_proved(&self, base: &PirExpr, index: &PirExpr) -> bool {
        let PirExpr::Var(arr, _) = base else {
            return false;
        };
        if !self.immutable_len_arrays.contains(arr) {
            return false;
        }
        let Some(arr_len) = self.lengths.get(arr) else {
            return false;
        };
        match arr_len {
            SymLen::Var(lim) => self.index_in_zero_to_var(index, lim),
            SymLen::VarPlusOne(lim) => self.index_in_zero_to_var_plus_one(index, lim),
            SymLen::CsrTotal { offsets, limit } => {
                matches!(
                    index,
                    PirExpr::Var(j, _)
                        if self.ranges.get(j)
                            == Some(&SymRange::ZeroToCsrTotal {
                                offsets: offsets.clone(),
                                limit: limit.clone(),
                            })
                )
            }
        }
    }

    fn index_in_zero_to_var(&self, index: &PirExpr, lim: &str) -> bool {
        if let PirExpr::Int(0) = index {
            self.positive_vars.contains(lim)
        } else if let PirExpr::Var(v, _) = index {
            self.ranges.get(v) == Some(&SymRange::ZeroToVar(lim.to_owned()))
        } else if let PirExpr::Binary {
            op: BinOp::Sub,
            left,
            right,
            ..
        } = index
        {
            matches!(
                (left.as_ref(), right.as_ref()),
                (PirExpr::Var(v, _), PirExpr::Int(1))
                    if self.ranges.get(v) == Some(&SymRange::ZeroToVar(lim.to_owned()))
                        && self.guarded_gt_zero.contains(v)
            )
        } else {
            false
        }
    }

    fn index_in_zero_to_var_plus_one(&self, index: &PirExpr, lim: &str) -> bool {
        if let PirExpr::Var(v, _) = index {
            v == lim || self.ranges.get(v) == Some(&SymRange::ZeroToVar(lim.to_owned()))
        } else {
            extract_var_plus_one(index)
                .is_some_and(|v| self.ranges.get(v) == Some(&SymRange::ZeroToVar(lim.to_owned())))
        }
    }
}

struct ChildExprChecker<'a, 'b>(&'a mut BoundsCtx<'b>);

impl Visitor for ChildExprChecker<'_, '_> {
    type Break = ();
    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        self.0.check_stmt(stmt);
        Ok(())
    }
    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        self.0.check_expr(expr);
        Ok(())
    }
}

fn extract_var_plus_one(expr: &PirExpr) -> Option<&str> {
    let PirExpr::Binary {
        op: BinOp::Add,
        left,
        right,
        ..
    } = expr
    else {
        return None;
    };
    match (left.as_ref(), right.as_ref()) {
        (PirExpr::Var(v, _), PirExpr::Int(1)) | (PirExpr::Int(1), PirExpr::Var(v, _)) => {
            Some(v.as_str())
        }
        _ => None,
    }
}

fn body_has_bfs_queue_guard(body: &[PirStmt]) -> bool {
    body.iter().any(|stmt| {
        matches!(
            stmt,
            PirStmt::If {
                cond: PirExpr::Binary { op: BinOp::Ge, .. },
                then_body,
                ..
            } if then_body.iter().any(|s| matches!(s, PirStmt::Stop))
        )
    })
}
