//! Loop and function arena-rewind analysis for `ValEmitter`.

use prpl_pir::visit::{self, Visitor};
use prpl_pir::{PirExpr, PirFn, PirModule, PirStmt};
use prpl_types::Ty;
use std::collections::{BTreeMap, BTreeSet};

fn is_queue_transfer(receiver: &PirExpr, method: &str) -> bool {
    matches!(method, "push" | "pop")
        && matches!(receiver, PirExpr::Var(module, _) if module == "queue")
}

pub(super) fn expr_is_pure_scalar(e: &PirExpr) -> bool {
    match e {
        PirExpr::Int(_)
        | PirExpr::Float(_)
        | PirExpr::Bool(_)
        | PirExpr::Null
        | PirExpr::ListLen(_) => true,
        PirExpr::Var(_, ty)
        | PirExpr::Field { ty, .. }
        | PirExpr::FieldExpr { ty, .. }
        | PirExpr::Index { ty, .. }
        | PirExpr::Call { ret_ty: ty, .. }
        | PirExpr::MethodCall { ret_ty: ty, .. } => matches!(ty, Ty::Int | Ty::Float | Ty::Bool),
        PirExpr::Unary { expr, .. } => expr_is_pure_scalar(expr),
        PirExpr::Ternary {
            then_expr,
            else_expr,
            ty,
            ..
        } => {
            matches!(ty, Ty::Int | Ty::Float | Ty::Bool)
                && expr_is_pure_scalar(then_expr)
                && expr_is_pure_scalar(else_expr)
        }
        PirExpr::Binary {
            left, right, ty, ..
        } => {
            matches!(ty, Ty::Int | Ty::Float | Ty::Bool)
                && expr_is_pure_scalar(left)
                && expr_is_pure_scalar(right)
        }
        PirExpr::Word { .. }
        | PirExpr::Decimal(_)
        | PirExpr::Text(_)
        | PirExpr::Format(_)
        | PirExpr::List { .. }
        | PirExpr::RecordLit { .. }
        | PirExpr::CheckContract { .. }
        | PirExpr::CheckRecord { .. }
        | PirExpr::Range { .. }
        | PirExpr::IndirectCall { .. }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CarryKind {
    Decimal,
    Text,
    Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RewindMode {
    Arena,
    Scope,
}

pub(super) struct RewindPlan {
    pub(super) carried: BTreeMap<String, (CarryKind, usize)>,
    pub(super) scoped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum YieldMode {
    Reject,
    Local,
    Parent,
}

struct OuterMutation<'a> {
    module: &'a PirModule,
    guard_stores: bool,
    yield_mode: YieldMode,
    in_callee: bool,
    return_count: usize,
    mode: RewindMode,
    reachable: Vec<usize>,
    loop_locals: BTreeSet<String>,
    callee_locals: BTreeSet<String>,
    carried: BTreeMap<String, (CarryKind, usize)>,
}

impl OuterMutation<'_> {
    fn is_local_binding(&self, name: &str) -> bool {
        if self.in_callee {
            self.callee_locals.contains(name)
        } else {
            self.loop_locals.contains(name)
        }
    }

    fn assignment(&mut self, stmt: &PirStmt) -> Result<bool, ()> {
        let PirStmt::Assign {
            name,
            op,
            ty,
            line,
            value,
        } = stmt
        else {
            return Ok(false);
        };
        if self.is_local_binding(name) {
            return Ok(false);
        }
        if matches!(ty, Ty::Decimal | Ty::Text) {
            if self.in_callee || self.guard_stores {
                return Err(());
            }
            let kind = if *ty == Ty::Decimal {
                CarryKind::Decimal
            } else {
                CarryKind::Text
            };
            self.carried.entry(name.clone()).or_insert((kind, *line));
            return Ok(false);
        }
        if matches!(ty, Ty::Int | Ty::Float | Ty::Bool)
            && (op.binary().is_some() || expr_is_pure_scalar(value))
        {
            return Ok(false);
        }
        if !self.in_callee && !self.guard_stores && op.binary().is_none() {
            if let Some(item) = super::arguments::outer_self_push_item(name, value) {
                self.mode = RewindMode::Scope;
                self.expr(item)?;
                return Ok(true);
            }
            self.carried
                .entry(name.clone())
                .or_insert((CarryKind::Value, *line));
            return Ok(false);
        }
        Err(())
    }

    fn is_isolated_scalar_call(&self, function: &PirFn) -> bool {
        self.module.main_stmts.is_empty()
            && matches!(function.ret, Ty::Int | Ty::Float | Ty::Bool)
            && !function.mut_params.contains(&true)
            && function.decorators.is_empty()
            && function
                .params
                .iter()
                .all(|(_, ty)| matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text))
    }

    // Shared handles can escape without a mut parameter. Visit every reachable
    // overload once, including cycles, without recursively walking the call stack.
    fn call_retains(&mut self, callee: &str) -> bool {
        for (index, function) in self.module.functions.iter().enumerate() {
            if function.name != callee {
                continue;
            }
            if self.is_isolated_scalar_call(function) {
                continue;
            }
            if function.mut_params.contains(&true) || !function.decorators.is_empty() {
                return true;
            }
            if !self.reachable.contains(&index) {
                self.reachable.push(index);
            }
        }
        self.module.externs.iter().any(|f| f.name == callee)
    }

    fn record_loop_local(&mut self, stmt: &PirStmt) {
        let target = if self.in_callee {
            &mut self.callee_locals
        } else {
            &mut self.loop_locals
        };
        match stmt {
            PirStmt::Let { name, .. }
            | PirStmt::ForRange { var: name, .. }
            | PirStmt::ForRecordList { var: name, .. }
            | PirStmt::CapFor { var: name, .. } => {
                target.insert(name.clone());
            }
            PirStmt::LetPattern { names, .. }
            | PirStmt::ForEach {
                pat_names: names, ..
            } => {
                target.extend(names.iter().cloned());
            }
            PirStmt::LoadCsv { .. }
            | PirStmt::Assign { .. }
            | PirStmt::AssignTarget { .. }
            | PirStmt::If { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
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
    fn check_guarded_store(&mut self, stmt: &PirStmt) -> Option<Result<(), ()>> {
        if !self.guard_stores || self.in_callee {
            return None;
        }
        match stmt {
            PirStmt::AssignTarget {
                target: PirExpr::Index { base, .. },
                ..
            } if matches!(base.as_ref(), PirExpr::Var(..)) => Some(visit::walk_stmt(self, stmt)),
            PirStmt::ForEach { cap: Some(_), .. } | PirStmt::CapFor { .. } => Some(Err(())),
            _ => None,
        }
    }

    fn check_yield_stmt(&mut self) -> Result<(), ()> {
        match self.yield_mode {
            YieldMode::Local => Ok(()),
            YieldMode::Parent if !self.in_callee => {
                self.mode = RewindMode::Scope;
                Ok(())
            }
            _ => Err(()),
        }
    }
    fn check_mem_limit_expr(&mut self, expr: &PirExpr) -> Option<Result<(), ()>> {
        if self.guard_stores {
            return None;
        }
        let (limit_arg, body) = super::stmt::is_std_mem_limit(self.module, expr)?;
        if self.expr(limit_arg).is_err() {
            return Some(Err(()));
        }
        let prev = std::mem::replace(&mut self.in_callee, true);
        let res = self.block(body);
        self.in_callee = prev;
        Some(res)
    }
}

fn is_mutating_method(method: &str) -> bool {
    matches!(
        method,
        "push"
            | "put"
            | "set"
            | "add_node"
            | "add_edge"
            | "get_or_make"
            | "delete"
            | "mock"
            | "mock_down"
            | "pop"
            | "run"
    )
}

impl Visitor for OuterMutation<'_> {
    type Break = ();

    fn expr(&mut self, expr: &PirExpr) -> Result<(), ()> {
        if let Some(res) = self.check_mem_limit_expr(expr) {
            return res;
        }
        let mutates = match expr {
            PirExpr::Call { callee, .. } => self.call_retains(callee),
            PirExpr::MethodCall {
                receiver, method, ..
            } if !self.guard_stores && is_board_write(receiver, method) => {
                self.mode = RewindMode::Scope;
                false
            }
            PirExpr::MethodCall {
                receiver, method, ..
            } if !self.guard_stores && is_queue_transfer(receiver, method) => {
                if self.in_callee {
                    self.mode = RewindMode::Scope;
                }
                false
            }
            PirExpr::MethodCall { method, .. } => is_mutating_method(method),
            PirExpr::IndirectCall { .. } | PirExpr::Lambda { .. } => true,
            PirExpr::ForExpr(stmt, _) => {
                if self.guard_stores {
                    return Err(());
                }
                // This expression collects its own yields. Their operands can still mutate outer state.
                let previous = std::mem::replace(&mut self.yield_mode, YieldMode::Local);
                let result = self.stmt(stmt);
                self.yield_mode = previous;
                return result;
            }
            PirExpr::Int(_)
            | PirExpr::Word { .. }
            | PirExpr::Float(_)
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
            | PirExpr::Ternary { .. }
            | PirExpr::Range { .. }
            | PirExpr::Field { .. }
            | PirExpr::FieldExpr { .. }
            | PirExpr::ListLen(_)
            | PirExpr::Unary { .. }
            | PirExpr::Binary { .. }
            | PirExpr::Index { .. }
            | PirExpr::Slice { .. }
            | PirExpr::As { .. }
            | PirExpr::Quantity { .. }
            | PirExpr::CheckRange { .. }
            | PirExpr::Is { .. }
            | PirExpr::OrElse { .. }
            | PirExpr::Spread(_) => false,
        };
        if mutates {
            return Err(());
        }
        visit::walk_expr(self, expr)
    }

    fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
        if let Some(res) = self.check_guarded_store(stmt) {
            return res;
        }
        self.record_loop_local(stmt);
        match stmt {
            PirStmt::Assign { .. } => {
                if self.assignment(stmt)? {
                    return Ok(());
                }
            }
            PirStmt::Yield(_) => self.check_yield_stmt()?,
            PirStmt::Return(opt) if !self.in_callee => {
                self.return_count += 1;
                self.mode = RewindMode::Scope;
                return opt.as_ref().map_or(Ok(()), |expr| self.expr(expr));
            }
            PirStmt::Defer(expr) => {
                self.mode = RewindMode::Scope;
                return self.expr(expr);
            }
            PirStmt::AssignTarget { .. } => return Err(()),
            PirStmt::Let { .. }
            | PirStmt::LetPattern { .. }
            | PirStmt::LoadCsv { .. }
            | PirStmt::If { .. }
            | PirStmt::ForRange { .. }
            | PirStmt::ForRecordList { .. }
            | PirStmt::ForEach { .. }
            | PirStmt::While { .. }
            | PirStmt::Forever { .. }
            | PirStmt::CapFor { .. }
            | PirStmt::Skip
            | PirStmt::Stop
            | PirStmt::MemLimit { .. }
            | PirStmt::Return(_)
            | PirStmt::Print(_)
            | PirStmt::Assert { .. }
            | PirStmt::Exit(_)
            | PirStmt::Expr(_) => {}
        }
        visit::walk_stmt(self, stmt)
    }
}

pub(super) fn body_retains_loop_alloc(module: &PirModule, stmts: &[PirStmt]) -> bool {
    !can_rewind_loop(module, None, stmts)
}

pub(super) fn can_rewind_loop(
    module: &PirModule,
    condition: Option<&PirExpr>,
    body: &[PirStmt],
) -> bool {
    check_rewind(module, condition, body, false)
        .is_some_and(|plan| plan.carried.is_empty() && !plan.scoped)
}

pub(super) fn guarded_file_loop(module: &PirModule, iter: &PirExpr, body: &[PirStmt]) -> bool {
    let source = match iter {
        PirExpr::OrElse { left, .. } => left.as_ref(),
        other => other,
    };
    matches!(source, PirExpr::Call { callee, .. } if callee == "read_chunks")
        && check_rewind(module, None, body, true).is_some()
}

fn is_board_write(receiver: &PirExpr, method: &str) -> bool {
    matches!(method, "put" | "set" | "delete" | "get_or_make")
        && matches!(
            receiver,
            PirExpr::Var(name, ty)
                if name == "board" || matches!(ty, Ty::Record(r) if r == "Board")
        )
}

pub(super) fn check_rewind(
    module: &PirModule,
    condition: Option<&PirExpr>,
    body: &[PirStmt],
    guard_stores: bool,
) -> Option<RewindPlan> {
    check_rewind_inner(module, condition, body, guard_stores, false)
}

pub(super) fn check_rewind_inner(
    module: &PirModule,
    condition: Option<&PirExpr>,
    body: &[PirStmt],
    guard_stores: bool,
    yield_to_parent: bool,
) -> Option<RewindPlan> {
    let mut effects = OuterMutation {
        module,
        guard_stores,
        yield_mode: if yield_to_parent {
            YieldMode::Parent
        } else {
            YieldMode::Reject
        },
        in_callee: false,
        return_count: 0,
        mode: RewindMode::Arena,
        reachable: Vec::new(),
        loop_locals: BTreeSet::new(),
        callee_locals: BTreeSet::new(),
        carried: BTreeMap::new(),
    };
    if condition.is_some_and(|expr| effects.expr(expr).is_err()) || effects.block(body).is_err() {
        return None;
    }
    if effects.return_count > 0 && !effects.carried.is_empty() {
        return None;
    }
    effects.in_callee = true;
    let mut next = 0;
    while let Some(&index) = effects.reachable.get(next) {
        let callee = &module.functions[index];
        effects.callee_locals = callee.params.iter().map(|(n, _)| n.clone()).collect();
        if effects.block(&callee.body).is_err() {
            return None;
        }
        next += 1;
    }
    Some(RewindPlan {
        carried: effects.carried,
        scoped: effects.mode == RewindMode::Scope,
    })
}

pub(super) fn returns_are_pure_scalar(body: &[PirStmt]) -> bool {
    struct ScalarReturns;
    impl Visitor for ScalarReturns {
        type Break = ();
        fn stmt(&mut self, stmt: &PirStmt) -> Result<(), ()> {
            if let PirStmt::Return(Some(expr)) = stmt
                && !expr_is_pure_scalar(expr)
            {
                return Err(());
            }
            visit::walk_stmt(self, stmt)
        }
    }
    ScalarReturns.block(body).is_ok()
}

/// True when a boxed scalar-returning function cannot leak heap mutations to callers,
/// allowing O(1) entry/exit arena rewind for all internal scratch allocations.
pub(super) fn fn_can_rewind_scratch(module: &PirModule, f: &PirFn) -> bool {
    if !matches!(f.ret, Ty::Int | Ty::Float | Ty::Bool | Ty::Void)
        || f.is_generator
        || f.mut_params.contains(&true)
        || f.params
            .iter()
            .any(|(_, ty)| matches!(ty, Ty::Unknown | Ty::Data))
        || !f.decorators.is_empty()
        || f.stage_name.is_some()
        || !super::module_bindings::captured(module).is_empty()
        || !returns_are_pure_scalar(&f.body)
    {
        return false;
    }
    let mut effects = OuterMutation {
        module,
        guard_stores: false,
        yield_mode: YieldMode::Reject,
        in_callee: true,
        return_count: 0,
        mode: RewindMode::Arena,
        reachable: Vec::new(),
        loop_locals: BTreeSet::new(),
        callee_locals: f.params.iter().map(|(n, _)| n.clone()).collect(),
        carried: BTreeMap::new(),
    };
    if effects.block(&f.body).is_err() || effects.mode != RewindMode::Arena {
        return false;
    }
    let mut next = 0;
    while let Some(&index) = effects.reachable.get(next) {
        let callee = &module.functions[index];
        effects.callee_locals = callee.params.iter().map(|(n, _)| n.clone()).collect();
        if effects.block(&callee.body).is_err() || effects.mode != RewindMode::Arena {
            return false;
        }
        next += 1;
    }
    true
}
