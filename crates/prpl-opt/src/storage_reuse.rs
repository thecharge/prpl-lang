//! Proof-Carrying In-Place Storage Reuse analysis & lowering (`Task 9.5`, `16.5`).
//!
//! Identifies list/record buffer bindings that are uniquely owned (never aliased,
//! never captured by a closure, and never passed to an escaping callee) and dead at
//! a region/loop boundary overwrite. Issues [`OptKind::StorageReuse`] certificates
//! with [`OptEvidence::Proved`] only when uniqueness is statically proved; any
//! potential alias fails closed to [`OptEvidence::Unknown`] and forces checked copy.

use crate::OptReport;
use crate::pco::{OptEvidence, OptKind, PcoLedger};
use prpl_check::Ty;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirStmt};
use prpl_syntax::ast::{AssignOp, BinOp};
use std::collections::BTreeSet;

/// Maximum element count for unrolled in-place list-literal storage reuse.
const MAX_INLINE_LIST_REUSE: usize = 32;

/// Certify storage-reuse opportunities across `stmts` and record certificates in `ledger`.
pub(crate) fn certify_storage_reuse_stmts(
    stmts: &[PirStmt],
    function: &str,
    site_counter: &mut usize,
    ledger: &mut PcoLedger,
) -> BTreeSet<String> {
    let aliased = collect_aliased_buffers(stmts);
    let mut proved = BTreeSet::new();
    scan_reuse_candidates(stmts, &aliased, function, site_counter, ledger, &mut proved);
    proved
}

struct ReuseLowerCtx<'a> {
    aliased: &'a BTreeSet<String>,
    function: &'a str,
    has_user_fill: bool,
    site_counter: &'a mut usize,
    ledger: &'a mut PcoLedger,
    report: &'a mut OptReport,
}

/// Lower proved storage-reuse sites in `module` in place and update `ledger` and `report`.
///
/// For uniquely owned list buffers overwritten by `fill(n, val)` or a fixed list literal
/// `[e0, ..., ek]`, rewrites the assignment into an in-place overwrite guarded by
/// `len(buf) == n`, falling back to fresh allocation only when the length changes.
/// Any potentially aliased or self-referencing overwrite fails closed (`OptEvidence::Unknown`).
pub fn lower_storage_reuse(module: &mut PirModule, ledger: &mut PcoLedger, report: &mut OptReport) {
    let has_user_fill = module.functions.iter().any(|f| f.name == "fill");
    for func in &mut module.functions {
        let aliased = collect_aliased_buffers(&func.body);
        let mut site_counter = 0usize;
        let mut ctx = ReuseLowerCtx {
            aliased: &aliased,
            function: &func.name,
            has_user_fill,
            site_counter: &mut site_counter,
            ledger,
            report,
        };
        lower_reuse_stmts(&mut func.body, &mut ctx);
    }
    if !module.main_stmts.is_empty() {
        let aliased = collect_aliased_buffers(&module.main_stmts);
        let mut site_counter = 0usize;
        let mut ctx = ReuseLowerCtx {
            aliased: &aliased,
            function: "<main>",
            has_user_fill,
            site_counter: &mut site_counter,
            ledger,
            report,
        };
        lower_reuse_stmts(&mut module.main_stmts, &mut ctx);
    }
}

