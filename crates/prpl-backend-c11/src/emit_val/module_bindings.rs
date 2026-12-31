//! Allocate storage for module bindings read from function bodies.
//! Initializers still run once, in source order, in the entry point.

use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirStmt};
use std::collections::BTreeSet;

fn bindings(statement: &PirStmt, names: &mut BTreeSet<String>) {
    match statement {
        PirStmt::Let { name, .. } | PirStmt::LoadCsv { var_name: name, .. } => {
            names.insert(name.clone());
        }
        PirStmt::LetPattern { names: pattern, .. } => names.extend(pattern.iter().cloned()),
        PirStmt::Assign { .. }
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
}

struct Uses<'a> {
    available: &'a BTreeSet<String>,
    local: BTreeSet<String>,
    captured: &'a mut BTreeSet<String>,
}

impl Visitor for Uses<'_> {
    type Break = std::convert::Infallible;

    fn block(&mut self, statements: &[PirStmt]) -> Result<(), Self::Break> {
        let saved = self.local.clone();
        for statement in statements {
            self.stmt(statement)?;
            bindings(statement, &mut self.local);
        }
        self.local = saved;
        Ok(())
    }

    fn stmt(&mut self, statement: &PirStmt) -> Result<(), Self::Break> {
        if let PirStmt::Assign { name, .. } = statement
            && self.available.contains(name)
            && !self.local.contains(name)
        {
            self.captured.insert(name.clone());
        }
        walk_stmt(self, statement)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        if let PirExpr::Var(name, _) | PirExpr::Field { base: name, .. } | PirExpr::ListLen(name) =
            expr
            && self.available.contains(name)
            && !self.local.contains(name)
        {
            self.captured.insert(name.clone());
        }
        walk_expr(self, expr)
    }
}

pub(super) fn captured(module: &PirModule) -> BTreeSet<String> {
    let mut available = BTreeSet::new();
    let mut captured = BTreeSet::new();
    for statement in &module.main_stmts {
        bindings(statement, &mut available);
    }
    if !available.is_empty() {
        for function in &module.functions {
            let local = function
                .params
                .iter()
                .map(|(name, _)| name.clone())
                .collect();
            let mut uses = Uses {
                available: &available,
                local,
                captured: &mut captured,
            };
            let Ok(()) = uses.block(&function.body);
        }
    }
    captured
}

#[derive(Default)]
struct DeferredReads {
    inside_cleanup: bool,
    names: BTreeSet<String>,
}

impl Visitor for DeferredReads {
    type Break = std::convert::Infallible;

    fn stmt(&mut self, statement: &PirStmt) -> Result<(), Self::Break> {
        let saved = self.inside_cleanup;
        self.inside_cleanup |= matches!(statement, PirStmt::Defer(_));
        walk_stmt(self, statement)?;
        self.inside_cleanup = saved;
        Ok(())
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), Self::Break> {
        if self.inside_cleanup
            && let PirExpr::Var(name, _)
            | PirExpr::Field { base: name, .. }
            | PirExpr::ListLen(name) = expr
        {
            self.names.insert(name.clone());
        }
        walk_expr(self, expr)
    }
}

// After longjmp a changed automatic variable has an indeterminate value
// unless it is volatile. Include reads nested inside calls and interpolation.
pub(super) fn deferred_reads(body: &[PirStmt]) -> BTreeSet<String> {
    let mut reads = DeferredReads::default();
    let Ok(()) = reads.block(body);
    reads.names
}
