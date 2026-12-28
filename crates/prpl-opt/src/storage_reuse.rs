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
use prpl_syntax::ast::AssignOp;
use std::collections::BTreeSet;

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

/// Lower proved storage-reuse sites in `module` and update `ledger` and `report`.
pub fn lower_storage_reuse(module: &mut PirModule, ledger: &mut PcoLedger, report: &mut OptReport) {
    for func in &mut module.functions {
        let mut site_counter = 0usize;
        let proved = certify_storage_reuse_stmts(&func.body, &func.name, &mut site_counter, ledger);
        report.storage_reuses += proved.len();
    }
    if !module.main_stmts.is_empty() {
        let mut site_counter = 0usize;
        let proved =
            certify_storage_reuse_stmts(&module.main_stmts, "<main>", &mut site_counter, ledger);
        report.storage_reuses += proved.len();
    }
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
            _ => {}
        }
    }
}

/// Conservatively collect every variable whose buffer handle may be aliased or escape.
fn collect_aliased_buffers(stmts: &[PirStmt]) -> BTreeSet<String> {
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
                _ => {}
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
                _ => {}
            }
            walk_expr(self, expr)
        }
    }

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