fn lower_reuse_stmts(stmts: &mut Vec<PirStmt>, ctx: &mut ReuseLowerCtx<'_>) {
    let mut out = Vec::with_capacity(stmts.len());
    for mut stmt in std::mem::take(stmts) {
        match &mut stmt {
            PirStmt::Assign {
                name,
                op: AssignOp::Set,
                value,
                ty,
                line,
            } if is_buffer_ty(ty) && is_buffer_producer(value) => {
                if let Some(rewritten) = try_certify_and_lower(name, ty, value, *line, ctx) {
                    out.extend(rewritten);
                    continue;
                }
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::MemLimit { body, .. } => lower_reuse_stmts(body, ctx),
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                lower_reuse_stmts(then_body, ctx);
                lower_reuse_stmts(else_body, ctx);
            }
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

fn try_certify_and_lower(
    name: &str,
    ty: &Ty,
    value: &PirExpr,
    line: usize,
    ctx: &mut ReuseLowerCtx<'_>,
) -> Option<Vec<PirStmt>> {
    let site_id = *ctx.site_counter;
    *ctx.site_counter += 1;
    let site = format!("reuse#{site_id}:{name}");
    let unique = !ctx.aliased.contains(name) && !expr_refs_var(value, name);
    let evidence = if unique {
        OptEvidence::Proved
    } else {
        OptEvidence::Unknown
    };
    let reason = if unique {
        format!("buffer `{name}` is uniquely owned at overwrite; reuse storage in place")
    } else {
        format!("buffer `{name}` may be aliased or live on RHS; keep safe copy")
    };
    if !ctx
        .ledger
        .select_if_proved(OptKind::StorageReuse, ctx.function, site, evidence, reason)
    {
        return None;
    }
    ctx.report.storage_reuses += 1;
    try_rewrite_in_place_reuse(name, ty, value, line, site_id, ctx.has_user_fill)
}

fn try_rewrite_in_place_reuse(
    buf_name: &str,
    buf_ty: &Ty,
    value: &PirExpr,
    line: usize,
    site_id: usize,
    has_user_fill: bool,
) -> Option<Vec<PirStmt>> {
    let Ty::List(elem_ty) = buf_ty else {
        return None;
    };
    let elem_ty = elem_ty.as_ref();

    match value {
        PirExpr::Call {
            callee,
            args,
            ret_ty,
            line: call_line,
        } if !has_user_fill && callee == "fill" && args.len() == 2 => Some(rewrite_fill_reuse(
            buf_name, buf_ty, elem_ty, args, ret_ty, line, *call_line, site_id,
        )),
        PirExpr::List {
            items,
            elem_ty: lit_elem_ty,
        } if !items.is_empty()
            && items.len() <= MAX_INLINE_LIST_REUSE
            && items.iter().all(|(spread, _)| !*spread) =>
        {
            rewrite_list_literal_reuse(buf_name, buf_ty, elem_ty, items, lit_elem_ty, line, site_id)
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn rewrite_fill_reuse(
    buf_name: &str,
    buf_ty: &Ty,
    elem_ty: &Ty,
    args: &[PirExpr],
    ret_ty: &Ty,
    line: usize,
    call_line: usize,
    site_id: usize,
) -> Vec<PirStmt> {
    let n_var = format!("_pco_reuse_n_{site_id}");
    let v_var = format!("_pco_reuse_v_{site_id}");
    let idx_var = format!("_pco_reuse_i_{site_id}");

    let let_n = PirStmt::Let {
        input: None,
        array: None,
        name: n_var.clone(),
        ty: Ty::Int,
        value: args[0].clone(),
    };
    let let_v = PirStmt::Let {
        input: None,
        array: None,
        name: v_var.clone(),
        ty: elem_ty.clone(),
        value: args[1].clone(),
    };
    let len_eq = PirExpr::Binary {
        line,
        op: BinOp::Eq,
        left: Box::new(PirExpr::ListLen(buf_name.to_owned())),
        right: Box::new(PirExpr::Var(n_var.clone(), Ty::Int)),
        ty: Ty::Bool,
    };
    let write_elem = PirStmt::AssignTarget {
        guard: None,
        contract: None,
        line,
        target: PirExpr::Index {
            line,
            base: Box::new(PirExpr::Var(buf_name.to_owned(), buf_ty.clone())),
            index: Box::new(PirExpr::Var(idx_var.clone(), Ty::Int)),
            ty: elem_ty.clone(),
        },
        op: AssignOp::Set,
        value: PirExpr::Var(v_var.clone(), elem_ty.clone()),
    };
    let reuse_loop = PirStmt::ForRange {
        var: idx_var,
        start: PirExpr::Int(0),
        end: PirExpr::Var(n_var.clone(), Ty::Int),
        inclusive: false,
        body: vec![write_elem],
    };
    let fallback_alloc = PirStmt::Assign {
        ty: buf_ty.clone(),
        line,
        name: buf_name.to_owned(),
        op: AssignOp::Set,
        value: PirExpr::Call {
            line: call_line,
            callee: "fill".to_owned(),
            args: vec![
                PirExpr::Var(n_var, Ty::Int),
                PirExpr::Var(v_var, elem_ty.clone()),
            ],
            ret_ty: ret_ty.clone(),
        },
    };
    vec![
        let_n,
        let_v,
        PirStmt::If {
            cond: len_eq,
            then_body: vec![reuse_loop],
            else_body: vec![fallback_alloc],
        },
    ]
}

fn rewrite_list_literal_reuse(
    buf_name: &str,
    buf_ty: &Ty,
    elem_ty: &Ty,
    items: &[(bool, PirExpr)],
    lit_elem_ty: &Ty,
    line: usize,
    site_id: usize,
) -> Option<Vec<PirStmt>> {
    let mut stmts = Vec::with_capacity(items.len() + 1);
    let mut tmp_vars = Vec::with_capacity(items.len());
    let item_ty = if *lit_elem_ty == Ty::Unknown {
        elem_ty.clone()
    } else {
        lit_elem_ty.clone()
    };
    for (idx, (_, item_expr)) in items.iter().enumerate() {
        let tmp = format!("_pco_reuse_e_{site_id}_{idx}");
        stmts.push(PirStmt::Let {
            input: None,
            array: None,
            name: tmp.clone(),
            ty: item_ty.clone(),
            value: item_expr.clone(),
        });
        tmp_vars.push(tmp);
    }
    let len_eq = PirExpr::Binary {
        line,
        op: BinOp::Eq,
        left: Box::new(PirExpr::ListLen(buf_name.to_owned())),
        right: Box::new(PirExpr::Int(i64::try_from(items.len()).ok()?)),
        ty: Ty::Bool,
    };
    let then_body = tmp_vars
        .iter()
        .enumerate()
        .map(|(idx, tmp)| PirStmt::AssignTarget {
            guard: None,
            contract: None,
            line,
            target: PirExpr::Index {
                line,
                base: Box::new(PirExpr::Var(buf_name.to_owned(), buf_ty.clone())),
                index: Box::new(PirExpr::Int(i64::try_from(idx).unwrap_or(0))),
                ty: item_ty.clone(),
            },
            op: AssignOp::Set,
            value: PirExpr::Var(tmp.clone(), item_ty.clone()),
        })
        .collect();
    let fallback_alloc = PirStmt::Assign {
        ty: buf_ty.clone(),
        line,
        name: buf_name.to_owned(),
        op: AssignOp::Set,
        value: PirExpr::List {
            items: tmp_vars
                .into_iter()
                .map(|tmp| (false, PirExpr::Var(tmp, item_ty.clone())))
                .collect(),
            elem_ty: lit_elem_ty.clone(),
        },
    };
    stmts.push(PirStmt::If {
        cond: len_eq,
        then_body,
        else_body: vec![fallback_alloc],
    });
    Some(stmts)
}

/// Return the set of buffer variable names proven uniquely owned for in-place reuse in `stmts`.
#[must_use]
pub fn proved_unique_buffers(stmts: &[PirStmt]) -> BTreeSet<String> {
    let mut ledger = PcoLedger::new();
    let mut site_counter = 0usize;
    certify_storage_reuse_stmts(stmts, "<query>", &mut site_counter, &mut ledger)
}

fn is_buffer_ty(ty: &Ty) -> bool {
    matches!(ty, Ty::List(_) | Ty::Record(_))
}

fn is_buffer_producer(expr: &PirExpr) -> bool {
    matches!(
        expr,
        PirExpr::List { .. } | PirExpr::ForExpr(..) | PirExpr::RecordLit { .. }
    ) || matches!(
        expr,
        PirExpr::Call { callee, .. } if matches!(callee.as_str(), "fill" | "slice")
    )
}

fn scan_reuse_candidates(
    stmts: &[PirStmt],
    aliased: &BTreeSet<String>,
    function: &str,
    site_counter: &mut usize,
    ledger: &mut PcoLedger,
    proved: &mut BTreeSet<String>,
) {
    for stmt in stmts {
        match stmt {
            PirStmt::Assign {
                name,
                op: AssignOp::Set,
                value,
                ty,
                ..
            } if is_buffer_ty(ty) && is_buffer_producer(value) => {
                let site_id = *site_counter;
                *site_counter += 1;
                let site = format!("reuse#{site_id}:{name}");
                let unique = !aliased.contains(name) && !expr_refs_var(value, name);
                let evidence = if unique {
                    OptEvidence::Proved
                } else {
                    OptEvidence::Unknown
                };
                if ledger.select_if_proved(
                    OptKind::StorageReuse,
                    function,
                    site,
                    evidence,
                    if unique {
                        format!(
                            "buffer `{name}` is uniquely owned at overwrite; reuse storage in place"
                        )
                    } else {
                        format!("buffer `{name}` may be aliased or live on RHS; keep safe copy")
                    },
                ) {
                    proved.insert(name.clone());
                }
            }
            PirStmt::ForRange { body, .. }
            | PirStmt::ForEach { body, .. }
            | PirStmt::While { body, .. }
            | PirStmt::CapFor { body, .. }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::Forever { body }
            | PirStmt::MemLimit { body, .. } => {
                scan_reuse_candidates(body, aliased, function, site_counter, ledger, proved);
            }
            PirStmt::If {
                then_body,
                else_body,
                ..
            } => {
                scan_reuse_candidates(then_body, aliased, function, site_counter, ledger, proved);
                scan_reuse_candidates(else_body, aliased, function, site_counter, ledger, proved);
            }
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
}

struct AliasCollector {
    aliased: BTreeSet<String>,
}

impl Visitor for AliasCollector {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            // `let alias = buf`, `other = buf`, `return buf`, or `yield buf` aliases `buf`.
            PirStmt::Let {
                value: PirExpr::Var(src, _),
                ..
            }
            | PirStmt::AssignTarget {
                value: PirExpr::Var(src, _),
                ..
            }
            | PirStmt::Return(Some(PirExpr::Var(src, _)))
            | PirStmt::Yield(PirExpr::Var(src, _)) => {
                self.aliased.insert(src.clone());
            }
            PirStmt::Assign {
                name,
                value: PirExpr::Var(src, _),
                ..
            } if src != name => {
                self.aliased.insert(src.clone());
            }
            PirStmt::Let { .. }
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
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            // Closures, list/record literals, and unknown calls can retain handles.
            PirExpr::Lambda { body, .. } => {
                collect_var_reads(body, &mut self.aliased);
            }
            PirExpr::List { items, .. } => {
                for (_, item) in items {
                    if let PirExpr::Var(v, _) = item {
                        self.aliased.insert(v.clone());
                    }
                }
            }
            PirExpr::RecordLit { fields, .. } => {
                for field in fields {
                    match field {
                        prpl_pir::PirRecordField::Field { value: val, .. }
                        | prpl_pir::PirRecordField::Spread(val) => {
                            if let PirExpr::Var(v, _) = val {
                                self.aliased.insert(v.clone());
                            }
                        }
                    }
                }
            }
            PirExpr::Call { callee, args, .. } if callee != "len" => {
                for arg in args {
                    if let PirExpr::Var(v, _) = arg {
                        self.aliased.insert(v.clone());
                    }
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
            | PirExpr::Spread(_)
            | PirExpr::ForExpr(_, _) => {}
        }
        walk_expr(self, expr)
    }
}

/// Conservatively collect every variable whose buffer handle may be aliased or escape.
fn collect_aliased_buffers(stmts: &[PirStmt]) -> BTreeSet<String> {
    let mut collector = AliasCollector {
        aliased: BTreeSet::new(),
    };
    let _ = collector.block(stmts);
    collector.aliased
}

fn collect_var_reads(stmts: &[PirStmt], out: &mut BTreeSet<String>) {
    struct ReadFinder<'a>(&'a mut BTreeSet<String>);
    impl Visitor for ReadFinder<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if let PirExpr::Var(v, _) = expr {
                self.0.insert(v.clone());
            }
            walk_expr(self, expr)
        }
    }
    let _ = ReadFinder(out).block(stmts);
}

fn expr_refs_var(expr: &PirExpr, target: &str) -> bool {
    struct RefCheck<'a>(&'a str);
    impl Visitor for RefCheck<'_> {
        type Break = ();
        fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
            if matches!(expr, PirExpr::Var(v, _) if v == self.0) {
                return Err(());
            }
            walk_expr(self, expr)
        }
    }
    RefCheck(target).expr(expr).is_err()
}
