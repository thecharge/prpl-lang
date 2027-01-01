//! Unified PIR region and escape analysis pass (`16.1`).
//!
//! Single source of truth for loop arena/scope rewind planning across C11 loop emission,
//! coroutine lowering, and the `SQLite` hypergraph loop-leak gate.

use prpl_check::Ty;
use prpl_pir::visit::{Visitor, walk_expr, walk_stmt};
use prpl_pir::{PirExpr, PirModule, PirStmt};
use std::collections::{BTreeMap, BTreeSet};

/// Memory reclamation strategy chosen for a loop body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewindKind {
    /// Rewind the flat thread arena watermark at each iteration (`O(1)`).
    Arena,
    /// Run each iteration in a child `prpl_scope`, promoting carried/pushed values.
    Scope,
    /// Cannot safely rewind automatically (unknown escape or closure capture).
    None,
}

/// Complete region/escape plan for one loop body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopRegionPlan {
    /// Selected rewind strategy.
    pub rewind_kind: RewindKind,
    /// Outer bindings updated in the loop that must survive iteration rewind.
    pub carried_bindings: BTreeMap<String, Ty>,
    /// Outer lists grown via `name = name.push(item)` inside the loop.
    pub growing_lists: BTreeSet<String>,
    /// True if an allocation escapes via closure, indirect call, or unhandled mutation.
    pub escapes: bool,
}

struct RegionAnalyzer<'a> {
    module: &'a PirModule,
    locals: BTreeSet<String>,
    carried: BTreeMap<String, Ty>,
    growing_lists: BTreeSet<String>,
    needs_scope: bool,
    escapes: bool,
}

impl RegionAnalyzer<'_> {
    fn is_local_index_write(&self, target: &PirExpr) -> bool {
        matches!(
            target,
            PirExpr::Index { base, .. }
                if matches!(base.as_ref(), PirExpr::Var(name, _) if self.locals.contains(name))
        )
    }
}

impl Visitor for RegionAnalyzer<'_> {
    type Break = ();

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        match stmt {
            PirStmt::Let { name, .. }
            | PirStmt::ForRange { var: name, .. }
            | PirStmt::ForRecordList { var: name, .. }
            | PirStmt::CapFor { var: name, .. } => {
                self.locals.insert(name.clone());
            }
            PirStmt::LetPattern { names, .. }
            | PirStmt::ForEach {
                pat_names: names, ..
            } => {
                self.locals.extend(names.iter().cloned());
            }
            PirStmt::Assign {
                name,
                op,
                ty,
                value,
                ..
            } if !self.locals.contains(name) => {
                if op.binary().is_none()
                    && let PirExpr::MethodCall {
                        receiver,
                        method,
                        args,
                        ..
                    } = value
                    && method == "push"
                    && let PirExpr::Var(base, Ty::List(_)) = receiver.as_ref()
                    && base == name
                    && let [item] = args.as_slice()
                {
                    self.needs_scope = true;
                    self.growing_lists.insert(name.clone());
                    return self.expr(item);
                }
                if !matches!(ty, Ty::Int | Ty::Float | Ty::Bool) {
                    self.carried.insert(name.clone(), ty.clone());
                }
            }
            PirStmt::Defer(_) | PirStmt::Return(_) => {
                self.needs_scope = true;
            }
            PirStmt::AssignTarget { target, .. } if !self.is_local_index_write(target) => {
                self.escapes = true;
                return Err(());
            }
            PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::Yield(_)
            | PirStmt::MemLimit { .. }
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        walk_stmt(self, stmt)
    }

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        match expr {
            PirExpr::IndirectCall { .. } | PirExpr::Lambda { .. } => {
                self.escapes = true;
                return Err(());
            }
            PirExpr::Call { callee, .. }
                if self
                    .module
                    .functions
                    .iter()
                    .any(|f| f.name == *callee && f.mut_params.contains(&true)) =>
            {
                self.escapes = true;
                return Err(());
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
            | PirExpr::Binary { .. }
            | PirExpr::Call { .. }
            | PirExpr::MethodCall { .. }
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

/// Analyze a loop body in `module` and return its unified [`LoopRegionPlan`].
#[must_use]
pub fn analyze_loop_region(module: &PirModule, body: &[PirStmt]) -> LoopRegionPlan {
    let mut analyzer = RegionAnalyzer {
        module,
        locals: BTreeSet::new(),
        carried: BTreeMap::new(),
        growing_lists: BTreeSet::new(),
        needs_scope: false,
        escapes: false,
    };
    let ok = analyzer.block(body).is_ok();
    let rewind_kind = if !ok || analyzer.escapes {
        RewindKind::None
    } else if analyzer.needs_scope {
        RewindKind::Scope
    } else {
        RewindKind::Arena
    };
    LoopRegionPlan {
        rewind_kind,
        carried_bindings: analyzer.carried,
        growing_lists: analyzer.growing_lists,
        escapes: analyzer.escapes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prpl_pir::lower_program;
    use prpl_syntax::parse;

    #[test]
    fn analyzes_arena_scope_and_escape_loops() {
        let src = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/prpl/crates/prpl-opt/regions_analyzes_arena_scope_and_escape_loops.prpl"
        ));
        let parsed = parse(src, "region.prpl");
        let checked = prpl_check::check_program(&parsed.program, "region.prpl");
        let pir = lower_program(&parsed.program, &checked);
        let main_fn = pir.functions.iter().find(|f| f.name == "main").unwrap();
        let loops: Vec<_> = main_fn
            .body
            .iter()
            .filter_map(|s| match s {
                PirStmt::ForRange { body, .. } => Some(analyze_loop_region(&pir, body)),
                _ => None,
            })
            .collect();
        assert_eq!(loops.len(), 2);
        assert_eq!(loops[0].rewind_kind, RewindKind::Arena);
        assert_eq!(loops[1].rewind_kind, RewindKind::Scope);
        assert!(loops[1].growing_lists.contains("xs"));
    }
}
